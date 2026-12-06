//! Where and as whom to connect: a Redis URL, or the wizard's fields.
//!
//! - `redis://[[user]:password@]host[:port][/db]`, `rediss://` (TLS);
//!   `valkey(s)://`, `keydb://`, `dragonfly://` alike. Several
//!   `host:port`, comma-separated, are cluster seeds (tried in order).
//! - Sentinel: `redis+sentinel://[[user]:password@]s1:26379,s2:26379/mymaster[/db]`
//!   (`rediss+sentinel://` for TLS, `redis-sentinel://` too). The master
//!   name may also come as `#mymaster` (then the path is the db, Lettuce
//!   style) or `?master=` / `?service_name=`. The userinfo credentials
//!   are the master's; the sentinels' own are `sentinel_user` /
//!   `sentinel_password` (masked like the password, `model::SECRET_PARAMS`).
//! - Query: `db`, `tls` / `ssl`, `insecure` (or `ssl_cert_reqs=none`),
//!   `ca_file`.

use crate::core::error::DbError;
use crate::core::model::DbConnection;
use crate::drivers::net::Tls;

pub const DEFAULT_PORT: u16 = 6379;
pub const SENTINEL_PORT: u16 = 26379;

#[derive(Debug, Clone)]
pub struct Sentinel {
    pub master: String,
    pub user: Option<String>,
    pub password: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Target {
    /// Seeds: the server, cluster nodes, or the sentinels.
    pub hosts: Vec<(String, u16)>,
    pub user: Option<String>,
    pub password: String,
    pub db: u32,
    pub tls: Tls,
    pub sentinel: Option<Sentinel>,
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

pub fn parse_db_index(s: &str) -> Option<u32> {
    let s = s.trim();
    s.strip_prefix("db").unwrap_or(s).parse().ok()
}

fn parse_host(h: &str, default: u16) -> Option<(String, u16)> {
    let (host, port) = if let Some(close) = h.find(']') {
        let (host, t) = h.split_at(close + 1);
        let port = match t.strip_prefix(':') {
            Some(p) => p.parse().ok()?,
            None => default,
        };
        (host.to_string(), port)
    } else {
        match h.rsplit_once(':') {
            Some((host, p)) => (host.to_string(), p.parse().ok()?),
            None => (h.to_string(), default),
        }
    };
    Some((if host.is_empty() { "localhost".into() } else { host }, port))
}

pub fn parse_url(url: &str) -> Result<Target, DbError> {
    let bad = || {
        DbError::new(
            "invalid Redis URL — expected redis://user:password@host:6379/0 (rediss:// for TLS, \
             redis+sentinel://host:26379/mymaster for Sentinel)",
        )
    };
    let (scheme, rest) = url.trim().split_once("://").ok_or_else(bad)?;
    let (tls_scheme, sentinel) = match scheme.to_ascii_lowercase().as_str() {
        "redis" | "valkey" | "keydb" | "dragonfly" => (false, false),
        "rediss" | "valkeys" => (true, false),
        "redis+sentinel" | "redis-sentinel" | "valkey+sentinel" => (false, true),
        "rediss+sentinel" | "rediss-sentinel" | "valkeys+sentinel" => (true, true),
        _ => return Err(bad()),
    };
    let (authority, tail) = match rest.find(['/', '?', '#']) {
        Some(ix) => rest.split_at(ix),
        None => (rest, ""),
    };
    let (tail, fragment) = match tail.split_once('#') {
        Some((t, f)) => (t, Some(percent_decode(f)).filter(|f| !f.is_empty())),
        None => (tail, None),
    };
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
        param(k).is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "" | "true" | "1" | "yes"))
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
    let default_port = if sentinel { SENTINEL_PORT } else { DEFAULT_PORT };
    let mut hosts = Vec::new();
    for h in hostlist.split(',').filter(|h| !h.is_empty()) {
        hosts.push(parse_host(h, default_port).ok_or_else(bad)?);
    }
    if hosts.is_empty() {
        hosts.push(("localhost".into(), default_port));
    }
    let mut segments: Vec<String> =
        path.split('/').filter(|s| !s.is_empty()).map(percent_decode).collect();
    let master = if sentinel {
        let named = fragment.or_else(|| param("master").or(param("service_name")).map(String::from));
        let m = match named {
            Some(m) => m,
            None if !segments.is_empty() && parse_db_index(&segments[0]).is_none() => segments.remove(0),
            None => {
                return Err(DbError::new(
                    "a Sentinel URL needs the master name — redis+sentinel://host:26379/mymaster",
                ));
            }
        };
        Some(m)
    } else {
        None
    };
    let db = match segments.first() {
        Some(p) => parse_db_index(p).ok_or_else(bad)?,
        None => param("db").map(|d| parse_db_index(d).ok_or_else(bad)).transpose()?.unwrap_or(0),
    };
    let insecure = ["insecure", "tls_insecure", "skip_verify"].iter().any(|k| truthy(k))
        || param("ssl_cert_reqs")
            .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "none" | "cert_none"));
    Ok(Target {
        hosts,
        user: Some(user).filter(|u| !u.is_empty()),
        password,
        db,
        tls: Tls {
            enabled: tls_scheme || truthy("tls") || truthy("ssl"),
            insecure,
            ca_file: param("ca_file").or(param("ssl_ca_certs")).map(String::from),
        },
        sentinel: master.map(|master| Sentinel {
            master,
            user: param("sentinel_user").or(param("sentineluser")).map(String::from).filter(|u| !u.is_empty()),
            password: param("sentinel_password")
                .or(param("sentinelpassword"))
                .map(String::from)
                .filter(|p| !p.is_empty()),
        }),
    })
}

pub fn from_connection(conn: &DbConnection) -> Result<Target, DbError> {
    if let Some(url) = conn.url.as_deref().filter(|u| !u.trim().is_empty()) {
        return parse_url(url);
    }
    let db = match conn.database.trim() {
        "" => 0,
        d => parse_db_index(d)
            .ok_or_else(|| DbError::new(format!("Redis database must be a number, not {d:?}")))?,
    };
    Ok(Target {
        hosts: vec![(
            if conn.host.is_empty() { "localhost".into() } else { conn.host.clone() },
            if conn.port == 0 { DEFAULT_PORT } else { conn.port },
        )],
        user: Some(conn.user.clone()).filter(|u| !u.is_empty()),
        password: conn.password.clone(),
        db,
        tls: Tls::default(),
        sentinel: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_urls_parse() {
        let t = parse_url("rediss://default:p%40ss@cache.example.com:6380/2?insecure=true").unwrap();
        assert_eq!(t.hosts, [("cache.example.com".to_string(), 6380)]);
        assert_eq!(t.db, 2);
        assert_eq!((t.user.as_deref(), t.password.as_str()), (Some("default"), "p@ss"));
        assert!(t.tls.enabled && t.tls.insecure && t.sentinel.is_none());
        let t = parse_url("redis://:secret@localhost").unwrap();
        assert_eq!((t.user, t.password.as_str(), t.hosts[0].1, t.db), (None, "secret", 6379, 0));
        let t = parse_url("valkey://[::1]:7000?db=5&ssl_cert_reqs=none&tls=true").unwrap();
        assert_eq!((t.hosts[0].0.as_str(), t.hosts[0].1, t.db), ("[::1]", 7000, 5));
        assert!(t.tls.enabled && t.tls.insecure);
        assert!(parse_url("http://localhost").is_err());
        assert!(parse_url("redis://localhost/abc").is_err());
    }

    #[test]
    fn cluster_seed_lists_parse() {
        let t = parse_url("redis://a:7000,b,c:7002").unwrap();
        let hosts: Vec<_> = t.hosts.iter().map(|(h, p)| format!("{h}:{p}")).collect();
        assert_eq!(hosts, ["a:7000", "b:6379", "c:7002"]);
    }

    #[test]
    fn sentinel_urls_parse() {
        let t = parse_url("redis+sentinel://:pw@s1,s2:26380/mymaster/3?sentinel_password=sp").unwrap();
        assert_eq!(t.hosts, [("s1".to_string(), 26379), ("s2".to_string(), 26380)]);
        let s = t.sentinel.unwrap();
        assert_eq!((s.master.as_str(), s.password.as_deref(), t.db), ("mymaster", Some("sp"), 3));
        assert_eq!(t.password, "pw");
        // Lettuce: the path is the database, the fragment the master.
        let t = parse_url("redis-sentinel://h:26379/2#cache").unwrap();
        assert_eq!((t.sentinel.unwrap().master.as_str(), t.db), ("cache", 2));
        let t = parse_url("rediss+sentinel://h?service_name=svc").unwrap();
        assert!(t.tls.enabled);
        assert_eq!(t.sentinel.unwrap().master, "svc");
        assert!(parse_url("redis+sentinel://h:26379").is_err());
    }
}
