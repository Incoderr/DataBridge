//! CQL types: the native protocol's type options, decoding cells into
//! `Value` (collections, UDTs and tuples as one-line JSON, as the grid
//! shows documents) and encoding bound values back from the grid's text.
//!
//! Text forms: `timestamp` `2024-05-01 12:30:00.000Z` (input also takes
//! RFC 3339, a bare date or epoch milliseconds), `date` `2024-05-01`,
//! `time` `12:30:00.000000000`, `uuid` hyphenated, `blob` as bytes (input
//! `0x…` hex), `varint` / `decimal` as exact decimal text, `duration`
//! read-only (`1mo2d3h4m5s`). Map keys are JSON strings.

use std::fmt::Write as _;
use std::net::IpAddr;

use crate::core::error::DbError;
use crate::core::model::{ColumnKind, Value};

#[derive(Debug, Clone, PartialEq)]
pub enum CqlType {
    Custom(String),
    Ascii,
    Bigint,
    Blob,
    Boolean,
    Counter,
    Decimal,
    Double,
    Float,
    Int,
    Timestamp,
    Uuid,
    Varchar,
    Varint,
    Timeuuid,
    Inet,
    Date,
    Time,
    Smallint,
    Tinyint,
    Duration,
    List(Box<CqlType>),
    Map(Box<CqlType>, Box<CqlType>),
    Set(Box<CqlType>),
    Udt { name: String, fields: Vec<(String, CqlType)> },
    Tuple(Vec<CqlType>),
}

const DURATION_CLASS: &str = "org.apache.cassandra.db.marshal.DurationType";

/// A reader over a protocol body.
pub struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

fn short_body() -> DbError {
    DbError::new("Cassandra protocol error: truncated message")
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { b, pos: 0 }
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8], DbError> {
        let s = self.b.get(self.pos..self.pos + n).ok_or_else(short_body)?;
        self.pos += n;
        Ok(s)
    }

    pub fn u16(&mut self) -> Result<u16, DbError> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }

    pub fn i32(&mut self) -> Result<i32, DbError> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn string(&mut self) -> Result<String, DbError> {
        let n = self.u16()? as usize;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }

    /// `[bytes]`: an int length, negative = null.
    pub fn bytes(&mut self) -> Result<Option<&'a [u8]>, DbError> {
        let n = self.i32()?;
        if n < 0 { Ok(None) } else { self.take(n as usize).map(Some) }
    }

    pub fn short_bytes(&mut self) -> Result<&'a [u8], DbError> {
        let n = self.u16()? as usize;
        self.take(n)
    }

    pub fn rest(&self) -> &'a [u8] {
        &self.b[self.pos.min(self.b.len())..]
    }

    /// A `[option]` type description.
    pub fn cql_type(&mut self) -> Result<CqlType, DbError> {
        Ok(match self.u16()? {
            0x0000 => {
                let class = self.string()?;
                if class == DURATION_CLASS { CqlType::Duration } else { CqlType::Custom(class) }
            }
            0x0001 => CqlType::Ascii,
            0x0002 => CqlType::Bigint,
            0x0003 => CqlType::Blob,
            0x0004 => CqlType::Boolean,
            0x0005 => CqlType::Counter,
            0x0006 => CqlType::Decimal,
            0x0007 => CqlType::Double,
            0x0008 => CqlType::Float,
            0x0009 => CqlType::Int,
            0x000B => CqlType::Timestamp,
            0x000C => CqlType::Uuid,
            0x000D => CqlType::Varchar,
            0x000E => CqlType::Varint,
            0x000F => CqlType::Timeuuid,
            0x0010 => CqlType::Inet,
            0x0011 => CqlType::Date,
            0x0012 => CqlType::Time,
            0x0013 => CqlType::Smallint,
            0x0014 => CqlType::Tinyint,
            0x0015 => CqlType::Duration,
            0x0020 => CqlType::List(Box::new(self.cql_type()?)),
            0x0021 => CqlType::Map(Box::new(self.cql_type()?), Box::new(self.cql_type()?)),
            0x0022 => CqlType::Set(Box::new(self.cql_type()?)),
            0x0030 => {
                let _keyspace = self.string()?;
                let name = self.string()?;
                let n = self.u16()?;
                let mut fields = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    fields.push((self.string()?, self.cql_type()?));
                }
                CqlType::Udt { name, fields }
            }
            0x0031 => {
                let n = self.u16()?;
                let mut items = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    items.push(self.cql_type()?);
                }
                CqlType::Tuple(items)
            }
            other => return Err(DbError::new(format!("Cassandra protocol error: unknown type 0x{other:04x}"))),
        })
    }
}

/// The grid's column kind for a CQL type name from `system_schema`
/// (`int`, `frozen<map<text, int>>`, …).
pub fn kind_of(type_name: &str) -> ColumnKind {
    let t = type_name.trim().to_ascii_lowercase();
    let base = t.split('<').next().unwrap_or("").trim();
    match base {
        "int" | "bigint" | "smallint" | "tinyint" | "counter" => ColumnKind::Int,
        "float" | "double" => ColumnKind::Float,
        "boolean" => ColumnKind::Bool,
        "timestamp" | "date" | "time" => ColumnKind::Date,
        "uuid" | "timeuuid" => ColumnKind::Uuid,
        "blob" => ColumnKind::Binary,
        "list" | "set" | "map" | "tuple" | "frozen" | "vector" => ColumnKind::Json,
        "ascii" | "text" | "varchar" | "inet" | "varint" | "decimal" | "duration" => ColumnKind::Text,
        // Anything else is a user-defined type.
        _ => ColumnKind::Json,
    }
}

// ---------------- decoding ----------------

fn be_int(b: &[u8]) -> Option<i64> {
    if b.is_empty() || b.len() > 8 {
        return None;
    }
    let mut v: i64 = if b[0] & 0x80 != 0 { -1 } else { 0 };
    for &x in b {
        v = (v << 8) | x as i64;
    }
    Some(v)
}

/// A two's complement big-endian integer of any length as decimal text.
fn varint_text(b: &[u8]) -> String {
    if let Some(v) = be_int(b) {
        return v.to_string();
    }
    let neg = b.first().is_some_and(|x| x & 0x80 != 0);
    // Magnitude: negate in place for negatives.
    let mut mag: Vec<u8> = b.to_vec();
    if neg {
        let mut carry = 1u16;
        for x in mag.iter_mut().rev() {
            let v = (!*x) as u16 + carry;
            *x = v as u8;
            carry = v >> 8;
        }
    }
    let mut digits = Vec::new();
    while mag.iter().any(|&x| x != 0) {
        let mut rem = 0u32;
        for x in mag.iter_mut() {
            let cur = (rem << 8) | *x as u32;
            *x = (cur / 10) as u8;
            rem = cur % 10;
        }
        digits.push(b'0' + rem as u8);
    }
    if digits.is_empty() {
        digits.push(b'0');
    }
    if neg {
        digits.push(b'-');
    }
    digits.reverse();
    String::from_utf8(digits).unwrap_or_default()
}

fn decimal_text(b: &[u8]) -> Option<String> {
    if b.len() < 4 {
        return None;
    }
    let scale = i32::from_be_bytes(b[..4].try_into().ok()?);
    let unscaled = varint_text(&b[4..]);
    let (neg, digits) = match unscaled.strip_prefix('-') {
        Some(d) => (true, d.to_string()),
        None => (false, unscaled),
    };
    let body = if scale <= 0 {
        format!("{digits}{}", "0".repeat((-scale) as usize))
    } else {
        let s = scale as usize;
        let padded = if digits.len() <= s { format!("{}{digits}", "0".repeat(s - digits.len() + 1)) } else { digits };
        let (i, f) = padded.split_at(padded.len() - s);
        format!("{i}.{f}")
    };
    Some(if neg { format!("-{body}") } else { body })
}

/// Unsigned vint (protocol v5 / duration): the first byte's leading ones
/// count the extra bytes.
fn read_vint(b: &[u8], pos: &mut usize) -> Option<i64> {
    let first = *b.get(*pos)?;
    let extra = first.leading_ones() as usize;
    let mut v = (first as u64) & (0xffu64 >> extra.min(8));
    for i in 0..extra {
        v = (v << 8) | *b.get(*pos + 1 + i)? as u64;
    }
    *pos += 1 + extra;
    // Zigzag.
    Some(((v >> 1) as i64) ^ -((v & 1) as i64))
}

fn duration_text(b: &[u8]) -> Option<String> {
    let mut pos = 0;
    let months = read_vint(b, &mut pos)?;
    let days = read_vint(b, &mut pos)?;
    let mut nanos = read_vint(b, &mut pos)?;
    let mut s = String::new();
    if months < 0 || days < 0 || nanos < 0 {
        s.push('-');
        nanos = nanos.abs();
    }
    let (years, months) = (months.abs() / 12, months.abs() % 12);
    if years != 0 {
        let _ = write!(s, "{years}y");
    }
    if months != 0 {
        let _ = write!(s, "{months}mo");
    }
    if days != 0 {
        let _ = write!(s, "{}d", days.abs());
    }
    for (unit, size) in [("h", 3_600_000_000_000i64), ("m", 60_000_000_000), ("s", 1_000_000_000), ("ms", 1_000_000), ("us", 1_000), ("ns", 1)] {
        if nanos >= size {
            let _ = write!(s, "{}{unit}", nanos / size);
            nanos %= size;
        }
    }
    if s.is_empty() || s == "-" {
        s = "0s".into();
    }
    Some(s)
}

fn timestamp_text(ms: i64) -> String {
    match chrono::DateTime::from_timestamp_millis(ms) {
        Some(t) => t.format("%Y-%m-%d %H:%M:%S%.3fZ").to_string(),
        None => ms.to_string(),
    }
}

fn date_text(raw: u32) -> String {
    let days = raw as i64 - (1i64 << 31);
    chrono::NaiveDate::from_ymd_opt(1970, 1, 1)
        .and_then(|e| e.checked_add_signed(chrono::Duration::days(days)))
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| days.to_string())
}

fn time_text(nanos: i64) -> String {
    let s = nanos / 1_000_000_000;
    format!("{:02}:{:02}:{:02}.{:09}", s / 3600, s / 60 % 60, s % 60, nanos % 1_000_000_000)
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// The elements of a list / set (`per = 1`) or the keys and values of a
/// map (`per = 2`: the count is of pairs).
fn items(b: &[u8], per: i32) -> Result<Vec<Option<&[u8]>>, DbError> {
    let mut r = Reader::new(b);
    let n = r.i32()?.max(0) * per;
    (0..n).map(|_| r.bytes()).collect()
}

/// A cell (or a collection element) as a JSON fragment.
pub fn decode_json(t: &CqlType, b: Option<&[u8]>) -> String {
    let Some(b) = b else { return "null".into() };
    match t {
        CqlType::List(e) | CqlType::Set(e) => match items(b, 1) {
            Ok(v) => format!("[{}]", v.iter().map(|x| decode_json(e, *x)).collect::<Vec<_>>().join(",")),
            Err(_) => "null".into(),
        },
        CqlType::Map(k, v) => match items(b, 2) {
            Ok(kv) => {
                let pairs: Vec<String> = kv
                    .chunks(2)
                    .filter(|p| p.len() == 2)
                    .map(|p| {
                        let key = match decode_value(k, p[0]) {
                            Value::Str(s) => s,
                            other => other.edit_string(),
                        };
                        format!("{}:{}", json_str(&key), decode_json(v, p[1]))
                    })
                    .collect();
                format!("{{{}}}", pairs.join(","))
            }
            Err(_) => "null".into(),
        },
        CqlType::Udt { fields, .. } => {
            let mut r = Reader::new(b);
            let parts: Vec<String> = fields
                .iter()
                .map(|(name, ft)| {
                    // A UDT may carry fewer fields than its type (added later).
                    let cell = if r.rest().is_empty() { None } else { r.bytes().ok().flatten() };
                    format!("{}:{}", json_str(name), decode_json(ft, cell))
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        CqlType::Tuple(ts) => {
            let mut r = Reader::new(b);
            let parts: Vec<String> = ts
                .iter()
                .map(|ft| decode_json(ft, if r.rest().is_empty() { None } else { r.bytes().ok().flatten() }))
                .collect();
            format!("[{}]", parts.join(","))
        }
        scalar => match decode_value(scalar, Some(b)) {
            Value::Null => "null".into(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) if f.is_finite() => f.to_string(),
            Value::Bool(v) => v.to_string(),
            Value::Bytes(x) => json_str(&format!("0x{}", hex(&x))),
            other => json_str(&other.edit_string()),
        },
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A cell as a grid value.
pub fn decode_value(t: &CqlType, b: Option<&[u8]>) -> Value {
    let Some(b) = b else { return Value::Null };
    let text = |s: String| Value::Str(s);
    match t {
        CqlType::Ascii | CqlType::Varchar => text(String::from_utf8_lossy(b).into_owned()),
        CqlType::Bigint | CqlType::Counter | CqlType::Int | CqlType::Smallint | CqlType::Tinyint => {
            be_int(b).map_or(Value::Null, Value::Int)
        }
        CqlType::Boolean => Value::Bool(b.first().is_some_and(|x| *x != 0)),
        CqlType::Double if b.len() == 8 => Value::Float(f64::from_be_bytes(b.try_into().unwrap())),
        CqlType::Float if b.len() == 4 => Value::Float(f32::from_be_bytes(b.try_into().unwrap()) as f64),
        CqlType::Varint => text(varint_text(b)),
        CqlType::Decimal => decimal_text(b).map_or(Value::Null, text),
        CqlType::Timestamp => be_int(b).map_or(Value::Null, |ms| text(timestamp_text(ms))),
        CqlType::Date if b.len() == 4 => text(date_text(u32::from_be_bytes(b.try_into().unwrap()))),
        CqlType::Time => be_int(b).map_or(Value::Null, |n| text(time_text(n))),
        CqlType::Uuid | CqlType::Timeuuid => match uuid::Uuid::from_slice(b) {
            Ok(u) => text(u.hyphenated().to_string()),
            Err(_) => Value::Bytes(b.to_vec()),
        },
        CqlType::Inet => match b.len() {
            4 => text(IpAddr::from(<[u8; 4]>::try_from(b).unwrap()).to_string()),
            16 => text(IpAddr::from(<[u8; 16]>::try_from(b).unwrap()).to_string()),
            _ => Value::Bytes(b.to_vec()),
        },
        CqlType::Duration => duration_text(b).map_or(Value::Bytes(b.to_vec()), text),
        CqlType::List(_) | CqlType::Set(_) | CqlType::Map(..) | CqlType::Udt { .. } | CqlType::Tuple(_) => {
            text(decode_json(t, Some(b)))
        }
        _ => Value::Bytes(b.to_vec()),
    }
}

// ---------------- encoding ----------------

fn bad(t: &CqlType, what: &str) -> DbError {
    DbError::new(format!("expected {} for {}", what, type_label(t)))
}

pub fn type_label(t: &CqlType) -> String {
    match t {
        CqlType::Custom(c) => c.rsplit('.').next().unwrap_or(c).to_string(),
        CqlType::List(e) => format!("list<{}>", type_label(e)),
        CqlType::Set(e) => format!("set<{}>", type_label(e)),
        CqlType::Map(k, v) => format!("map<{}, {}>", type_label(k), type_label(v)),
        CqlType::Udt { name, .. } => name.clone(),
        CqlType::Tuple(ts) => format!("tuple<{}>", ts.iter().map(type_label).collect::<Vec<_>>().join(", ")),
        other => format!("{other:?}").to_ascii_lowercase(),
    }
}

/// Decimal text → two's complement big-endian bytes (i128 range).
fn varint_bytes(v: i128) -> Vec<u8> {
    let b = v.to_be_bytes();
    // Drop redundant sign bytes.
    let mut start = 0;
    while start < 15 {
        let (x, next) = (b[start], b[start + 1]);
        if (x == 0 && next & 0x80 == 0) || (x == 0xff && next & 0x80 != 0) {
            start += 1;
        } else {
            break;
        }
    }
    b[start..].to_vec()
}

fn parse_decimal(s: &str) -> Option<(i128, i32)> {
    let s = s.trim();
    let (mant, exp) = match s.find(['e', 'E']) {
        Some(i) => (&s[..i], s[i + 1..].parse::<i32>().ok()?),
        None => (s, 0),
    };
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    let digits = format!("{int}{frac}");
    let unscaled: i128 = digits.parse().ok()?;
    Some((unscaled, frac.len() as i32 - exp))
}

fn parse_timestamp(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Ok(ms) = s.parse::<i64>() {
        return Some(ms);
    }
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(&s.replacen(' ', "T", 1)) {
        return Some(t.timestamp_millis());
    }
    let naive = s.trim_end_matches(['Z', 'z']);
    for f in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M"] {
        if let Ok(t) = chrono::NaiveDateTime::parse_from_str(naive, f) {
            return Some(t.and_utc().timestamp_millis());
        }
    }
    chrono::NaiveDate::parse_from_str(naive, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|t| t.and_utc().timestamp_millis())
}

fn parse_time(s: &str) -> Option<i64> {
    let (hms, frac) = s.trim().split_once('.').unwrap_or((s.trim(), ""));
    let mut it = hms.split(':').map(|p| p.parse::<i64>().ok());
    let (h, m, sec) = (it.next()??, it.next()??, it.next().unwrap_or(Some(0))?);
    if frac.len() > 9 || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let nanos: i64 = if frac.is_empty() { 0 } else { format!("{frac:0<9}").parse().ok()? };
    Some(((h * 60 + m) * 60 + sec) * 1_000_000_000 + nanos)
}

/// Text (the grid's input, or a JSON string element) as a scalar.
fn encode_text(t: &CqlType, s: &str) -> Result<Vec<u8>, DbError> {
    let st = s.trim();
    let int = |what| st.parse::<i64>().map_err(|_| bad(t, what));
    Ok(match t {
        CqlType::Ascii | CqlType::Varchar => s.as_bytes().to_vec(),
        CqlType::Bigint | CqlType::Counter => int("an integer")?.to_be_bytes().to_vec(),
        CqlType::Int => i32::try_from(int("an integer")?).map_err(|_| bad(t, "a 32-bit integer"))?.to_be_bytes().to_vec(),
        CqlType::Smallint => i16::try_from(int("an integer")?).map_err(|_| bad(t, "a 16-bit integer"))?.to_be_bytes().to_vec(),
        CqlType::Tinyint => i8::try_from(int("an integer")?).map_err(|_| bad(t, "an 8-bit integer"))?.to_be_bytes().to_vec(),
        CqlType::Varint => varint_bytes(st.parse::<i128>().map_err(|_| bad(t, "an integer"))?),
        CqlType::Decimal => {
            let (unscaled, scale) = parse_decimal(st).ok_or_else(|| bad(t, "a number"))?;
            let mut v = scale.to_be_bytes().to_vec();
            v.extend(varint_bytes(unscaled));
            v
        }
        CqlType::Double => st.parse::<f64>().map_err(|_| bad(t, "a number"))?.to_be_bytes().to_vec(),
        CqlType::Float => st.parse::<f32>().map_err(|_| bad(t, "a number"))?.to_be_bytes().to_vec(),
        CqlType::Boolean => match st.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => vec![1],
            "false" | "0" | "no" => vec![0],
            _ => return Err(bad(t, "true/false")),
        },
        CqlType::Uuid | CqlType::Timeuuid => uuid::Uuid::parse_str(st).map_err(|_| bad(t, "a UUID"))?.as_bytes().to_vec(),
        CqlType::Timestamp => parse_timestamp(st).ok_or_else(|| bad(t, "a date-time"))?.to_be_bytes().to_vec(),
        CqlType::Date => {
            let d = chrono::NaiveDate::parse_from_str(st, "%Y-%m-%d").map_err(|_| bad(t, "YYYY-MM-DD"))?;
            let days = d.signed_duration_since(chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()).num_days();
            ((days + (1i64 << 31)) as u32).to_be_bytes().to_vec()
        }
        CqlType::Time => parse_time(st).ok_or_else(|| bad(t, "HH:MM:SS"))?.to_be_bytes().to_vec(),
        CqlType::Inet => match st.parse::<IpAddr>().map_err(|_| bad(t, "an IP address"))? {
            IpAddr::V4(a) => a.octets().to_vec(),
            IpAddr::V6(a) => a.octets().to_vec(),
        },
        CqlType::Blob => {
            let h = st.strip_prefix("0x").or_else(|| st.strip_prefix("0X")).ok_or_else(|| bad(t, "0x… hex"))?;
            if h.len() % 2 != 0 {
                return Err(bad(t, "0x… hex"));
            }
            (0..h.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&h[i..i + 2], 16))
                .collect::<Result<_, _>>()
                .map_err(|_| bad(t, "0x… hex"))?
        }
        CqlType::List(_) | CqlType::Set(_) | CqlType::Map(..) | CqlType::Udt { .. } | CqlType::Tuple(_) => {
            let j: serde_json::Value =
                serde_json::from_str(st).map_err(|e| DbError::new(format!("{}: invalid JSON ({e})", type_label(t))))?;
            return encode_json(t, &j);
        }
        CqlType::Duration | CqlType::Custom(_) => {
            return Err(DbError::new(format!("{} values cannot be edited here", type_label(t))));
        }
    })
}

fn put_cell(out: &mut Vec<u8>, cell: Option<Vec<u8>>) {
    match cell {
        Some(b) => {
            out.extend_from_slice(&(b.len() as i32).to_be_bytes());
            out.extend(b);
        }
        None => out.extend_from_slice(&(-1i32).to_be_bytes()),
    }
}

/// A JSON value (a collection, UDT or tuple, or one of their elements).
fn encode_json(t: &CqlType, j: &serde_json::Value) -> Result<Vec<u8>, DbError> {
    use serde_json::Value as J;
    let elem = |t: &CqlType, j: &J| -> Result<Option<Vec<u8>>, DbError> {
        if j.is_null() { Ok(None) } else { encode_json(t, j).map(Some) }
    };
    match (t, j) {
        (CqlType::List(e) | CqlType::Set(e), J::Array(xs)) => {
            let mut out = (xs.len() as i32).to_be_bytes().to_vec();
            for x in xs {
                put_cell(&mut out, Some(encode_json(e, x)?));
            }
            Ok(out)
        }
        (CqlType::Map(k, v), J::Object(m)) => {
            let mut out = (m.len() as i32).to_be_bytes().to_vec();
            for (key, val) in m {
                put_cell(&mut out, Some(encode_text(k, key)?));
                put_cell(&mut out, Some(encode_json(v, val)?));
            }
            Ok(out)
        }
        (CqlType::Udt { fields, .. }, J::Object(m)) => {
            let mut out = Vec::new();
            for (name, ft) in fields {
                put_cell(&mut out, match m.get(name) { Some(x) => elem(ft, x)?, None => None });
            }
            Ok(out)
        }
        (CqlType::Tuple(ts), J::Array(xs)) => {
            let mut out = Vec::new();
            for (i, ft) in ts.iter().enumerate() {
                put_cell(&mut out, match xs.get(i) { Some(x) => elem(ft, x)?, None => None });
            }
            Ok(out)
        }
        (CqlType::List(_) | CqlType::Set(_) | CqlType::Tuple(_), _) => Err(bad(t, "a JSON array")),
        (CqlType::Map(..) | CqlType::Udt { .. }, _) => Err(bad(t, "a JSON object")),
        (_, J::String(s)) => encode_text(t, s),
        (_, J::Number(n)) => encode_text(t, &n.to_string()),
        (_, J::Bool(b)) => encode_text(t, if *b { "true" } else { "false" }),
        _ => Err(bad(t, "a scalar")),
    }
}

/// A grid value as a bound parameter (`None` = null).
pub fn encode_value(t: &CqlType, v: &Value) -> Result<Option<Vec<u8>>, DbError> {
    Ok(Some(match (t, v) {
        (_, Value::Null) => return Ok(None),
        (CqlType::Blob, Value::Bytes(b)) => b.clone(),
        (CqlType::Boolean, Value::Bool(b)) => vec![*b as u8],
        (CqlType::Double, Value::Float(f)) => f.to_be_bytes().to_vec(),
        (CqlType::Float, Value::Float(f)) => (*f as f32).to_be_bytes().to_vec(),
        (_, other) => encode_text(t, &other.edit_string())?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rt(t: &CqlType, text: &str) -> Value {
        let b = encode_text(t, text).unwrap();
        decode_value(t, Some(&b))
    }

    #[test]
    fn scalars_round_trip() {
        assert_eq!(rt(&CqlType::Int, "-42"), Value::Int(-42));
        assert_eq!(rt(&CqlType::Varint, "123456789012345678901234567"), Value::Str("123456789012345678901234567".into()));
        assert_eq!(rt(&CqlType::Varint, "-129"), Value::Str("-129".into()));
        assert_eq!(rt(&CqlType::Decimal, "-12.050"), Value::Str("-12.050".into()));
        assert_eq!(rt(&CqlType::Decimal, "0.001"), Value::Str("0.001".into()));
        assert_eq!(rt(&CqlType::Timestamp, "2024-05-01T12:30:00Z"), Value::Str("2024-05-01 12:30:00.000Z".into()));
        assert_eq!(rt(&CqlType::Timestamp, "2024-05-01"), Value::Str("2024-05-01 00:00:00.000Z".into()));
        assert_eq!(rt(&CqlType::Date, "1969-12-31"), Value::Str("1969-12-31".into()));
        assert_eq!(rt(&CqlType::Time, "01:02:03.5"), Value::Str("01:02:03.500000000".into()));
        assert_eq!(rt(&CqlType::Inet, "::1"), Value::Str("::1".into()));
        let u = "6ba7b810-9dad-11d1-80b4-00c04fd430c8";
        assert_eq!(rt(&CqlType::Timeuuid, u), Value::Str(u.into()));
        assert_eq!(rt(&CqlType::Blob, "0xCAFE"), Value::Bytes(vec![0xca, 0xfe]));
        assert!(encode_text(&CqlType::Int, "3000000000").is_err());
    }

    #[test]
    fn big_varints_print_exactly() {
        // -2^70
        let mut b = vec![0xff, 0xc0];
        b.extend([0u8; 8]);
        assert_eq!(varint_text(&b), "-1180591620717411303424");
    }

    #[test]
    fn collections_round_trip_as_json() {
        let m = CqlType::Map(Box::new(CqlType::Varchar), Box::new(CqlType::List(Box::new(CqlType::Int))));
        assert_eq!(rt(&m, r#"{"a":[1,2],"b":[]}"#), Value::Str(r#"{"a":[1,2],"b":[]}"#.into()));
        let udt = CqlType::Udt {
            name: "address".into(),
            fields: vec![("street".into(), CqlType::Varchar), ("zip".into(), CqlType::Int)],
        };
        assert_eq!(rt(&udt, r#"{"zip":7}"#), Value::Str(r#"{"street":null,"zip":7}"#.into()));
        let tup = CqlType::Tuple(vec![CqlType::Int, CqlType::Varchar]);
        assert_eq!(rt(&tup, r#"[1,"x"]"#), Value::Str(r#"[1,"x"]"#.into()));
        assert!(encode_text(&CqlType::Set(Box::new(CqlType::Int)), "{}").is_err());
    }

    #[test]
    fn durations_read_as_text() {
        // 14 months, 3 days, 1h 30m: zigzag vints.
        let nanos: i64 = 5_400_000_000_000;
        let zz = |v: i64| ((v << 1) ^ (v >> 63)) as u64;
        let mut b = vec![zz(14) as u8, zz(3) as u8];
        let n = zz(nanos);
        // 9-byte vint: 0xff then 8 bytes.
        b.push(0xff);
        b.extend(n.to_be_bytes());
        assert_eq!(duration_text(&b).unwrap(), "1y2mo3d1h30m");
    }

    #[test]
    fn schema_types_pick_grid_kinds() {
        assert_eq!(kind_of("bigint"), ColumnKind::Int);
        assert_eq!(kind_of("frozen<map<text, int>>"), ColumnKind::Json);
        assert_eq!(kind_of("timeuuid"), ColumnKind::Uuid);
        assert_eq!(kind_of("address"), ColumnKind::Json);
    }
}
