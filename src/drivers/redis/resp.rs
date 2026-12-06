//! RESP (REdis Serialization Protocol) over one TCP / TLS connection.
//! Commands go out as arrays of bulk strings; replies are read as RESP2
//! (the server's default — no `HELLO 3` is sent). The RESP3 types a proxy
//! or module may still send (`_ , # % ~ = (`) are read too and folded
//! into the RESP2 shapes. Nested arrays are read with an explicit stack,
//! not recursion, so a hostile depth cannot blow the stack.

use std::time::Duration;

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::core::error::DbError;
use crate::drivers::net::{self, Io, Tls};

/// Generous: `KEYS *` or a big `HGETALL` on a slow link is legitimate.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(300);
/// Redis' own `proto-max-bulk-len` default.
const MAX_BULK: usize = 512 * 1024 * 1024;
const MAX_DEPTH: usize = 64;
/// Commands written before their replies are read (pipelining).
const PIPELINE_CHUNK: usize = 512;

/// One reply. `Error` is a server-side failure (`-ERR …`), not a transport
/// one: the connection stays usable.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Simple(String),
    Error(String),
    Int(i64),
    /// `None` = the nil bulk string (`$-1`, RESP3 `_`).
    Bulk(Option<Vec<u8>>),
    /// `None` = the nil array (`*-1`).
    Array(Option<Vec<Reply>>),
}

impl Reply {
    /// The reply as text: simple / bulk strings (lossy UTF-8) and integers.
    pub fn text(&self) -> Option<String> {
        match self {
            Reply::Simple(s) => Some(s.clone()),
            Reply::Bulk(Some(b)) => Some(String::from_utf8_lossy(b).into_owned()),
            Reply::Int(i) => Some(i.to_string()),
            _ => None,
        }
    }

    pub fn int(&self) -> Option<i64> {
        match self {
            Reply::Int(i) => Some(*i),
            other => other.text()?.trim().parse().ok(),
        }
    }

    pub fn items(&self) -> &[Reply] {
        match self {
            Reply::Array(Some(v)) => v,
            _ => &[],
        }
    }

    /// `Err` with the server's message for an error reply.
    pub fn ok(self) -> Result<Reply, DbError> {
        match self {
            Reply::Error(e) => Err(DbError::new(e)),
            r => Ok(r),
        }
    }
}

/// One command: its arguments as raw bytes (keys may be binary).
pub type Cmd = Vec<Vec<u8>>;

/// Build a command from anything byte-like.
pub fn cmd<I, A>(args: I) -> Cmd
where
    I: IntoIterator<Item = A>,
    A: AsRef<[u8]>,
{
    args.into_iter().map(|a| a.as_ref().to_vec()).collect()
}

pub fn encode(c: &Cmd, out: &mut Vec<u8>) {
    out.extend_from_slice(format!("*{}\r\n", c.len()).as_bytes());
    for a in c {
        out.extend_from_slice(format!("${}\r\n", a.len()).as_bytes());
        out.extend_from_slice(a);
        out.extend_from_slice(b"\r\n");
    }
}

pub struct Conn {
    io: BufReader<Box<dyn Io>>,
}

impl Conn {
    pub async fn connect(host: &str, port: u16, tls: &Tls) -> Result<Self, DbError> {
        Ok(Self { io: BufReader::new(net::connect(host, port, tls).await?) })
    }

    /// One command, one reply. `Err` = the transport failed.
    pub async fn call(&mut self, c: Cmd) -> Result<Reply, DbError> {
        let mut replies = self.pipeline(std::slice::from_ref(&c)).await?;
        Ok(replies.pop().unwrap_or(Reply::Bulk(None)))
    }

    /// Write one command without waiting for its reply (Pub/Sub).
    pub async fn send(&mut self, c: &Cmd) -> Result<(), DbError> {
        let mut buf = Vec::new();
        encode(c, &mut buf);
        let w = self.io.get_mut();
        w.write_all(&buf).await.map_err(io_error)?;
        w.flush().await.map_err(io_error)
    }

    /// The next reply or push message, however long it takes (Pub/Sub).
    pub async fn read(&mut self) -> Result<Reply, DbError> {
        read_reply(&mut self.io).await
    }

    /// Many commands, written in chunks before their replies are read.
    pub async fn pipeline(&mut self, cmds: &[Cmd]) -> Result<Vec<Reply>, DbError> {
        tokio::time::timeout(COMMAND_TIMEOUT, async {
            let mut out = Vec::with_capacity(cmds.len());
            for chunk in cmds.chunks(PIPELINE_CHUNK) {
                let mut buf = Vec::new();
                for c in chunk {
                    encode(c, &mut buf);
                }
                let w = self.io.get_mut();
                w.write_all(&buf).await.map_err(io_error)?;
                w.flush().await.map_err(io_error)?;
                for _ in chunk {
                    out.push(read_reply(&mut self.io).await?);
                }
            }
            Ok(out)
        })
        .await
        .map_err(|_| DbError::new("Redis command timed out"))?
    }
}

fn io_error(e: std::io::Error) -> DbError {
    DbError::with_source(format!("Redis connection lost: {e}"), e)
}

fn protocol(msg: &str) -> DbError {
    DbError::new(format!("Redis protocol error: {msg}"))
}

enum Item {
    Leaf(Reply),
    /// An aggregate of `n` replies (maps are read as 2n flat items).
    Agg(usize),
}

/// Read one complete reply.
pub async fn read_reply<R: AsyncBufRead + Unpin>(r: &mut R) -> Result<Reply, DbError> {
    let mut stack: Vec<(Vec<Reply>, usize)> = Vec::new();
    loop {
        let mut reply = match read_item(r).await? {
            Item::Leaf(x) => x,
            Item::Agg(0) => Reply::Array(Some(Vec::new())),
            Item::Agg(n) => {
                if stack.len() >= MAX_DEPTH {
                    return Err(protocol("reply nested too deep"));
                }
                stack.push((Vec::with_capacity(n.min(4096)), n));
                continue;
            }
        };
        loop {
            let Some((items, n)) = stack.last_mut() else {
                return Ok(reply);
            };
            items.push(reply);
            if items.len() < *n {
                break;
            }
            let (items, _) = stack.pop().unwrap();
            reply = Reply::Array(Some(items));
        }
    }
}

async fn read_line<R: AsyncBufRead + Unpin>(r: &mut R) -> Result<String, DbError> {
    let mut line = Vec::new();
    let n = r.read_until(b'\n', &mut line).await.map_err(io_error)?;
    if n == 0 {
        return Err(DbError::new("Redis connection closed by the server"));
    }
    if !line.ends_with(b"\r\n") {
        return Err(protocol("line without CRLF"));
    }
    line.truncate(line.len() - 2);
    Ok(String::from_utf8_lossy(&line).into_owned())
}

async fn read_item<R: AsyncBufRead + Unpin>(r: &mut R) -> Result<Item, DbError> {
    let line = read_line(r).await?;
    let (tag, rest) = line.split_at(line.chars().next().map_or(0, |c| c.len_utf8()));
    let len = || rest.parse::<i64>().map_err(|_| protocol("bad length"));
    Ok(Item::Leaf(match tag {
        "+" => Reply::Simple(rest.to_string()),
        "-" | "!" => Reply::Error(rest.to_string()),
        ":" => Reply::Int(len()?),
        "(" | "," => Reply::Simple(rest.to_string()),
        "#" => Reply::Int((rest == "t") as i64),
        "_" => Reply::Bulk(None),
        "$" | "=" => {
            let n = len()?;
            if n < 0 {
                return Ok(Item::Leaf(Reply::Bulk(None)));
            }
            let n = n as usize;
            if n > MAX_BULK {
                return Err(protocol("bulk string too long"));
            }
            let mut buf = vec![0u8; n + 2];
            r.read_exact(&mut buf).await.map_err(io_error)?;
            buf.truncate(n);
            // RESP3 verbatim strings start with a `txt:` format tag.
            if tag == "=" && buf.len() >= 4 && buf[3] == b':' {
                buf.drain(..4);
            }
            Reply::Bulk(Some(buf))
        }
        "*" | "~" | ">" | "%" => {
            let n = len()?;
            if n < 0 {
                return Ok(Item::Leaf(Reply::Array(None)));
            }
            let n = n as usize * if tag == "%" { 2 } else { 1 };
            return Ok(Item::Agg(n));
        }
        _ => return Err(protocol(&format!("unexpected reply type {tag:?}"))),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(bytes: &[u8]) -> Result<Reply, DbError> {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        rt.block_on(async {
            let mut r = BufReader::new(bytes);
            read_reply(&mut r).await
        })
    }

    #[test]
    fn encodes_commands_as_bulk_arrays() {
        let mut out = Vec::new();
        encode(&cmd(["SET", "k", ""]), &mut out);
        assert_eq!(out, b"*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$0\r\n\r\n");
    }

    #[test]
    fn reads_every_reply_shape() {
        assert_eq!(parse(b"+OK\r\n").unwrap(), Reply::Simple("OK".into()));
        assert_eq!(parse(b"-ERR no\r\n").unwrap(), Reply::Error("ERR no".into()));
        assert_eq!(parse(b":42\r\n").unwrap(), Reply::Int(42));
        assert_eq!(parse(b"$-1\r\n").unwrap(), Reply::Bulk(None));
        assert_eq!(parse(b"$5\r\na\r\nbc\r\n").unwrap(), Reply::Bulk(Some(b"a\r\nbc".to_vec())));
        assert_eq!(parse(b"*-1\r\n").unwrap(), Reply::Array(None));
        assert_eq!(
            parse(b"*2\r\n*1\r\n:1\r\n*0\r\n").unwrap(),
            Reply::Array(Some(vec![
                Reply::Array(Some(vec![Reply::Int(1)])),
                Reply::Array(Some(vec![])),
            ]))
        );
        // RESP3 map folds into a flat array.
        assert_eq!(
            parse(b"%1\r\n+a\r\n:1\r\n").unwrap(),
            Reply::Array(Some(vec![Reply::Simple("a".into()), Reply::Int(1)]))
        );
    }

    #[test]
    fn rejects_hostile_depth_and_truncation() {
        let deep: Vec<u8> = b"*1\r\n".repeat(MAX_DEPTH + 1).into_iter().chain(*b":1\r\n").collect();
        assert!(parse(&deep).is_err());
        assert!(parse(b"$5\r\nab").is_err());
        assert!(parse(b"+OK").is_err());
    }
}
