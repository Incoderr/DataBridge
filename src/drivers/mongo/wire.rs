//! MongoDB wire protocol: one TCP (optionally TLS) connection speaking
//! `OP_MSG` (opcode 2013, MongoDB 3.6+). Commands are single-section
//! messages — a kind-0 body document carrying `$db` — and replies are
//! parsed back into a [`Document`]. No compression is negotiated, so
//! `OP_COMPRESSED` never arrives.

use std::time::Duration;

use bson::Document;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::core::error::DbError;
use crate::drivers::net::{self, Io};

pub use crate::drivers::net::Tls;

const OP_MSG: i32 = 2013;
/// The server's default `maxMessageSizeBytes`.
const MAX_MESSAGE: usize = 48_000_000;
/// Generous: aggregations over big collections are legitimate.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(300);

pub struct Conn {
    io: Box<dyn Io>,
    next_id: i32,
}

impl Conn {
    pub async fn connect(host: &str, port: u16, tls: &Tls) -> Result<Self, DbError> {
        let io = net::connect(host, port, tls).await?;
        Ok(Self { io, next_id: 1 })
    }

    /// Send one command to `db` and return the raw reply. `Err` means the
    /// transport failed (the connection is unusable); a server-side
    /// failure comes back as a reply with `ok: 0` — see [`check_ok`].
    pub async fn command(&mut self, db: &str, mut cmd: Document) -> Result<Document, DbError> {
        cmd.insert("$db", db);
        tokio::time::timeout(COMMAND_TIMEOUT, self.roundtrip(&cmd))
            .await
            .map_err(|_| DbError::new("MongoDB command timed out"))?
    }

    async fn roundtrip(&mut self, cmd: &Document) -> Result<Document, DbError> {
        let mut body = Vec::new();
        cmd.to_writer(&mut body)
            .map_err(|e| DbError::with_source("failed to encode the command", e))?;
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let len = 16 + 4 + 1 + body.len();
        let mut msg = Vec::with_capacity(len);
        msg.extend_from_slice(&(len as i32).to_le_bytes());
        msg.extend_from_slice(&id.to_le_bytes());
        msg.extend_from_slice(&0i32.to_le_bytes());
        msg.extend_from_slice(&OP_MSG.to_le_bytes());
        msg.extend_from_slice(&0u32.to_le_bytes()); // flagBits
        msg.push(0); // section kind 0: body
        msg.extend_from_slice(&body);
        self.io.write_all(&msg).await.map_err(io_error)?;
        self.io.flush().await.map_err(io_error)?;

        let mut header = [0u8; 16];
        self.io.read_exact(&mut header).await.map_err(io_error)?;
        let len = i32::from_le_bytes(header[0..4].try_into().unwrap()) as usize;
        let opcode = i32::from_le_bytes(header[12..16].try_into().unwrap());
        if !(16 + 5..=MAX_MESSAGE).contains(&len) {
            return Err(DbError::new(format!("invalid MongoDB reply length {len}")));
        }
        let mut rest = vec![0u8; len - 16];
        self.io.read_exact(&mut rest).await.map_err(io_error)?;
        if opcode != OP_MSG {
            return Err(DbError::new(format!("unexpected MongoDB reply opcode {opcode}")));
        }
        parse_op_msg(&rest)
    }
}

/// The body (kind-0 section) of an `OP_MSG` payload (after the header).
fn parse_op_msg(rest: &[u8]) -> Result<Document, DbError> {
    let flags = u32::from_le_bytes(rest[0..4].try_into().unwrap());
    // checksumPresent: a trailing CRC-32C we do not verify.
    let end = if flags & 1 != 0 { rest.len().saturating_sub(4) } else { rest.len() };
    let mut pos = 4;
    while pos < end {
        let kind = rest[pos];
        pos += 1;
        let size = rest
            .get(pos..pos + 4)
            .map(|b| i32::from_le_bytes(b.try_into().unwrap()) as usize)
            .ok_or_else(|| DbError::new("truncated MongoDB reply"))?;
        if kind == 0 {
            let bytes = rest
                .get(pos..pos + size)
                .ok_or_else(|| DbError::new("truncated MongoDB reply"))?;
            return Document::from_reader(bytes)
                .map_err(|e| DbError::with_source("malformed MongoDB reply", e));
        }
        pos += size;
    }
    Err(DbError::new("MongoDB reply has no body"))
}

fn io_error(e: std::io::Error) -> DbError {
    DbError::with_source(format!("MongoDB connection lost: {e}"), e)
}

/// Turn an `ok: 0` reply into the server's own message
/// (`errmsg` + `codeName`); `ok: 1` passes through.
pub fn check_ok(reply: Document) -> Result<Document, DbError> {
    let ok = match reply.get("ok") {
        Some(bson::Bson::Double(v)) => *v == 1.0,
        Some(bson::Bson::Int32(v)) => *v == 1,
        Some(bson::Bson::Int64(v)) => *v == 1,
        Some(bson::Bson::Boolean(v)) => *v,
        _ => false,
    };
    if ok {
        return Ok(reply);
    }
    let msg = reply.get_str("errmsg").unwrap_or("command failed");
    Err(match reply.get_str("codeName") {
        Ok(code) if !code.is_empty() => DbError::new(format!("{msg} ({code})")),
        _ => DbError::new(msg.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bson::doc;

    #[test]
    fn op_msg_body_roundtrip() {
        let d = doc! { "ok": 1.0, "n": 3 };
        let mut body = Vec::new();
        d.to_writer(&mut body).unwrap();
        let mut rest = 0u32.to_le_bytes().to_vec();
        rest.push(0);
        rest.extend_from_slice(&body);
        assert_eq!(parse_op_msg(&rest).unwrap(), d);
    }

    #[test]
    fn check_ok_reports_server_message() {
        let err = check_ok(doc! { "ok": 0.0, "errmsg": "ns not found", "codeName": "NamespaceNotFound" })
            .unwrap_err();
        assert_eq!(err.message(), "ns not found (NamespaceNotFound)");
        assert!(check_ok(doc! { "ok": 1 }).is_ok());
    }
}
