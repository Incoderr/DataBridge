//! Redis driver: `DbSession` over our own small RESP client (`resp.rs`)
//! on tokio TCP (+ rustls via `drivers::net`). No `redis` crate: an
//! explorer needs a few dozen commands, not a full client stack.
//! Also serves Valkey, KeyDB and Dragonfly (`Engine::Redis`); none of them
//! needs a product quirk yet, so the driver keeps no `flavor`.
//!
//! Deployments (`topology.rs`): a standalone server; Redis Cluster
//! (detected by `CLUSTER SLOTS` on the first reachable seed — commands go
//! to the master of their key's hash slot, `MOVED` / `ASK` are followed,
//! listings scan every master); Sentinel (`redis+sentinel://`, the master
//! is asked of the sentinels and asked again after a failover). Connection
//! URLs: `target.rs`. A lost connection, a `MOVED` or a `READONLY` reply
//! drops the layout; the next call rediscovers it. Cluster or Sentinel
//! through an SSH tunnel does not work: the nodes announce addresses the
//! tunnel does not forward.
//!
//! Model mapping: numbered databases → schemas (`db0`, `db1`, …: the ones
//! `INFO keyspace` reports on any master, plus the URL's and the
//! editor's; a cluster has only `db0`), and SCAN patterns → tables. Every
//! database has `*` (all keys) and one `prefix:*` table per key prefix
//! found in a sample of its keys ([`SAMPLE_KEYS`]). Every table has the
//! same columns: `key` (primary key), `type`, `ttl` (seconds, NULL =
//! persistent), `size` (length / cardinality) and `value`: strings as text
//! (first [`PREVIEW_BYTES`]), collections as one-line JSON of their first
//! [`PREVIEW_ITEMS`] items (hash → object, list / set → array, zset →
//! `{member: score}`, stream → array of entries), RedisJSON documents as
//! stored.
//!
//! Paging: SCAN has no offset, so a table's key list (up to [`MAX_KEYS`],
//! sorted) is scanned once and cached briefly; the first page rescans.
//! Filters and sorting on `key` work on that list; on other columns they
//! load the rows of every key (at most [`FULL_SCAN_ROWS`]).
//!
//! Editing: `value` rewrites the key in one `MULTI` (TTL kept), refused
//! for values shown truncated and for streams; `ttl` is `EXPIRE` /
//! `PERSIST`; `key` is `RENAMENX` (same hash slot on a cluster). Insert
//! takes `type` + JSON `value`.
//!
//! The query editor speaks redis-cli lines (`cli.rs`). On one node the
//! script runs on one connection (`MULTI` works) and `SELECT n` switches
//! the editor's database. On a cluster each command goes to the master of
//! its keys (`COMMAND GETKEYS`), keyless ones to the first master, and
//! transactions are refused. Commands that would leave the connection in
//! a push / no-reply mode are refused: Pub/Sub has its own tab
//! ([`DbSession::subscribe`], a dedicated connection per subscription).
//! Not supported: replicas for reads, sharded Pub/Sub, RESP3.

mod cli;
mod resp;
mod target;
mod topology;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;

use crate::core::error::DbError;
use crate::core::model::{
    CellChange, ColumnKind, ColumnMeta, ConnectionStatus, DbConnection, NodeKind, Page, Ping,
    QueryPage, Relation, Row, RowQuery, SchemaMeta, TableMeta, TableRef, Value, cmp_values,
};
use crate::core::session::{CancelToken, DbSession, PubSubMessage, PubSubStream, cancellable};

use resp::{Cmd, Reply, cmd};
use target::Target;
use topology::{Layout, Node, Redirect};

/// Keys one table lists at most (SCAN stops there; the total turns `~`).
const MAX_KEYS: usize = 200_000;
/// SCAN calls per listing at most: a sparse pattern over a huge keyspace.
const MAX_SCAN_CALLS: usize = 2_000;
/// Keys sampled per database to find the `prefix:*` tables.
const SAMPLE_KEYS: usize = 5_000;
const MAX_GROUPS: usize = 200;
/// Filtering / sorting on a column other than `key` loads every row.
const FULL_SCAN_ROWS: usize = 10_000;
const PREVIEW_ITEMS: i64 = 100;
const PREVIEW_BYTES: i64 = 64 * 1024;
const KEY_CACHE_TTL: Duration = Duration::from_secs(60);
const ALL_KEYS: &str = "*";
const EDITABLE_TYPES: [&str; 5] = ["string", "hash", "list", "set", "zset"];
/// Redirects followed per command before giving up.
const MAX_REDIRECTS: usize = 5;
/// Pub/Sub messages buffered for a slow UI.
const PUBSUB_BUFFER: usize = 1024;

fn schema_name(db: u32) -> String {
    format!("db{db}")
}

fn schema_db(schema: &str) -> Result<u32, DbError> {
    schema
        .strip_prefix("db")
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| DbError::new(format!("{schema:?} is not a Redis database")))
}

/// A glob pattern matching `prefix` literally, then anything.
fn prefix_pattern(prefix: &str) -> String {
    let mut s = String::with_capacity(prefix.len() + 1);
    for c in prefix.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '\\') {
            s.push('\\');
        }
        s.push(c);
    }
    s.push('*');
    s
}

fn nil() -> Reply {
    Reply::Bulk(None)
}

// ---------------- session ----------------

#[derive(Clone)]
struct KeyList {
    at: Instant,
    keys: Arc<Vec<Vec<u8>>>,
    /// The scan finished (else it stopped at [`MAX_KEYS`]).
    complete: bool,
}

pub struct RedisSession {
    target: Result<Target, DbError>,
    /// Discovered on first use; `None` again after a failure that may
    /// mean the deployment changed (failover, resharding).
    layout: tokio::sync::Mutex<Option<Arc<Layout>>>,
    /// Nodes by `host:port`: their pools outlive rediscoveries.
    nodes: std::sync::Mutex<HashMap<String, Arc<Node>>>,
    /// The query editor's database (`SELECT n`).
    editor_db: std::sync::Mutex<u32>,
    /// Sorted key lists per (database, pattern) for paging.
    keys: std::sync::Mutex<HashMap<(u32, String), KeyList>>,
}

impl RedisSession {
    pub fn new(conn: &DbConnection) -> Self {
        let target = target::from_connection(conn);
        let db = target.as_ref().map(|t| t.db).unwrap_or(0);
        Self {
            target,
            layout: tokio::sync::Mutex::new(None),
            nodes: std::sync::Mutex::new(HashMap::new()),
            editor_db: std::sync::Mutex::new(db),
            keys: std::sync::Mutex::new(HashMap::new()),
        }
    }

    fn target(&self) -> Result<&Target, DbError> {
        self.target.as_ref().map_err(Clone::clone)
    }

    async fn layout(&self) -> Result<Arc<Layout>, DbError> {
        let mut slot = self.layout.lock().await;
        if let Some(l) = slot.as_ref() {
            return Ok(l.clone());
        }
        let l = Arc::new(topology::discover(self.target()?, &self.nodes).await?);
        *slot = Some(l.clone());
        Ok(l)
    }

    async fn forget_layout(&self) {
        *self.layout.lock().await = None;
    }

    fn node_at(&self, host: &str, port: u16) -> Arc<Node> {
        self.nodes
            .lock()
            .unwrap()
            .entry(format!("{host}:{port}"))
            .or_insert_with(|| Arc::new(Node::new(host.to_string(), port)))
            .clone()
    }

    /// `SELECT db` on `live` unless it is there already; `Some` = refused.
    async fn select(live: &mut topology::Live, db: u32) -> Result<Option<String>, DbError> {
        if live.db == db {
            return Ok(None);
        }
        match live.conn.call(cmd(["SELECT".to_string(), db.to_string()])).await? {
            Reply::Error(e) => Ok(Some(e)),
            _ => {
                live.db = db;
                Ok(None)
            }
        }
    }

    /// Pipeline `cmds` on one node in database `db`; replies come back in
    /// order (error replies included). A transport failure drops the
    /// connection and the layout; `retry` (read-only work) tries once
    /// more on a fresh connection.
    async fn node_pipe(&self, node: &Node, db: u32, cmds: &[Cmd], retry: bool) -> Result<Vec<Reply>, DbError> {
        if cmds.is_empty() {
            return Ok(Vec::new());
        }
        let t = self.target()?;
        let mut guard = node.slot().await;
        for attempt in 0..2 {
            // Out of the slot for the round trip: a dropped call (cancelled
            // load) drops the half-read connection with it.
            let opened = match guard.take() {
                Some(live) => Ok(live),
                None => topology::connect(t, &node.host, node.port).await,
            };
            let mut live = match opened {
                Ok(l) => l,
                Err(e) => {
                    drop(guard);
                    self.forget_layout().await;
                    return Err(e);
                }
            };
            let out = match Self::select(&mut live, db).await {
                Ok(Some(refused)) => {
                    *guard = Some(live);
                    return Err(DbError::new(refused));
                }
                Ok(None) => live.conn.pipeline(cmds).await,
                Err(e) => Err(e),
            };
            match out {
                Ok(r) => {
                    *guard = Some(live);
                    // A replica now (Sentinel failover): find the new master.
                    if r.iter().any(|r| matches!(r, Reply::Error(e) if e.starts_with("READONLY"))) {
                        drop(guard);
                        self.forget_layout().await;
                    }
                    return Ok(r);
                }
                Err(e) if attempt == 1 || !retry => {
                    drop(guard);
                    self.forget_layout().await;
                    return Err(e);
                }
                Err(_) => {}
            }
        }
        unreachable!()
    }

    /// Pipeline commands routed by their key (`route[i]`; `None` = any
    /// node): one round trip per node, then redirects are followed one by
    /// one. Replies come back in `cmds` order.
    async fn routed(
        &self,
        db: u32,
        cmds: &[Cmd],
        route: &[Option<Vec<u8>>],
        retry: bool,
    ) -> Result<Vec<Reply>, DbError> {
        let layout = self.layout().await?;
        let nodes: Vec<Arc<Node>> = route
            .iter()
            .map(|k| match k {
                Some(k) => layout.node_for(k),
                None => layout.masters()[0].clone(),
            })
            .collect();
        let mut groups: Vec<(Arc<Node>, Vec<usize>)> = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            match groups.iter_mut().find(|(g, _)| Arc::ptr_eq(g, n)) {
                Some((_, ix)) => ix.push(i),
                None => groups.push((n.clone(), vec![i])),
            }
        }
        let mut replies = vec![nil(); cmds.len()];
        for (node, ix) in &groups {
            let sub: Vec<Cmd> = ix.iter().map(|&i| cmds[i].clone()).collect();
            for (&i, r) in ix.iter().zip(self.node_pipe(node, db, &sub, retry).await?) {
                replies[i] = r;
            }
        }
        if !layout.is_cluster() {
            return Ok(replies);
        }
        let mut moved = false;
        for (i, c) in cmds.iter().enumerate() {
            let mut asked = nodes[i].clone();
            for _ in 0..MAX_REDIRECTS {
                let Some(redirect) = topology::redirect(&replies[i]) else { break };
                let (ask, host, port) = match redirect {
                    Redirect::Moved(h, p) => (false, h, p),
                    Redirect::Ask(h, p) => (true, h, p),
                };
                moved |= !ask;
                let host = if host.is_empty() { asked.host.clone() } else { host };
                asked = self.node_at(&host, port);
                let mut send = Vec::with_capacity(2);
                if ask {
                    send.push(cmd(["ASKING"]));
                }
                send.push(c.clone());
                replies[i] = self.node_pipe(&asked, db, &send, retry).await?.pop().unwrap_or_else(nil);
            }
        }
        if moved {
            self.forget_layout().await;
        }
        Ok(replies)
    }

    /// Pipeline commands whose key is their first argument.
    async fn pipe(&self, db: u32, cmds: &[Cmd], retry: bool) -> Result<Vec<Reply>, DbError> {
        let route: Vec<Option<Vec<u8>>> = cmds.iter().map(|c| c.get(1).cloned()).collect();
        self.routed(db, cmds, &route, retry).await
    }

    /// One keyed read; an error reply becomes `Err`.
    async fn call(&self, db: u32, c: Cmd) -> Result<Reply, DbError> {
        let mut r = self.pipe(db, std::slice::from_ref(&c), true).await?;
        r.pop().unwrap_or_else(nil).ok()
    }

    /// One keyless command on one node; an error reply becomes `Err`.
    async fn call_on(&self, node: &Node, db: u32, c: Cmd) -> Result<Reply, DbError> {
        let mut r = self.node_pipe(node, db, std::slice::from_ref(&c), true).await?;
        r.pop().unwrap_or_else(nil).ok()
    }

    /// Optional commands: `None` slots stay `None` in the result.
    async fn pipe_some(&self, db: u32, cmds: Vec<Option<Cmd>>) -> Result<Vec<Option<Reply>>, DbError> {
        let sent: Vec<Cmd> = cmds.iter().flatten().cloned().collect();
        let mut replies = self.pipe(db, &sent, true).await?.into_iter();
        Ok(cmds.iter().map(|c| c.as_ref().and_then(|_| replies.next())).collect())
    }

    /// Keys matching `pattern` on every master, sorted, up to `cap`
    /// (`true` = all of them).
    async fn scan(&self, db: u32, pattern: &str, cap: usize) -> Result<(Vec<Vec<u8>>, bool), DbError> {
        let mut keys = Vec::new();
        let mut calls = 0;
        let mut complete = true;
        'nodes: for node in self.layout().await?.masters() {
            let mut cursor = b"0".to_vec();
            loop {
                if calls >= MAX_SCAN_CALLS || keys.len() >= cap {
                    complete = false;
                    break 'nodes;
                }
                calls += 1;
                let mut c = vec![b"SCAN".to_vec(), cursor.clone()];
                if pattern != ALL_KEYS {
                    c.push(b"MATCH".to_vec());
                    c.push(pattern.as_bytes().to_vec());
                }
                c.push(b"COUNT".to_vec());
                c.push(b"1000".to_vec());
                let r = self.call_on(&node, db, c).await?;
                let [next, batch] = r.items() else {
                    return Err(DbError::new("unexpected SCAN reply"));
                };
                cursor = reply_bytes(next);
                keys.extend(batch.items().iter().filter_map(|k| match k {
                    Reply::Bulk(Some(b)) => Some(b.clone()),
                    _ => None,
                }));
                if cursor == b"0" {
                    break;
                }
            }
        }
        // SCAN may return a key twice (rehashing).
        keys.sort();
        keys.dedup();
        Ok((keys, complete))
    }

    async fn key_list(&self, db: u32, pattern: &str, fresh: bool) -> Result<KeyList, DbError> {
        let id = (db, pattern.to_string());
        if !fresh
            && let Some(hit) = self.keys.lock().unwrap().get(&id)
            && hit.at.elapsed() < KEY_CACHE_TTL
        {
            return Ok(hit.clone());
        }
        let (keys, complete) = self.scan(db, pattern, MAX_KEYS).await?;
        let list = KeyList { at: Instant::now(), keys: Arc::new(keys), complete };
        self.keys.lock().unwrap().insert(id, list.clone());
        Ok(list)
    }

    fn forget_keys(&self, db: u32) {
        self.keys.lock().unwrap().retain(|(d, _), _| *d != db);
    }

    /// Up to [`MAX_GROUPS`] `prefix:*` patterns with their sampled counts.
    async fn prefix_groups(&self, db: u32) -> Result<Vec<(String, u64)>, DbError> {
        let (keys, _) = self.scan(db, ALL_KEYS, SAMPLE_KEYS).await?;
        let mut counts: HashMap<String, u64> = HashMap::new();
        for k in &keys {
            if let Some(ix) = k.iter().position(|&c| c == b':') {
                *counts.entry(String::from_utf8_lossy(&k[..=ix]).into_owned()).or_default() += 1;
            }
        }
        let mut groups: Vec<(String, u64)> = counts.into_iter().collect();
        groups.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        groups.truncate(MAX_GROUPS);
        groups.sort();
        Ok(groups.into_iter().map(|(p, n)| (prefix_pattern(&p), n)).collect())
    }

    /// The grid rows of `keys`: three pipelined round trips (type + TTL,
    /// size, value preview).
    async fn load_rows(&self, db: u32, keys: &[Vec<u8>]) -> Result<Vec<Row>, DbError> {
        let mut first = Vec::with_capacity(keys.len() * 2);
        for k in keys {
            first.push(vec![b"TYPE".to_vec(), k.clone()]);
            first.push(vec![b"TTL".to_vec(), k.clone()]);
        }
        let first = self.pipe(db, &first, true).await?;
        let types: Vec<String> = first.iter().step_by(2).map(|r| r.text().unwrap_or_default()).collect();
        let ttls: Vec<Option<i64>> =
            first.iter().skip(1).step_by(2).map(|r| r.int().filter(|t| *t >= 0)).collect();
        let sizes = self
            .pipe_some(db, keys.iter().zip(&types).map(|(k, t)| size_cmd(t, k)).collect())
            .await?;
        let sizes: Vec<Option<i64>> = sizes.iter().map(|r| r.as_ref().and_then(Reply::int)).collect();
        let values = self
            .pipe_some(
                db,
                keys.iter()
                    .zip(&types)
                    .zip(&sizes)
                    .map(|((k, t), s)| value_cmd(t, k, s.unwrap_or(0)))
                    .collect(),
            )
            .await?;
        Ok(keys
            .iter()
            .enumerate()
            .map(|(i, k)| {
                vec![
                    bytes_value(k),
                    Value::Str(types[i].clone()),
                    ttls[i].map_or(Value::Null, Value::Int),
                    sizes[i].map_or(Value::Null, Value::Int),
                    values[i]
                        .as_ref()
                        .map_or(Value::Null, |r| render_value(&types[i], r, sizes[i].unwrap_or(0))),
                ]
            })
            .collect())
    }

    /// Run `cmds` (all on `key`) as one `MULTI … EXEC` on the key's node;
    /// any queued failure is reported. A cluster redirect (the slot just
    /// moved) retries once on the fresh layout.
    async fn transaction(&self, db: u32, key: &[u8], cmds: Vec<Cmd>) -> Result<(), DbError> {
        let mut all = Vec::with_capacity(cmds.len() + 2);
        all.push(cmd(["MULTI"]));
        all.extend(cmds);
        all.push(cmd(["EXEC"]));
        for attempt in 0..2 {
            let node = self.layout().await?.node_for(key);
            let replies = self.node_pipe(&node, db, &all, false).await?;
            if attempt == 0 && replies.iter().any(|r| topology::redirect(r).is_some()) {
                self.forget_layout().await;
                continue;
            }
            for r in &replies {
                if let Reply::Error(e) = r {
                    return Err(DbError::new(e.clone()));
                }
            }
            return match replies.last() {
                Some(Reply::Array(Some(results))) => {
                    for r in results {
                        if let Reply::Error(e) = r {
                            return Err(DbError::new(e.clone()));
                        }
                    }
                    Ok(())
                }
                _ => Err(DbError::new("Redis transaction was aborted")),
            };
        }
        unreachable!()
    }

    /// The editor's script on one node: one connection, so `MULTI` and
    /// `SELECT` work. The last reply is the result.
    async fn run_on_node(&self, node: &Node, script: Vec<(usize, Cmd)>) -> Result<(Cmd, Reply), DbError> {
        let many = script.len() > 1;
        let mut guard = node.slot().await;
        let mut live = match guard.take() {
            Some(live) => live,
            None => topology::connect(self.target()?, &node.host, node.port).await?,
        };
        let db = *self.editor_db.lock().unwrap();
        if let Some(refused) = Self::select(&mut live, db).await? {
            *guard = Some(live);
            return Err(DbError::new(refused));
        }
        let mut last = None;
        let mut in_multi = false;
        let mut reusable = true;
        for (line, args) in script {
            let name = upper(&args[0]);
            let reply = live.conn.call(args.clone()).await?;
            if let Reply::Error(e) = reply {
                if in_multi {
                    let _ = live.conn.call(cmd(["DISCARD"])).await;
                }
                if reusable {
                    *guard = Some(live);
                }
                return Err(DbError::new(if many { format!("line {line}: {e}") } else { e }));
            }
            match name.as_str() {
                "SELECT" => {
                    if let Some(n) = args.get(1).and_then(|a| std::str::from_utf8(a).ok()?.parse().ok()) {
                        live.db = n;
                        *self.editor_db.lock().unwrap() = n;
                    }
                }
                "MULTI" => in_multi = true,
                "EXEC" | "DISCARD" => in_multi = false,
                // The connection's identity or state changed: not for reuse.
                "AUTH" | "HELLO" | "RESET" | "QUIT" | "WATCH" | "READONLY" => reusable = false,
                _ => {}
            }
            last = Some((args, reply));
        }
        if in_multi {
            let _ = live.conn.call(cmd(["DISCARD"])).await;
        }
        if reusable {
            *guard = Some(live);
        }
        last.ok_or_else(|| DbError::new("nothing to run"))
    }

    /// The editor's script on a cluster: each command to the master of its
    /// keys (asked with `COMMAND GETKEYS`), keyless ones to the first.
    async fn run_on_cluster(&self, script: Vec<(usize, Cmd)>) -> Result<(Cmd, Reply), DbError> {
        let many = script.len() > 1;
        let first = self.layout().await?.masters()[0].clone();
        let mut last = None;
        for (line, args) in script {
            let name = upper(&args[0]);
            if matches!(name.as_str(), "MULTI" | "EXEC" | "DISCARD" | "WATCH" | "UNWATCH") {
                return Err(DbError::new(format!(
                    "{name} is not supported on a cluster in the query editor"
                )));
            }
            let mut getkeys = cmd(["COMMAND", "GETKEYS"]);
            getkeys.extend(args.iter().cloned());
            let key = match self.node_pipe(&first, 0, &[getkeys], true).await?.pop() {
                Some(Reply::Array(Some(keys))) => keys.first().map(reply_bytes),
                _ => None,
            };
            let reply = self
                .routed(0, std::slice::from_ref(&args), &[key], false)
                .await?
                .pop()
                .unwrap_or_else(nil);
            if let Reply::Error(e) = reply {
                return Err(DbError::new(if many { format!("line {line}: {e}") } else { e }));
            }
            last = Some((args, reply));
        }
        last.ok_or_else(|| DbError::new("nothing to run"))
    }

    async fn run_script(&self, script: Vec<(usize, Cmd)>, limit: u64) -> Result<QueryPage, DbError> {
        let t0 = Instant::now();
        let layout = self.layout().await?;
        let ran = match &*layout {
            Layout::Single(node) => self.run_on_node(node, script).await,
            Layout::Cluster { .. } => self.run_on_cluster(script).await,
        };
        // The script may have written anywhere: pages rescan.
        self.keys.lock().unwrap().clear();
        let (args, reply) = ran?;
        let (columns, mut rows) = render_reply(&args, reply);
        let truncated = rows.len() as u64 > limit;
        rows.truncate(limit as usize);
        Ok(QueryPage {
            columns,
            rows,
            rows_affected: 0,
            truncated,
            elapsed_ms: t0.elapsed().as_millis() as u32,
        })
    }
}

/// Commands the editor refuses: they turn the connection into a push
/// stream or silence its replies, which the request/reply client cannot
/// follow.
fn refused(args: &Cmd) -> Option<String> {
    let name = upper(&args[0]);
    let sub = args.get(1).map(|a| upper(a)).unwrap_or_default();
    if matches!(name.as_str(), "SUBSCRIBE" | "PSUBSCRIBE" | "SSUBSCRIBE") {
        return Some(format!("{name}: use the Pub/Sub tab to listen to channels"));
    }
    let blocked = matches!(name.as_str(), "MONITOR" | "SYNC" | "PSYNC" | "REPLCONF")
        || (name == "CLIENT" && sub == "REPLY");
    blocked.then(|| format!("{name} is not supported in the query editor — use redis-cli for it"))
}

/// A Pub/Sub push (`message` / `pmessage`) as a message; confirmations
/// and other replies give `None`.
fn pubsub_message(r: &Reply) -> Option<PubSubMessage> {
    let items = r.items();
    let kind = items.first()?.text()?;
    let (pattern, channel, payload) = match (kind.as_str(), items) {
        ("message", [_, ch, data]) => (None, ch, data),
        ("pmessage", [_, pat, ch, data]) => (pat.text(), ch, data),
        _ => return None,
    };
    Some(PubSubMessage {
        channel: channel.text()?,
        pattern,
        payload: bytes_value(&reply_bytes(payload)),
        received: chrono::Local::now(),
    })
}

fn is_pattern(channel: &str) -> bool {
    channel.contains(['*', '?', '['])
}

fn upper(a: &[u8]) -> String {
    String::from_utf8_lossy(a).to_ascii_uppercase()
}

// ---------------- grid rows ----------------

fn column(name: &str, type_: &str, kind: ColumnKind) -> ColumnMeta {
    ColumnMeta {
        name: name.into(),
        type_: type_.into(),
        nullable: false,
        primary_key: false,
        auto_increment: false,
        has_default: false,
        kind,
    }
}

fn columns() -> Vec<ColumnMeta> {
    vec![
        ColumnMeta { primary_key: true, ..column("key", "key", ColumnKind::Text) },
        ColumnMeta { has_default: true, ..column("type", "type", ColumnKind::Text) },
        ColumnMeta { nullable: true, has_default: true, ..column("ttl", "seconds", ColumnKind::Int) },
        ColumnMeta {
            nullable: true,
            has_default: true,
            auto_increment: true,
            ..column("size", "length", ColumnKind::Int)
        },
        column("value", "value", ColumnKind::Text),
    ]
}

fn column_index(name: &str) -> Option<usize> {
    ["key", "type", "ttl", "size", "value"].iter().position(|c| *c == name)
}

fn bytes_value(b: &[u8]) -> Value {
    match std::str::from_utf8(b) {
        Ok(s) => Value::Str(s.to_string()),
        Err(_) => Value::Bytes(b.to_vec()),
    }
}

fn value_bytes(v: &Value) -> Vec<u8> {
    match v {
        Value::Bytes(b) => b.clone(),
        Value::Null => Vec::new(),
        other => other.edit_string().into_bytes(),
    }
}

fn size_cmd(t: &str, key: &[u8]) -> Option<Cmd> {
    let name = match t {
        "string" => "STRLEN",
        "list" => "LLEN",
        "set" => "SCARD",
        "zset" => "ZCARD",
        "hash" => "HLEN",
        "stream" => "XLEN",
        _ => return None,
    };
    Some(vec![name.as_bytes().to_vec(), key.to_vec()])
}

fn value_cmd(t: &str, key: &[u8], size: i64) -> Option<Cmd> {
    let k = key.to_vec();
    let n = PREVIEW_ITEMS.to_string().into_bytes();
    let last = (PREVIEW_ITEMS - 1).to_string().into_bytes();
    let small = size <= PREVIEW_ITEMS;
    Some(match t {
        "string" => vec![b"GETRANGE".to_vec(), k, b"0".to_vec(), (PREVIEW_BYTES - 1).to_string().into_bytes()],
        "list" => vec![b"LRANGE".to_vec(), k, b"0".to_vec(), last],
        "set" if small => vec![b"SMEMBERS".to_vec(), k],
        "set" => vec![b"SSCAN".to_vec(), k, b"0".to_vec(), b"COUNT".to_vec(), n],
        "zset" => vec![b"ZRANGE".to_vec(), k, b"0".to_vec(), last, b"WITHSCORES".to_vec()],
        "hash" if small => vec![b"HGETALL".to_vec(), k],
        "hash" => vec![b"HSCAN".to_vec(), k, b"0".to_vec(), b"COUNT".to_vec(), n],
        "stream" => vec![b"XRANGE".to_vec(), k, b"-".to_vec(), b"+".to_vec(), b"COUNT".to_vec(), n],
        "ReJSON-RL" => vec![b"JSON.GET".to_vec(), k],
        _ => return None,
    })
}

fn json_str(b: &[u8]) -> String {
    serde_json::to_string(&String::from_utf8_lossy(b)).unwrap_or_default()
}

fn reply_bytes(r: &Reply) -> Vec<u8> {
    match r {
        Reply::Bulk(Some(b)) => b.clone(),
        other => other.text().unwrap_or_default().into_bytes(),
    }
}

/// A score as a JSON number (`inf` / `nan` stay strings).
fn json_score(r: &Reply) -> String {
    let s = r.text().unwrap_or_default();
    match s.parse::<f64>() {
        Ok(f) if f.is_finite() => s,
        _ => json_str(s.as_bytes()),
    }
}

/// `{k: v, …}` from flat `[k, v, k, v]` replies; `value` encodes the value.
fn json_pairs(items: &[Reply], value: fn(&Reply) -> String) -> String {
    let body: Vec<String> = items
        .chunks(2)
        .filter(|p| p.len() == 2)
        .map(|p| format!("{}:{}", json_str(&reply_bytes(&p[0])), value(&p[1])))
        .collect();
    format!("{{{}}}", body.join(","))
}

fn json_list(items: &[Reply]) -> String {
    let body: Vec<String> = items.iter().map(json_any).collect();
    format!("[{}]", body.join(","))
}

/// Any reply as JSON: arrays nest, nil is null, integers are numbers.
fn json_any(r: &Reply) -> String {
    match r {
        Reply::Int(i) => i.to_string(),
        Reply::Bulk(None) | Reply::Array(None) => "null".into(),
        Reply::Array(Some(items)) => json_list(items),
        other => json_str(&reply_bytes(other)),
    }
}

/// The grid's `value` cell of a key of type `t`.
fn render_value(t: &str, r: &Reply, size: i64) -> Value {
    if matches!(r, Reply::Error(_)) {
        return Value::Null;
    }
    // SSCAN / HSCAN reply `[cursor, items]`.
    let scanned = |r: &Reply| r.items().get(1).map(|i| i.items().to_vec()).unwrap_or_default();
    match t {
        "string" => {
            let b = reply_bytes(r);
            match String::from_utf8(b) {
                Ok(s) if size > s.len() as i64 => Value::Str(format!("{s}…")),
                Ok(s) => Value::Str(s),
                Err(e) => Value::Bytes(e.into_bytes()),
            }
        }
        "list" => Value::Str(json_list(r.items())),
        "set" => {
            let mut items = if size <= PREVIEW_ITEMS { r.items().to_vec() } else { scanned(r) };
            items.sort_by_key(reply_bytes);
            Value::Str(json_list(&items))
        }
        "zset" => Value::Str(json_pairs(r.items(), json_score)),
        "hash" if size <= PREVIEW_ITEMS => Value::Str(json_pairs(r.items(), |v| json_str(&reply_bytes(v)))),
        "hash" => Value::Str(json_pairs(&scanned(r), |v| json_str(&reply_bytes(v)))),
        "stream" => {
            let entries: Vec<String> = r
                .items()
                .iter()
                .map(|e| match e.items() {
                    [id, fields] => {
                        let f = json_pairs(fields.items(), |v| json_str(&reply_bytes(v)));
                        let rest = f.trim_start_matches('{');
                        let sep = if rest == "}" { "" } else { "," };
                        format!("{{\"id\":{}{sep}{rest}", json_str(&reply_bytes(id)))
                    }
                    _ => json_any(e),
                })
                .collect();
            Value::Str(format!("[{}]", entries.join(",")))
        }
        _ => bytes_value(&reply_bytes(r)),
    }
}

fn json_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The commands that store `value` (the grid's text) as a key of type `t`
/// (after a `DEL`, for collections).
fn write_cmds(key: &[u8], t: &str, value: &Value) -> Result<Vec<Cmd>, DbError> {
    let k = key.to_vec();
    if t == "string" {
        return Ok(vec![vec![b"SET".to_vec(), k, value_bytes(value)]]);
    }
    let text = value.edit_string();
    let bad = |what: &str| DbError::new(format!("value of a {t}: {what}"));
    let json: serde_json::Value = serde_json::from_str(if text.trim().is_empty() { "null" } else { &text })
        .map_err(|e| bad(&format!("invalid JSON ({e})")))?;
    let mut out = vec![vec![b"DEL".to_vec(), k.clone()]];
    let mut c = match t {
        "list" => vec![b"RPUSH".to_vec(), k],
        "set" => vec![b"SADD".to_vec(), k],
        "hash" => vec![b"HSET".to_vec(), k],
        _ => vec![b"ZADD".to_vec(), k],
    };
    match (t, &json) {
        ("list" | "set", serde_json::Value::Array(items)) => {
            c.extend(items.iter().map(|v| json_text(v).into_bytes()));
        }
        ("list" | "set", _) => return Err(bad("expected a JSON array")),
        ("hash", serde_json::Value::Object(map)) => {
            for (f, v) in map {
                c.push(f.clone().into_bytes());
                c.push(json_text(v).into_bytes());
            }
        }
        ("hash", _) => return Err(bad("expected a JSON object")),
        (_, serde_json::Value::Object(map)) => {
            for (m, s) in map {
                let score = match s {
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(s) if s.parse::<f64>().is_ok() => s.clone(),
                    _ => return Err(bad(&format!("score of {m:?} must be a number"))),
                };
                c.push(score.into_bytes());
                c.push(m.clone().into_bytes());
            }
        }
        _ => return Err(bad("expected a JSON object of member: score")),
    }
    if c.len() > 2 {
        out.push(c);
    }
    Ok(out)
}

fn pk_key(pk: &[CellChange]) -> Result<Vec<u8>, DbError> {
    pk.iter()
        .find(|c| c.column == "key")
        .map(|c| value_bytes(&c.value))
        .ok_or_else(|| DbError::new("the row has no key"))
}

// ---------------- editor results ----------------

fn result_column(name: &str, kind: ColumnKind) -> ColumnMeta {
    ColumnMeta { nullable: true, ..column(name, "", kind) }
}

fn cell(r: &Reply) -> Value {
    match r {
        Reply::Int(i) => Value::Int(*i),
        Reply::Bulk(None) | Reply::Array(None) => Value::Null,
        Reply::Bulk(Some(b)) => bytes_value(b),
        Reply::Array(Some(items)) => Value::Str(json_list(items)),
        other => Value::Str(other.text().unwrap_or_default()),
    }
}

fn pair_rows(items: &[Reply]) -> Vec<Row> {
    items.chunks(2).map(|p| p.iter().map(cell).collect()).collect()
}

/// Columns + rows of one editor reply, shaped by the command.
fn render_reply(args: &Cmd, reply: Reply) -> (Vec<ColumnMeta>, Vec<Row>) {
    use ColumnKind::{Int, Text};
    let name = upper(&args[0]);
    let sub = args.get(1).map(|a| upper(a)).unwrap_or_default();
    let has = |w: &[u8]| args.iter().skip(1).any(|a| a.eq_ignore_ascii_case(w));
    match &reply {
        Reply::Array(Some(items)) => {
            if matches!(name.as_str(), "SCAN" | "SSCAN" | "HSCAN" | "ZSCAN")
                && let [cursor, batch] = items.as_slice()
            {
                let cursor = cursor.text().unwrap_or_default();
                let label = |c: &str| {
                    if cursor == "0" { c.to_string() } else { format!("{c} (next cursor {cursor})") }
                };
                return match name.as_str() {
                    "HSCAN" if !has(b"NOVALUES") => (
                        vec![result_column(&label("field"), Text), result_column("value", Text)],
                        pair_rows(batch.items()),
                    ),
                    "ZSCAN" => (
                        vec![result_column(&label("member"), Text), result_column("score", Text)],
                        pair_rows(batch.items()),
                    ),
                    _ => (
                        vec![result_column(&label(if name == "SCAN" { "key" } else { "member" }), Text)],
                        batch.items().iter().map(|r| vec![cell(r)]).collect(),
                    ),
                };
            }
            if name == "HGETALL" || (name == "CONFIG" && sub == "GET") {
                let field = if name == "HGETALL" { "field" } else { "parameter" };
                return (
                    vec![result_column(field, Text), result_column("value", Text)],
                    pair_rows(items),
                );
            }
            if name.starts_with('Z') && has(b"WITHSCORES") && items.iter().all(|i| !matches!(i, Reply::Array(_))) {
                return (
                    vec![result_column("member", Text), result_column("score", Text)],
                    pair_rows(items),
                );
            }
            if matches!(name.as_str(), "XRANGE" | "XREVRANGE") {
                let rows = items
                    .iter()
                    .map(|e| match e.items() {
                        [id, fields] => vec![
                            cell(id),
                            Value::Str(json_pairs(fields.items(), |v| json_str(&reply_bytes(v)))),
                        ],
                        _ => vec![Value::Null, cell(e)],
                    })
                    .collect();
                return (vec![result_column("id", Text), result_column("fields", Text)], rows);
            }
            (
                vec![result_column("#", Int), result_column("value", Text)],
                items.iter().enumerate().map(|(i, r)| vec![Value::Int(i as i64 + 1), cell(r)]).collect(),
            )
        }
        Reply::Bulk(Some(b)) if name == "INFO" => {
            let mut section = String::new();
            let mut rows = Vec::new();
            for line in String::from_utf8_lossy(b).lines() {
                if let Some(s) = line.strip_prefix("# ") {
                    section = s.trim().to_string();
                } else if let Some((k, v)) = line.split_once(':') {
                    rows.push(vec![
                        Value::Str(section.clone()),
                        Value::Str(k.to_string()),
                        Value::Str(v.trim().to_string()),
                    ]);
                }
            }
            (
                vec![
                    result_column("section", Text),
                    result_column("field", Text),
                    result_column("value", Text),
                ],
                rows,
            )
        }
        r => {
            let kind = if matches!(r, Reply::Int(_)) { Int } else { Text };
            (vec![result_column("result", kind)], vec![vec![cell(r)]])
        }
    }
}

/// `db0:keys=12,expires=0,avg_ttl=0` lines of `INFO keyspace`.
fn parse_keyspace(info: &str) -> Vec<(u32, u64)> {
    info.lines()
        .filter_map(|l| {
            let (db, stats) = l.trim().split_once(':')?;
            let db = db.strip_prefix("db")?.parse().ok()?;
            let keys = stats
                .split(',')
                .find_map(|kv| kv.strip_prefix("keys="))
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            Some((db, keys))
        })
        .collect()
}

#[async_trait]
impl DbSession for RedisSession {
    async fn ping(&self) -> Result<Ping, DbError> {
        let t0 = Instant::now();
        let node = self.layout().await?.masters()[0].clone();
        self.call_on(&node, self.target()?.db, cmd(["PING"])).await?;
        Ok(Ping {
            status: ConnectionStatus::Connected,
            latency_ms: t0.elapsed().as_millis() as u32,
        })
    }

    async fn list_schemas(&self) -> Result<Vec<SchemaMeta>, DbError> {
        let home = self.target()?.db;
        let mut dbs: Vec<(u32, u64)> = Vec::new();
        for node in self.layout().await?.masters() {
            // An ACL user without INFO still sees its own database.
            let Ok(r) = self.call_on(&node, 0, cmd(["INFO", "keyspace"])).await else { continue };
            for (db, n) in parse_keyspace(&r.text().unwrap_or_default()) {
                match dbs.iter_mut().find(|(d, _)| *d == db) {
                    Some((_, total)) => *total += n,
                    None => dbs.push((db, n)),
                }
            }
        }
        let editor = *self.editor_db.lock().unwrap();
        for db in [home, editor] {
            if !dbs.iter().any(|(d, _)| *d == db) {
                dbs.push((db, 0));
            }
        }
        dbs.sort();
        let mut out = Vec::with_capacity(dbs.len());
        for (db, count) in dbs {
            let schema = schema_name(db);
            let table = |name: String, rows: u64| {
                Arc::new(TableMeta {
                    name,
                    schema: schema.clone(),
                    kind: NodeKind::Table,
                    columns: columns(),
                    row_count: rows,
                })
            };
            let mut tables = vec![table(ALL_KEYS.to_string(), count)];
            if count > 0 {
                // Without the sample the database still lists `*`.
                let groups = self.prefix_groups(db).await.unwrap_or_default();
                tables.extend(groups.into_iter().map(|(p, n)| table(p, n)));
            }
            out.push(SchemaMeta { name: schema, tables, views: Vec::new(), functions: Vec::new() });
        }
        Ok(out)
    }

    /// Keys declare no references.
    async fn list_relations(&self, _schema: &str) -> Result<Vec<Relation>, DbError> {
        Ok(Vec::new())
    }

    async fn fetch_rows(
        &self,
        table: TableRef,
        query: RowQuery,
        offset: u64,
        limit: u64,
    ) -> Result<Page, DbError> {
        let t0 = Instant::now();
        let db = schema_db(&table.schema)?;
        let list = self.key_list(db, &table.name, offset == 0).await?;
        let (key_filters, other_filters): (Vec<_>, Vec<_>) =
            query.filters.iter().partition(|f| f.column == "key");
        let mut keys: Vec<&Vec<u8>> = list
            .keys
            .iter()
            .filter(|k| {
                let v = bytes_value(k);
                key_filters.iter().all(|f| f.matches(&v))
            })
            .collect();
        let sort = query.sort.as_ref().and_then(|(c, desc)| Some((column_index(c)?, *desc)));
        let (offset, limit) = (offset as usize, limit as usize);
        let (rows, total) = if !other_filters.is_empty() || sort.is_some_and(|(i, _)| i != 0) {
            if keys.len() > FULL_SCAN_ROWS {
                return Err(DbError::new(format!(
                    "filtering or sorting by a column other than key reads every key ({} here, at most \
                     {FULL_SCAN_ROWS}) — narrow the pattern or filter by key first",
                    keys.len()
                )));
            }
            let owned: Vec<Vec<u8>> = keys.into_iter().cloned().collect();
            let mut rows = self.load_rows(db, &owned).await?;
            rows.retain(|r| {
                other_filters
                    .iter()
                    .all(|f| column_index(&f.column).is_some_and(|i| f.matches(&r[i])))
            });
            if let Some((i, desc)) = sort {
                rows.sort_by(|a, b| cmp_values(&a[i], &b[i]));
                if desc {
                    rows.reverse();
                }
            }
            let total = rows.len();
            (rows.into_iter().skip(offset).take(limit).collect(), total)
        } else {
            if sort == Some((0, true)) {
                keys.reverse();
            }
            let total = keys.len();
            let page: Vec<Vec<u8>> = keys.into_iter().skip(offset).take(limit).cloned().collect();
            (self.load_rows(db, &page).await?, total)
        };
        Ok(Page {
            rows,
            total: total as u64,
            exact: list.complete,
            truncated: false,
            elapsed_ms: t0.elapsed().as_millis() as u32,
            columns: None,
            documents: None,
        })
    }

    async fn execute(&self, sql: &str, limit: u64, cancel: &CancelToken) -> Result<QueryPage, DbError> {
        let script = cli::parse_script(sql).map_err(DbError::new)?;
        if script.is_empty() {
            return Err(DbError::new("nothing to run"));
        }
        if let Some(e) = script.iter().find_map(|(_, args)| refused(args)) {
            return Err(DbError::new(e));
        }
        // Stop abandons the call: the connection goes with it (a blocking
        // BLPOP keeps no pool slot).
        cancellable(self.run_script(script, limit), cancel, None::<std::future::Ready<()>>).await
    }

    async fn update_row(
        &self,
        table: TableRef,
        pk: Vec<CellChange>,
        changes: Vec<CellChange>,
    ) -> Result<u64, DbError> {
        let db = schema_db(&table.schema)?;
        let key = pk_key(&pk)?;
        let info = self
            .pipe(db, &[vec![b"TYPE".to_vec(), key.clone()], vec![b"PTTL".to_vec(), key.clone()]], true)
            .await?;
        let t = info[0].text().unwrap_or_default();
        if t == "none" {
            return Err(DbError::new("the key no longer exists"));
        }
        let pttl = info[1].int().filter(|t| *t > 0);
        let mut ops: Vec<Cmd> = Vec::new();
        // Applied after a value rewrite, which would drop the TTL.
        let mut ttl_op = None;
        let mut rewritten = false;
        let mut rename = None;
        for ch in &changes {
            match ch.column.as_str() {
                "value" => {
                    if !EDITABLE_TYPES.contains(&t.as_str()) {
                        return Err(DbError::new(format!(
                            "a {t} cannot be edited in the grid — use the query editor"
                        )));
                    }
                    let size = match size_cmd(&t, &key) {
                        Some(c) => self.call(db, c).await?.int().unwrap_or(0),
                        None => 0,
                    };
                    let shown = if t == "string" { PREVIEW_BYTES } else { PREVIEW_ITEMS };
                    if size > shown {
                        return Err(DbError::new(format!(
                            "this {t} is larger than the grid shows ({size}) — edit it in the query editor"
                        )));
                    }
                    ops.extend(write_cmds(&key, &t, &ch.value)?);
                    rewritten = true;
                }
                "ttl" => match &ch.value {
                    Value::Null => ttl_op = Some(vec![b"PERSIST".to_vec(), key.clone()]),
                    Value::Int(s) if *s > 0 => {
                        ttl_op = Some(vec![b"EXPIRE".to_vec(), key.clone(), s.to_string().into_bytes()])
                    }
                    _ => {
                        return Err(DbError::new(
                            "ttl must be a positive number of seconds (empty = never expires)",
                        ));
                    }
                },
                "key" => rename = Some(value_bytes(&ch.value)).filter(|k| *k != key),
                other => {
                    return Err(DbError::new(format!("{other} follows from the value and cannot be set")));
                }
            }
        }
        match (ttl_op, pttl) {
            (Some(op), _) => ops.push(op),
            (None, Some(ms)) if rewritten => {
                ops.push(vec![b"PEXPIRE".to_vec(), key.clone(), ms.to_string().into_bytes()])
            }
            _ => {}
        }
        if !ops.is_empty() {
            self.transaction(db, &key, ops).await?;
        }
        if let Some(new) = rename {
            if new.is_empty() {
                return Err(DbError::new("key cannot be empty"));
            }
            let done = self.call(db, vec![b"RENAMENX".to_vec(), key, new.clone()]).await?;
            if done.int() == Some(0) {
                return Err(DbError::new(format!(
                    "key {} already exists",
                    String::from_utf8_lossy(&new)
                )));
            }
        }
        self.forget_keys(db);
        Ok(1)
    }

    async fn insert_row(&self, table: TableRef, values: Vec<CellChange>) -> Result<u64, DbError> {
        let db = schema_db(&table.schema)?;
        let get = |c: &str| values.iter().find(|v| v.column == c).map(|v| &v.value);
        let key = get("key").map(value_bytes).filter(|k| !k.is_empty());
        let key = key.ok_or_else(|| DbError::new("key: enter a value"))?;
        let t = match get("type").map(Value::edit_string) {
            Some(t) if !t.trim().is_empty() => t.trim().to_ascii_lowercase(),
            _ => "string".into(),
        };
        if !EDITABLE_TYPES.contains(&t.as_str()) {
            return Err(DbError::new(format!("type must be one of {}", EDITABLE_TYPES.join(", "))));
        }
        if self.call(db, vec![b"EXISTS".to_vec(), key.clone()]).await?.int() == Some(1) {
            return Err(DbError::new(format!("key {} already exists", String::from_utf8_lossy(&key))));
        }
        let mut ops = write_cmds(&key, &t, get("value").unwrap_or(&Value::Null))?;
        if ops.len() == 1 && t != "string" {
            return Err(DbError::new(format!("value of a {t}: Redis does not keep empty collections")));
        }
        match get("ttl") {
            Some(Value::Int(s)) if *s > 0 => {
                ops.push(vec![b"EXPIRE".to_vec(), key.clone(), s.to_string().into_bytes()])
            }
            None | Some(Value::Null) => {}
            Some(_) => return Err(DbError::new("ttl must be a positive number of seconds")),
        }
        self.transaction(db, &key, ops).await?;
        self.forget_keys(db);
        Ok(1)
    }

    async fn delete_row(&self, table: TableRef, pk: Vec<CellChange>) -> Result<u64, DbError> {
        let db = schema_db(&table.schema)?;
        let n = self.call(db, vec![b"DEL".to_vec(), pk_key(&pk)?]).await?.int().unwrap_or(0);
        self.forget_keys(db);
        Ok(n.max(0) as u64)
    }

    async fn subscribe(&self, channels: Vec<String>, cancel: CancelToken) -> Result<PubSubStream, DbError> {
        let channels: Vec<String> = channels.into_iter().filter(|c| !c.is_empty()).collect();
        if channels.is_empty() {
            return Err(DbError::new("enter a channel to listen to"));
        }
        // A cluster broadcasts PUBLISH to every node: any master will do.
        let node = self.layout().await?.masters()[0].clone();
        let mut live = topology::connect(self.target()?, &node.host, node.port).await?;
        let (patterns, exact): (Vec<&String>, Vec<&String>) = channels.iter().partition(|c| is_pattern(c));
        for (name, list) in [("SUBSCRIBE", &exact), ("PSUBSCRIBE", &patterns)] {
            if list.is_empty() {
                continue;
            }
            let mut c = cmd([name]);
            c.extend(list.iter().map(|s| s.as_bytes().to_vec()));
            live.conn.send(&c).await?;
            // One confirmation per channel.
            for _ in 0..list.len() {
                live.conn.read().await?.ok()?;
            }
        }
        let (tx, rx) = tokio::sync::mpsc::channel(PUBSUB_BUFFER);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = tx.closed() => break,
                    r = live.conn.read() => match r {
                        Ok(reply) => {
                            if let Some(m) = pubsub_message(&reply)
                                && tx.send(Ok(m)).await.is_err()
                            {
                                break;
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(Err(e)).await;
                            break;
                        }
                    },
                }
            }
        });
        Ok(rx)
    }

    async fn publish(&self, channel: String, message: String) -> Result<u64, DbError> {
        if channel.is_empty() {
            return Err(DbError::new("enter a channel to publish to"));
        }
        let node = self.layout().await?.masters()[0].clone();
        let r = self
            .call_on(&node, 0, cmd([b"PUBLISH".as_slice(), channel.as_bytes(), message.as_bytes()]))
            .await?;
        Ok(r.int().unwrap_or(0).max(0) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bulk(s: &str) -> Reply {
        Reply::Bulk(Some(s.as_bytes().to_vec()))
    }

    fn arr(items: Vec<Reply>) -> Reply {
        Reply::Array(Some(items))
    }

    #[test]
    fn prefixes_become_literal_patterns() {
        assert_eq!(prefix_pattern("user:"), "user:*");
        assert_eq!(prefix_pattern("a*[b]:"), "a\\*\\[b\\]:*");
    }

    #[test]
    fn keyspace_info_lists_databases() {
        let info = "# Keyspace\r\ndb0:keys=12,expires=1,avg_ttl=0\r\ndb3:keys=5,expires=0,avg_ttl=0\r\n";
        assert_eq!(parse_keyspace(info), [(0, 12), (3, 5)]);
    }

    #[test]
    fn values_render_as_json() {
        let hash = arr(vec![bulk("name"), bulk("Ann \"A\""), bulk("age"), bulk("7")]);
        assert_eq!(render_value("hash", &hash, 2), Value::Str(r#"{"name":"Ann \"A\"","age":"7"}"#.into()));
        let z = arr(vec![bulk("a"), bulk("1.5"), bulk("b"), bulk("inf")]);
        assert_eq!(render_value("zset", &z, 2), Value::Str(r#"{"a":1.5,"b":"inf"}"#.into()));
        let set = arr(vec![bulk("b"), bulk("a")]);
        assert_eq!(render_value("set", &set, 2), Value::Str(r#"["a","b"]"#.into()));
        assert_eq!(render_value("string", &bulk("abc"), 10), Value::Str("abc…".into()));
        let stream = arr(vec![arr(vec![bulk("1-0"), arr(vec![bulk("f"), bulk("v")])])]);
        assert_eq!(render_value("stream", &stream, 1), Value::Str(r#"[{"id":"1-0","f":"v"}]"#.into()));
    }

    #[test]
    fn grid_json_writes_back() {
        let ops = write_cmds(b"k", "hash", &Value::Str(r#"{"a":"1","b":2}"#.into())).unwrap();
        assert_eq!(ops[0], cmd(["DEL", "k"]));
        assert_eq!(ops[1][..2], cmd(["HSET", "k"])[..]);
        assert_eq!(ops[1].len(), 6);
        let ops = write_cmds(b"k", "zset", &Value::Str(r#"{"m":1.5}"#.into())).unwrap();
        assert_eq!(ops[1], cmd(["ZADD", "k", "1.5", "m"]));
        let ops = write_cmds(b"k", "list", &Value::Str("[]".into())).unwrap();
        assert_eq!(ops, [cmd(["DEL", "k"])]);
        assert!(write_cmds(b"k", "list", &Value::Str("{}".into())).is_err());
        assert_eq!(write_cmds(b"k", "string", &Value::Str("v".into())).unwrap(), [cmd(["SET", "k", "v"])]);
    }

    #[test]
    fn editor_replies_take_the_command_shape() {
        let (cols, rows) = render_reply(&cmd(["HGETALL", "h"]), arr(vec![bulk("f"), bulk("v")]));
        assert_eq!(cols.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["field", "value"]);
        assert_eq!(rows, [vec![Value::Str("f".into()), Value::Str("v".into())]]);
        let (cols, rows) = render_reply(&cmd(["SCAN", "0"]), arr(vec![bulk("17"), arr(vec![bulk("a")])]));
        assert_eq!(cols[0].name, "key (next cursor 17)");
        assert_eq!(rows.len(), 1);
        let (cols, _) = render_reply(&cmd(["LRANGE", "l", "0", "-1"]), arr(vec![bulk("x")]));
        assert_eq!(cols[0].name, "#");
        let (_, rows) = render_reply(&cmd(["INFO"]), bulk("# Server\r\nredis_version:7.2.4\r\n"));
        assert_eq!(rows[0][1], Value::Str("redis_version".into()));
        let (cols, rows) = render_reply(&cmd(["INCR", "n"]), Reply::Int(3));
        assert_eq!((cols[0].kind, &rows[0][0]), (ColumnKind::Int, &Value::Int(3)));
    }

    #[test]
    fn pubsub_pushes_become_messages() {
        let m = pubsub_message(&arr(vec![bulk("message"), bulk("news"), bulk("hi")])).unwrap();
        assert_eq!((m.channel.as_str(), m.pattern, m.payload), ("news", None, Value::Str("hi".into())));
        let m = pubsub_message(&arr(vec![bulk("pmessage"), bulk("n*"), bulk("news"), bulk("x")])).unwrap();
        assert_eq!(m.pattern.as_deref(), Some("n*"));
        assert!(pubsub_message(&arr(vec![bulk("subscribe"), bulk("news"), Reply::Int(1)])).is_none());
        assert!(is_pattern("user:*") && !is_pattern("user:1"));
    }

    #[test]
    fn push_mode_commands_are_refused() {
        assert!(refused(&cmd(["subscribe", "ch"])).is_some());
        assert!(refused(&cmd(["CLIENT", "reply", "off"])).is_some());
        assert!(refused(&cmd(["CLIENT", "LIST"])).is_none());
    }

    /// `REDIS_URL=redis://localhost:6379/15 cargo test redis_live -- --ignored`
    /// (writes `databridge:*` keys in that database and deletes them).
    #[test]
    #[ignore = "needs a live Redis (REDIS_URL)"]
    fn redis_live() {
        let url = std::env::var("REDIS_URL").unwrap_or("redis://localhost:6379/15".into());
        let conn = DbConnection {
            id: "t".into(),
            name: "t".into(),
            db_type: crate::core::model::DbType::Redis,
            host: String::new(),
            port: 0,
            database: String::new(),
            user: String::new(),
            password: String::new(),
            url: Some(url),
            status: ConnectionStatus::Disconnected,
            latency_ms: 0,
            ssh: None,
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let s = RedisSession::new(&conn);
            s.ping().await.unwrap();
            let db = s.target().unwrap().db;
            let table = TableRef { schema: schema_name(db), name: "databridge:*".into(), kind: NodeKind::Table };
            let cell = |c: &str, v: Value| CellChange::new(c, ColumnKind::Text, v);
            let _ = s.delete_row(table.clone(), vec![cell("key", Value::Str("databridge:h".into()))]).await;
            s.insert_row(
                table.clone(),
                vec![
                    cell("key", Value::Str("databridge:h".into())),
                    cell("type", Value::Str("hash".into())),
                    cell("value", Value::Str(r#"{"a":"1"}"#.into())),
                    cell("ttl", Value::Int(600)),
                ],
            )
            .await
            .unwrap();
            let page = s.fetch_rows(table.clone(), RowQuery::default(), 0, 50).await.unwrap();
            let row = page.rows.iter().find(|r| r[0] == Value::Str("databridge:h".into())).unwrap();
            assert_eq!((&row[1], &row[3], &row[4]), (&Value::Str("hash".into()), &Value::Int(1), &Value::Str(r#"{"a":"1"}"#.into())));
            s.update_row(
                table.clone(),
                vec![cell("key", Value::Str("databridge:h".into()))],
                vec![cell("value", Value::Str(r#"{"a":"2","b":"3"}"#.into()))],
            )
            .await
            .unwrap();
            let q = s.execute("HGET databridge:h b\nTTL databridge:h", 100, &CancelToken::new()).await.unwrap();
            assert!(matches!(q.rows[0][0], Value::Int(t) if t > 0 && t <= 600), "TTL kept");
            assert!(s.list_schemas().await.unwrap().iter().any(|sc| sc.name == schema_name(db)));
            assert_eq!(s.delete_row(table, vec![cell("key", Value::Str("databridge:h".into()))]).await.unwrap(), 1);
            // Pub/Sub round trip: one exact and one pattern subscription.
            let cancel = CancelToken::new();
            let mut rx = s
                .subscribe(vec!["databridge:ch".into(), "databridge:p*".into()], cancel.clone())
                .await
                .unwrap();
            assert_eq!(s.publish("databridge:ch".into(), "hi".into()).await.unwrap(), 1);
            assert_eq!(s.publish("databridge:px".into(), "yo".into()).await.unwrap(), 1);
            let a = rx.recv().await.unwrap().unwrap();
            let b = rx.recv().await.unwrap().unwrap();
            assert_eq!((a.channel.as_str(), a.payload), ("databridge:ch", Value::Str("hi".into())));
            assert_eq!(b.pattern.as_deref(), Some("databridge:p*"));
            cancel.cancel();
            assert!(rx.recv().await.is_none(), "cancel ends the stream");
        });
    }
}
