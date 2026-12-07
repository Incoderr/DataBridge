//! Where and as whom to connect: a URL or the wizard's fields.
//!
//! `cassandra://[user:password@]host[:port][,host2[:port]…][/keyspace]`
//! (`scylla://` and `cql://` alike; contact points are tried in order).
//! Query: `ssl` / `tls` (TLS on), `insecure` (skip certificate checks),
//! `ca_file` (extra trusted CAs), `keyspace`.

use crate::core::error::DbError;
use crate::core::model::DbConnection;
use crate::drivers::net::Tls;

pub const DEFAULT_PORT: u16 = 9042;

#[derive(Debug, Clone)]
pub struct Target {
    pub hosts: Vec<(String, u16)>,
    pub user: String,
    pub password: String,
    pub keyspace: Option<String>,
    pub tls: Tls,
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = b
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_host(h: &str) -> Option<(String, u16)> {
    let (host, port) = if let Some(close) = h.find(']') {
        let (host, t) = h.split_at(close + 1);
        let port = match t.strip_prefix(':') {
            Some(p) => p.parse().ok()?,
            None => DEFAULT_PORT,
        };
        (host.to_string(), port)
    } else {
        match h.rsplit_once(':') {
            Some((host, p)) => (host.to_string(), p.parse().ok()?),
            None => (h.to_string(), DEFAULT_PORT),
        }
    };
    Some((if host.is_empty() { "localhost".into() } else { host }, port))
}

pub fn parse_url(url: &str) -> Result<Target, DbError> {
    let bad = || DbError::new("invalid Cassandra URL — expected cassandra://user:password@host:9042/keyspace");
    let (scheme, rest) = url.trim().split_once("://").ok_or_else(bad)?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "cassandra" | "scylla" | "scylladb" | "cql") {
        return Err(bad());
    }
    let (authority, tail) = match rest.find(['/', '?', '#']) {
        Some(ix) => rest.split_at(ix),
        None => (rest, ""),
    };
    let tail = tail.split('#').next().unwrap_or("");
    let (path, query) = tail.split_once('?').unwrap_or((tail, ""));
    let params: Vec<(String, String)> = query
        .split('&')
        .filter(|kv| !kv.is_empty())
        .map(|kv| match kv.split_once('=') {
            Some((k, v)) => (k.to_ascii_lowercase(), percent_decode(v)),
            None => (kv.to_ascii_lowercase(), String::new()),
        })
        .collect();
    let param = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let truthy = |k: &str| {
        param(k).is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "" | "true" | "1" | "yes" | "require"))
    };
    let (userinfo, hostlist) = match authority.rsplit_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, authority),
    };
    let (user, password) = match userinfo {
        Some(u) => match u.split_once(':') {
            Some((u, p)) => (percent_decode(u), percent_decode(p)),
            None => (percent_decode(u), String::new()),
        },
        None => (String::new(), String::new()),
    };
    let mut hosts = Vec::new();
    for h in hostlist.split(',').filter(|h| !h.is_empty()) {
        hosts.push(parse_host(h).ok_or_else(bad)?);
    }
    if hosts.is_empty() {
        hosts.push(("localhost".into(), DEFAULT_PORT));
    }
    let keyspace = match path.trim_matches('/') {
        "" => param("keyspace").map(String::from),
        k => Some(percent_decode(k)),
    }
    .filter(|k| !k.is_empty());
    Ok(Target {
        hosts,
        user,
        password,
        keyspace,
        tls: Tls {
            enabled: truthy("ssl") || truthy("tls"),
            insecure: truthy("insecure") || truthy("tls_insecure"),
            ca_file: param("ca_file").map(String::from),
        },
    })
}

pub fn from_connection(conn: &DbConnection) -> Result<Target, DbError> {
    if let Some(url) = conn.url.as_deref().filter(|u| !u.trim().is_empty()) {
        return parse_url(url);
    }
    Ok(Target {
        hosts: vec![(
            if conn.host.is_empty() { "localhost".into() } else { conn.host.clone() },
            if conn.port == 0 { DEFAULT_PORT } else { conn.port },
        )],
        user: conn.user.clone(),
        password: conn.password.clone(),
        keyspace: Some(conn.database.trim().to_string()).filter(|k| !k.is_empty()),
        tls: Tls::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_parse() {
        let t = parse_url("cassandra://app:p%40ss@n1,n2:9043/shop?ssl=true&insecure=1").unwrap();
        assert_eq!(t.hosts, [("n1".to_string(), 9042), ("n2".to_string(), 9043)]);
        assert_eq!((t.user.as_str(), t.password.as_str(), t.keyspace.as_deref()), ("app", "p@ss", Some("shop")));
        assert!(t.tls.enabled && t.tls.insecure);
        let t = parse_url("scylla://localhost").unwrap();
        assert_eq!((t.hosts[0].1, t.keyspace, t.user.as_str()), (9042, None, ""));
        assert!(parse_url("redis://x").is_err());
    }
}
