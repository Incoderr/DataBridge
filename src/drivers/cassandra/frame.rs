//! CQL native protocol v4 over one TCP / TLS connection (`drivers::net`).
//!
//! One request at a time (stream id 0): the session keeps a small pool
//! instead of multiplexing. No compression is negotiated, so bodies are
//! plain. Startup: `STARTUP {CQL_VERSION: 3.0.0}`, then SASL PLAIN when
//! the server asks (`PasswordAuthenticator` and the like). Every
//! connection keeps its own prepared statements (ids are per node) and
//! its `USE` keyspace. v4 is spoken by Cassandra 2.2 – 5 and ScyllaDB.
//! A transport failure marks the connection `broken`; the pool drops it.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};

use crate::core::error::DbError;
use crate::drivers::net::{self, Io, Tls};

use super::types::{CqlType, Reader};

const VERSION: u8 = 0x04;
const MAX_FRAME: usize = 256 * 1024 * 1024;
/// Generous: `ALLOW FILTERING` over a big table is legitimate.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);

const OP_ERROR: u8 = 0x00;
const OP_STARTUP: u8 = 0x01;
const OP_READY: u8 = 0x02;
const OP_AUTHENTICATE: u8 = 0x03;
const OP_QUERY: u8 = 0x07;
const OP_RESULT: u8 = 0x08;
const OP_PREPARE: u8 = 0x09;
const OP_EXECUTE: u8 = 0x0A;
const OP_AUTH_CHALLENGE: u8 = 0x0E;
const OP_AUTH_RESPONSE: u8 = 0x0F;
const OP_AUTH_SUCCESS: u8 = 0x10;

/// Error code: the node forgot a prepared statement (re-prepare).
pub const UNPREPARED: i32 = 0x2500;

#[derive(Debug, Clone, Copy)]
pub enum Consistency {
    LocalOne = 0x000A,
    LocalQuorum = 0x0006,
}

#[derive(Debug, Clone)]
pub struct ColSpec {
    pub name: String,
    pub ty: CqlType,
}

#[derive(Debug, Default)]
pub struct Rows {
    pub columns: Vec<ColSpec>,
    pub rows: Vec<Vec<Option<Vec<u8>>>>,
    /// More rows remain: pass this back for the next page.
    pub paging_state: Option<Vec<u8>>,
}

#[derive(Debug)]
pub enum Outcome {
    Void,
    Rows(Rows),
    SetKeyspace(String),
    SchemaChange,
}

#[derive(Debug, Clone)]
pub struct Prepared {
    pub id: Vec<u8>,
    pub params: Vec<ColSpec>,
}

/// A server error: its code (`UNPREPARED`, …) and message.
#[derive(Debug, Clone)]
pub struct ServerError {
    pub code: i32,
    pub message: String,
}

impl From<ServerError> for DbError {
    fn from(e: ServerError) -> Self {
        DbError::new(e.message)
    }
}

/// Transport errors (outer) apart from server errors (inner): the first
/// leaves the connection unusable.
pub type Reply<T> = Result<Result<T, ServerError>, DbError>;

pub struct Page<'a> {
    pub consistency: Consistency,
    pub values: &'a [Option<Vec<u8>>],
    pub page_size: Option<i32>,
    pub paging_state: Option<&'a [u8]>,
}

pub struct Conn {
    io: BufReader<Box<dyn Io>>,
    pub broken: bool,
    /// The keyspace `USE`d on this connection.
    pub keyspace: Option<String>,
    prepared: HashMap<String, Arc<Prepared>>,
}

fn put_string(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u16).to_be_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn put_long_string(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as i32).to_be_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn put_bytes(out: &mut Vec<u8>, b: Option<&[u8]>) {
    match b {
        Some(b) => {
            out.extend_from_slice(&(b.len() as i32).to_be_bytes());
            out.extend_from_slice(b);
        }
        None => out.extend_from_slice(&(-1i32).to_be_bytes()),
    }
}

fn put_params(out: &mut Vec<u8>, p: &Page) {
    out.extend_from_slice(&(p.consistency as u16).to_be_bytes());
    let mut flags = 0u8;
    if !p.values.is_empty() {
        flags |= 0x01;
    }
    if p.page_size.is_some() {
        flags |= 0x04;
    }
    if p.paging_state.is_some() {
        flags |= 0x08;
    }
    out.push(flags);
    if !p.values.is_empty() {
        out.extend_from_slice(&(p.values.len() as u16).to_be_bytes());
        for v in p.values {
            put_bytes(out, v.as_deref());
        }
    }
    if let Some(n) = p.page_size {
        out.extend_from_slice(&n.to_be_bytes());
    }
    if let Some(s) = p.paging_state {
        put_bytes(out, Some(s));
    }
}

fn io_error(e: std::io::Error) -> DbError {
    DbError::with_source(format!("Cassandra connection lost: {e}"), e)
}

fn protocol(msg: &str) -> DbError {
    DbError::new(format!("Cassandra protocol error: {msg}"))
}

/// Column specs of a metadata block (rows or prepared variables).
fn col_specs(r: &mut Reader, flags: i32, count: i32) -> Result<Vec<ColSpec>, DbError> {
    let global = flags & 0x0001 != 0;
    if global {
        r.string()?;
        r.string()?;
    }
    let mut cols = Vec::with_capacity(count.max(0) as usize);
    for _ in 0..count.max(0) {
        if !global {
            r.string()?;
            r.string()?;
        }
        let name = r.string()?;
        cols.push(ColSpec { name, ty: r.cql_type()? });
    }
    Ok(cols)
}

pub fn parse_rows(r: &mut Reader) -> Result<Rows, DbError> {
    let flags = r.i32()?;
    let count = r.i32()?;
    let paging_state = if flags & 0x0002 != 0 { r.bytes()?.map(<[u8]>::to_vec) } else { None };
    let columns = if flags & 0x0004 != 0 { Vec::new() } else { col_specs(r, flags, count)? };
    let n = r.i32()?.max(0) as usize;
    let mut rows = Vec::with_capacity(n.min(10_000));
    for _ in 0..n {
        let mut row = Vec::with_capacity(count.max(0) as usize);
        for _ in 0..count.max(0) {
            row.push(r.bytes()?.map(<[u8]>::to_vec));
        }
        rows.push(row);
    }
    Ok(Rows { columns, rows, paging_state })
}

fn parse_result(body: &[u8]) -> Result<Outcome, DbError> {
    let mut r = Reader::new(body);
    Ok(match r.i32()? {
        0x0001 => Outcome::Void,
        0x0002 => Outcome::Rows(parse_rows(&mut r)?),
        0x0003 => Outcome::SetKeyspace(r.string()?),
        0x0005 => Outcome::SchemaChange,
        other => return Err(protocol(&format!("unexpected result kind {other}"))),
    })
}

fn parse_prepared(body: &[u8]) -> Result<Prepared, DbError> {
    let mut r = Reader::new(body);
    if r.i32()? != 0x0004 {
        return Err(protocol("PREPARE did not return a prepared statement"));
    }
    let id = r.short_bytes()?.to_vec();
    let flags = r.i32()?;
    let count = r.i32()?;
    // v4: partition key indexes of the bound variables.
    let pk = r.i32()?;
    for _ in 0..pk.max(0) {
        r.u16()?;
    }
    let params = col_specs(&mut r, flags, count)?;
    Ok(Prepared { id, params })
}

fn parse_error(body: &[u8]) -> ServerError {
    let mut r = Reader::new(body);
    let code = r.i32().unwrap_or(0);
    let message = r.string().unwrap_or_else(|_| "Cassandra error".into());
    ServerError { code, message }
}

impl Conn {
    /// Connect, start up and log in (`user` empty = no credentials).
    pub async fn connect(host: &str, port: u16, tls: &Tls, user: &str, password: &str) -> Result<Self, DbError> {
        let mut c = Self {
            io: BufReader::new(net::connect(host, port, tls).await?),
            broken: false,
            keyspace: None,
            prepared: HashMap::new(),
        };
        let mut body = Vec::new();
        body.extend_from_slice(&1u16.to_be_bytes());
        put_string(&mut body, "CQL_VERSION");
        put_string(&mut body, "3.0.0");
        let (op, reply) = c.request(OP_STARTUP, &body).await?;
        match op {
            OP_READY => Ok(c),
            OP_AUTHENTICATE => {
                if user.is_empty() {
                    return Err(DbError::new(
                        "the server requires authentication — enter a user and password",
                    ));
                }
                let mut token = vec![0u8];
                token.extend_from_slice(user.as_bytes());
                token.push(0);
                token.extend_from_slice(password.as_bytes());
                let mut body = Vec::new();
                put_bytes(&mut body, Some(&token));
                match c.request(OP_AUTH_RESPONSE, &body).await? {
                    (OP_AUTH_SUCCESS, _) => Ok(c),
                    (OP_AUTH_CHALLENGE, _) => Err(DbError::new(
                        "the server asked for a SASL mechanism other than PLAIN — not supported",
                    )),
                    (OP_ERROR, e) => Err(parse_error(&e).into()),
                    (op, _) => Err(protocol(&format!("unexpected reply 0x{op:02x} to AUTH_RESPONSE"))),
                }
            }
            OP_ERROR => Err(parse_error(&reply).into()),
            op => Err(protocol(&format!("unexpected reply 0x{op:02x} to STARTUP"))),
        }
    }

    async fn request(&mut self, opcode: u8, body: &[u8]) -> Result<(u8, Vec<u8>), DbError> {
        let res = tokio::time::timeout(REQUEST_TIMEOUT, self.roundtrip(opcode, body)).await;
        let res = res.unwrap_or_else(|_| Err(DbError::new("Cassandra request timed out")));
        if res.is_err() {
            self.broken = true;
        }
        res
    }

    async fn roundtrip(&mut self, opcode: u8, body: &[u8]) -> Result<(u8, Vec<u8>), DbError> {
        let mut frame = Vec::with_capacity(9 + body.len());
        frame.push(VERSION);
        frame.push(0); // flags: no compression, no tracing
        frame.extend_from_slice(&0i16.to_be_bytes());
        frame.push(opcode);
        frame.extend_from_slice(&(body.len() as i32).to_be_bytes());
        frame.extend_from_slice(body);
        let w = self.io.get_mut();
        w.write_all(&frame).await.map_err(io_error)?;
        w.flush().await.map_err(io_error)?;
        loop {
            let mut header = [0u8; 9];
            self.io.read_exact(&mut header).await.map_err(io_error)?;
            let len = i32::from_be_bytes(header[5..9].try_into().unwrap());
            if len < 0 || len as usize > MAX_FRAME {
                return Err(protocol("bad frame length"));
            }
            let mut body = vec![0u8; len as usize];
            self.io.read_exact(&mut body).await.map_err(io_error)?;
            let (version, stream, op) = (header[0], i16::from_be_bytes([header[2], header[3]]), header[4]);
            if version & 0x7f != VERSION {
                // The server speaks another version; its error says which.
                let e = if op == OP_ERROR { parse_error(&body).message } else { String::new() };
                return Err(DbError::new(format!(
                    "the server does not speak CQL protocol v4 (Cassandra 2.2+ / ScyllaDB needed) {e}"
                )));
            }
            // Server-pushed events use stream -1; we never REGISTER, but skip them.
            if stream < 0 {
                continue;
            }
            return Ok((op, body));
        }
    }

    fn outcome(op: u8, body: &[u8]) -> Reply<Outcome> {
        match op {
            OP_RESULT => Ok(Ok(parse_result(body)?)),
            OP_ERROR => Ok(Err(parse_error(body))),
            op => Err(protocol(&format!("unexpected reply 0x{op:02x}"))),
        }
    }

    /// An unprepared statement (the query editor, `USE`).
    pub async fn query(&mut self, cql: &str, page: &Page<'_>) -> Reply<Outcome> {
        let mut body = Vec::new();
        put_long_string(&mut body, cql);
        put_params(&mut body, page);
        let (op, reply) = self.request(OP_QUERY, &body).await?;
        let out = Self::outcome(op, &reply)?;
        if let Ok(Outcome::SetKeyspace(ks)) = &out {
            self.keyspace = Some(ks.clone());
        }
        Ok(out)
    }

    /// The statement prepared on this connection (cached by text).
    pub async fn prepare(&mut self, cql: &str) -> Reply<Arc<Prepared>> {
        if let Some(p) = self.prepared.get(cql) {
            return Ok(Ok(p.clone()));
        }
        let mut body = Vec::new();
        put_long_string(&mut body, cql);
        let (op, reply) = self.request(OP_PREPARE, &body).await?;
        match op {
            OP_RESULT => {
                let p = Arc::new(parse_prepared(&reply)?);
                self.prepared.insert(cql.to_string(), p.clone());
                Ok(Ok(p))
            }
            OP_ERROR => Ok(Err(parse_error(&reply))),
            op => Err(protocol(&format!("unexpected reply 0x{op:02x} to PREPARE"))),
        }
    }

    pub async fn execute(&mut self, p: &Prepared, page: &Page<'_>) -> Reply<Outcome> {
        let mut body = Vec::new();
        body.extend_from_slice(&(p.id.len() as u16).to_be_bytes());
        body.extend_from_slice(&p.id);
        put_params(&mut body, page);
        let (op, reply) = self.request(OP_EXECUTE, &body).await?;
        Self::outcome(op, &reply)
    }

    pub fn forget_prepared(&mut self, cql: &str) {
        self.prepared.remove(cql);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_parameters_encode_flags_in_order() {
        let mut out = Vec::new();
        let vals = [Some(vec![1u8]), None];
        put_params(
            &mut out,
            &Page { consistency: Consistency::LocalOne, values: &vals, page_size: Some(50), paging_state: Some(b"ps") },
        );
        assert_eq!(
            out,
            [
                0, 0x0A, 0x01 | 0x04 | 0x08, 0, 2, 0, 0, 0, 1, 1, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 50, 0, 0, 0, 2, b'p',
                b's'
            ]
        );
    }

    #[test]
    fn rows_parse_with_global_spec_and_paging_state() {
        let mut b = Vec::new();
        b.extend_from_slice(&(0x0001i32 | 0x0002).to_be_bytes());
        b.extend_from_slice(&2i32.to_be_bytes());
        put_bytes(&mut b, Some(b"next"));
        put_string(&mut b, "ks");
        put_string(&mut b, "t");
        put_string(&mut b, "id");
        b.extend_from_slice(&0x0009u16.to_be_bytes());
        put_string(&mut b, "tags");
        b.extend_from_slice(&0x0022u16.to_be_bytes());
        b.extend_from_slice(&0x000Du16.to_be_bytes());
        b.extend_from_slice(&1i32.to_be_bytes());
        put_bytes(&mut b, Some(&7i32.to_be_bytes()));
        put_bytes(&mut b, None);
        let rows = parse_rows(&mut Reader::new(&b)).unwrap();
        assert_eq!(rows.paging_state.as_deref(), Some(&b"next"[..]));
        assert_eq!(rows.columns[1].ty, CqlType::Set(Box::new(CqlType::Varchar)));
        assert_eq!(rows.rows, [vec![Some(7i32.to_be_bytes().to_vec()), None]]);
    }

    #[test]
    fn errors_keep_code_and_message() {
        let mut b = UNPREPARED.to_be_bytes().to_vec();
        put_string(&mut b, "Unprepared");
        let e = parse_error(&b);
        assert_eq!((e.code, e.message.as_str()), (UNPREPARED, "Unprepared"));
    }
}
