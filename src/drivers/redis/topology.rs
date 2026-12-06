//! Which server answers a command: one node (a standalone server or the
//! master a Sentinel names) or a Redis Cluster's masters by hash slot.
//!
//! Each [`Node`] keeps its own small connection pool. A cluster's slot map
//! comes from `CLUSTER SLOTS` on the first reachable seed; replicas are
//! not used (reads go to masters, like a client without `READONLY`).
//! Redirect replies (`MOVED` / `ASK`) are parsed here and followed by the
//! session (`mod.rs`), which also drops the layout after a `MOVED` or a
//! lost connection so the next call rediscovers it — that is how both a
//! resharded cluster and a Sentinel failover are picked up.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::{Mutex, MutexGuard};

use crate::core::error::DbError;

use super::resp::{Conn, Reply, cmd};
use super::target::{Sentinel, Target};

/// Connections per node: the tree's sampling and the grid's pages run
/// side by side instead of queueing.
const POOL: usize = 3;
pub const SLOTS: u16 = 16384;

pub struct Live {
    pub conn: Conn,
    /// The connection's `SELECT`ed database.
    pub db: u32,
}

pub struct Node {
    pub host: String,
    pub port: u16,
    conns: Vec<Mutex<Option<Live>>>,
    next: AtomicUsize,
}

impl Node {
    pub fn new(host: String, port: u16) -> Self {
        Self {
            host,
            port,
            conns: (0..POOL).map(|_| Mutex::new(None)).collect(),
            next: AtomicUsize::new(0),
        }
    }

    /// A pool slot: an idle open connection if there is one, else an idle
    /// empty slot (opened by the caller), else wait for a busy one.
    pub async fn slot(&self) -> MutexGuard<'_, Option<Live>> {
        let mut empty = None;
        for s in &self.conns {
            if let Ok(g) = s.try_lock() {
                if g.is_some() {
                    return g;
                }
                if empty.is_none() {
                    empty = Some(g);
                }
            }
        }
        if let Some(g) = empty {
            return g;
        }
        let i = self.next.fetch_add(1, Ordering::Relaxed) % self.conns.len();
        self.conns[i].lock().await
    }

    /// Hand an already open connection to the pool (the discovery one).
    pub fn adopt(&self, live: Live) {
        for s in &self.conns {
            if let Ok(mut g) = s.try_lock()
                && g.is_none()
            {
                *g = Some(live);
                return;
            }
        }
    }
}

pub enum Layout {
    Single(Arc<Node>),
    Cluster {
        /// `(first, last, master)`, sorted by `first`.
        slots: Vec<(u16, u16, Arc<Node>)>,
        masters: Vec<Arc<Node>>,
    },
}

impl Layout {
    pub fn masters(&self) -> Vec<Arc<Node>> {
        match self {
            Layout::Single(n) => vec![n.clone()],
            Layout::Cluster { masters, .. } => masters.clone(),
        }
    }

    pub fn is_cluster(&self) -> bool {
        matches!(self, Layout::Cluster { .. })
    }

    /// The node serving `key` (any node for keys of an uncovered slot).
    pub fn node_for(&self, key: &[u8]) -> Arc<Node> {
        match self {
            Layout::Single(n) => n.clone(),
            Layout::Cluster { slots, masters } => {
                let s = key_slot(key);
                slots
                    .iter()
                    .find(|(a, b, _)| (*a..=*b).contains(&s))
                    .map(|(_, _, n)| n.clone())
                    .unwrap_or_else(|| masters[0].clone())
            }
        }
    }
}

/// CRC16-CCITT (XMODEM), the cluster's key hash.
fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

/// The hash slot of a key: only a non-empty `{tag}` is hashed when present.
pub fn key_slot(key: &[u8]) -> u16 {
    let hashed = key
        .iter()
        .position(|&c| c == b'{')
        .and_then(|open| {
            let close = key[open + 1..].iter().position(|&c| c == b'}')?;
            (close > 0).then(|| &key[open + 1..open + 1 + close])
        })
        .unwrap_or(key);
    crc16(hashed) % SLOTS
}

/// A redirect reply: `MOVED 3999 10.0.0.2:6381` / `ASK 3999 10.0.0.2:6381`.
#[derive(Debug, PartialEq)]
pub enum Redirect {
    Moved(String, u16),
    Ask(String, u16),
}

pub fn redirect(r: &Reply) -> Option<Redirect> {
    let Reply::Error(e) = r else { return None };
    let mut it = e.split_whitespace();
    let kind = it.next()?;
    let _slot = it.next()?;
    let (host, port) = it.next()?.rsplit_once(':')?;
    let port = port.parse().ok()?;
    // An empty host means the node we asked (Redis 7 `cluster-preferred-endpoint-type`).
    let host = host.to_string();
    match kind {
        "MOVED" => Some(Redirect::Moved(host, port)),
        "ASK" => Some(Redirect::Ask(host, port)),
        _ => None,
    }
}

/// Connect to one server and authenticate as the target's user.
pub async fn connect(t: &Target, host: &str, port: u16) -> Result<Live, DbError> {
    let mut conn = Conn::connect(host, port, &t.tls).await?;
    auth(&mut conn, t.user.as_deref(), &t.password).await?;
    // Shows up in CLIENT LIST; servers that refuse it are fine too.
    let _ = conn.call(cmd(["CLIENT", "SETNAME", "databridge"])).await?;
    Ok(Live { conn, db: 0 })
}

async fn auth(conn: &mut Conn, user: Option<&str>, password: &str) -> Result<(), DbError> {
    if password.is_empty() {
        return Ok(());
    }
    let reply = match user {
        Some(u) => {
            let r = conn.call(cmd(["AUTH", u, password])).await?;
            // Redis < 6 has no ACL users: the default user's AUTH takes
            // the password alone.
            match &r {
                Reply::Error(e) if u == "default" && e.contains("wrong number of arguments") => {
                    conn.call(cmd(["AUTH", password])).await?
                }
                _ => r,
            }
        }
        None => conn.call(cmd(["AUTH", password])).await?,
    };
    reply.ok().map(|_| ())
}

/// The master's address as the sentinels report it (first one that knows).
pub async fn sentinel_master(t: &Target, s: &Sentinel) -> Result<(String, u16), DbError> {
    let mut last = None;
    for (host, port) in &t.hosts {
        let attempt = async {
            let mut conn = Conn::connect(host, *port, &t.tls).await?;
            if let Some(p) = &s.password {
                auth(&mut conn, s.user.as_deref(), p).await?;
            }
            let r = conn
                .call(cmd(["SENTINEL", "GET-MASTER-ADDR-BY-NAME", s.master.as_str()]))
                .await?
                .ok()?;
            match r.items() {
                [h, p] => Ok((h.text().unwrap_or_default(), p.int().unwrap_or(0) as u16)),
                _ => Err(DbError::new(format!(
                    "sentinel {host}:{port} does not know a master named {:?}",
                    s.master
                ))),
            }
        };
        match attempt.await {
            Ok(addr) => return Ok(addr),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| DbError::new("no sentinel to ask")))
}

/// Find the layout from the target: a Sentinel's master, else the first
/// reachable seed — a cluster when it answers `CLUSTER SLOTS`. `nodes`
/// keeps pools across rediscoveries (keyed by `host:port`).
pub async fn discover(t: &Target, nodes: &std::sync::Mutex<HashMap<String, Arc<Node>>>) -> Result<Layout, DbError> {
    let node = |host: &str, port: u16| -> Arc<Node> {
        nodes
            .lock()
            .unwrap()
            .entry(format!("{host}:{port}"))
            .or_insert_with(|| Arc::new(Node::new(host.to_string(), port)))
            .clone()
    };
    if let Some(s) = &t.sentinel {
        let (host, port) = sentinel_master(t, s).await?;
        let mut live = connect(t, &host, port).await?;
        // A sentinel may still name the old master right after a failover.
        let role = live.conn.call(cmd(["ROLE"])).await?;
        if role.items().first().and_then(Reply::text).is_some_and(|r| r != "master") {
            return Err(DbError::new(format!(
                "sentinel named {host}:{port} as master {:?}, but it is a replica (failover in progress?)",
                s.master
            )));
        }
        let n = node(&host, port);
        n.adopt(live);
        return Ok(Layout::Single(n));
    }
    let mut last = None;
    for (host, port) in &t.hosts {
        let mut live = match connect(t, host, *port).await {
            Ok(l) => l,
            Err(e) => {
                last = Some(e);
                continue;
            }
        };
        let slots = live.conn.call(cmd(["CLUSTER", "SLOTS"])).await?;
        // Not a cluster (or no permission to ask): the seed is the server.
        let Reply::Array(Some(ranges)) = slots else {
            let n = node(host, *port);
            n.adopt(live);
            return Ok(Layout::Single(n));
        };
        let mut map = Vec::new();
        for r in &ranges {
            let [a, b, master, ..] = r.items() else { continue };
            let (Some(a), Some(b)) = (a.int(), b.int()) else { continue };
            let (h, p) = match master.items() {
                [h, p, ..] => (h.text().unwrap_or_default(), p.int().unwrap_or(0) as u16),
                _ => continue,
            };
            // An empty / unknown endpoint is the node we asked.
            let h = if h.is_empty() || h == "?" { host.clone() } else { h };
            map.push((a as u16, b as u16, node(&h, p)));
        }
        if map.is_empty() {
            let n = node(host, *port);
            n.adopt(live);
            return Ok(Layout::Single(n));
        }
        map.sort_by_key(|(a, _, _)| *a);
        let mut masters: Vec<Arc<Node>> = Vec::new();
        for (_, _, n) in &map {
            if !masters.iter().any(|m| Arc::ptr_eq(m, n)) {
                masters.push(n.clone());
            }
        }
        if let Some(seed) = masters.iter().find(|m| m.host == *host && m.port == *port) {
            seed.adopt(live);
        }
        return Ok(Layout::Cluster { slots: map, masters });
    }
    Err(last.unwrap_or_else(|| DbError::new("no Redis host to connect to")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_follow_the_cluster_spec() {
        // Reference values from the Redis Cluster specification / redis-cli.
        assert_eq!(crc16(b"123456789"), 0x31C3);
        assert_eq!(key_slot(b"foo"), 12182);
        assert_eq!(key_slot(b"{user1000}.following"), key_slot(b"user1000"));
        assert_eq!(key_slot(b"foo{}{bar}"), crc16(b"foo{}{bar}") % SLOTS);
        assert_ne!(key_slot(b"foo{}{bar}"), key_slot(b"bar"));
        assert_eq!(key_slot(b"foo{{bar}}zap"), key_slot(b"{bar"));
    }

    #[test]
    fn redirects_parse() {
        assert_eq!(
            redirect(&Reply::Error("MOVED 3999 127.0.0.1:6381".into())),
            Some(Redirect::Moved("127.0.0.1".into(), 6381))
        );
        assert_eq!(
            redirect(&Reply::Error("ASK 3999 10.0.0.2:7000".into())),
            Some(Redirect::Ask("10.0.0.2".into(), 7000))
        );
        assert_eq!(redirect(&Reply::Error("ERR wrong".into())), None);
    }

    #[test]
    fn layout_routes_by_slot() {
        let a = Arc::new(Node::new("a".into(), 1));
        let b = Arc::new(Node::new("b".into(), 2));
        let l = Layout::Cluster {
            slots: vec![(0, 8191, a.clone()), (8192, 16383, b.clone())],
            masters: vec![a, b],
        };
        assert_eq!(l.node_for(b"foo").host, "b"); // slot 12182
        assert_eq!(l.node_for(b"{user1000}x").host, if key_slot(b"user1000") < 8192 { "a" } else { "b" });
    }
}
