//! Cassandra / ScyllaDB driver: `DbSession` over our own CQL native
//! protocol v4 client (`frame.rs`, types in `types.rs`) on tokio TCP
//! (+ rustls via `drivers::net`). No driver crate: the official-style
//! ones bring a load balancer, a schema agent and a large tree.
//! ScyllaDB speaks the same protocol and catalogs and needs no quirk, so
//! the driver keeps no `flavor`.
//!
//! Model mapping: keyspaces → schemas (`system*` / `dse_*` hidden unless
//! named in the URL), tables → tables, materialized views → views, from
//! one pass over `system_schema` (Cassandra 3.0+). Columns are ordered as
//! cqlsh shows them: partition key, clustering columns, then the rest by
//! name; the key columns are the grid's primary key. Collections, UDTs
//! and tuples show as one-line JSON and are written back from it.
//!
//! Paging: CQL has no OFFSET, only the server's `paging_state`. Each grid
//! query (table + filters + page size) keeps the state that starts each
//! page it has reached; a jump forward pages through the ones between,
//! the first page starts over. Pages are filled up to the page size even
//! when `ALLOW FILTERING` makes the server return short ones. Totals: the
//! last page is exact; before it, `system.size_estimates` (partitions,
//! unfiltered tables) or "at least one more" — shown as `~`.
//!
//! Filters bind their values (prepared statements, typed by the server's
//! metadata) with `ALLOW FILTERING`: `=`, `<`, `<=`, `>`, `>=`, and
//! `contains` on lists / sets. CQL has no `!=`, `IS NULL` or substring
//! search, and sorts only inside a partition, so those are refused with a
//! hint to the query editor. Edits: `UPDATE … WHERE <key>` (key columns
//! cannot change), `INSERT … IF NOT EXISTS`, `DELETE … WHERE <key>`.
//! Reads use `LOCAL_ONE`, writes `LOCAL_QUORUM`.
//!
//! The query editor runs one CQL statement per run (`USE ks` switches the
//! editor's keyspace); results stop at the editor's limit. Stop abandons
//! the request (CQL has no cancel); the connection goes with it.
//! Not supported: compression, token-aware routing (contact points are
//! tried in order), SASL other than PLAIN, protocol v5.

mod frame;
mod target;
mod types;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use async_trait::async_trait;
use tokio::sync::{Mutex, MutexGuard};

use crate::core::error::DbError;
use crate::core::model::{
    CellChange, ColumnMeta, ConnectionStatus, DbConnection, FilterOp, NodeKind, Page, Ping,
    QueryPage, Relation, Row, RowQuery, SchemaMeta, TableMeta, TableRef, Value, is_select_like,
};
use crate::core::session::{CancelToken, DbSession, cancellable};

use frame::{Conn, Consistency, Outcome, UNPREPARED};
use target::Target;

const POOL: usize = 3;
/// Rows per round trip when reading the schema catalogs.
const CATALOG_PAGE: i32 = 5_000;
/// Requests per grid page at most (filtered scans return short pages).
const MAX_FILL_ROUNDS: usize = 1_000;

fn quote(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

fn hidden_keyspace(name: &str) -> bool {
    name.starts_with("system") || name.starts_with("dse_") || name == "solr_admin"
}

/// A statement: plain text, or prepared with values bound by the
/// server's parameter types.
#[derive(Clone, Copy)]
enum Stmt<'a> {
    Raw(&'a str),
    Bound(&'a str, &'a [Value]),
}

struct Cursor {
    /// `states[i]` starts grid page `i` (`None`: from the beginning).
    states: Vec<Option<Vec<u8>>>,
    /// The page after which nothing remains, once reached.
    last: Option<usize>,
    estimate: Option<i64>,
}

pub struct CassandraSession {
    target: Result<Target, DbError>,
    conns: Vec<Mutex<Option<Conn>>>,
    next: AtomicUsize,
    /// The query editor's keyspace (`USE ks`).
    editor_ks: std::sync::Mutex<Option<String>>,
    /// Tables as the tree last listed them (columns, key, types).
    tables: std::sync::Mutex<HashMap<(String, String), Arc<TableMeta>>>,
    /// Grid paging per query text.
    cursors: std::sync::Mutex<HashMap<String, Cursor>>,
}

impl CassandraSession {
    pub fn new(conn: &DbConnection) -> Self {
        let target = target::from_connection(conn);
        let ks = target.as_ref().ok().and_then(|t| t.keyspace.clone());
        Self {
            target,
            conns: (0..POOL).map(|_| Mutex::new(None)).collect(),
            next: AtomicUsize::new(0),
            editor_ks: std::sync::Mutex::new(ks),
            tables: std::sync::Mutex::new(HashMap::new()),
            cursors: std::sync::Mutex::new(HashMap::new()),
        }
    }

    fn target(&self) -> Result<&Target, DbError> {
        self.target.as_ref().map_err(Clone::clone)
    }

    async fn open(&self) -> Result<Conn, DbError> {
        let t = self.target()?;
        let mut last = None;
        for (host, port) in &t.hosts {
            match Conn::connect(host, *port, &t.tls, &t.user, &t.password).await {
                Ok(c) => return Ok(c),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| DbError::new("no Cassandra host to connect to")))
    }

    /// A pool slot: an idle open connection if there is one, else an idle
    /// empty slot (opened by the caller), else wait for a busy one.
    async fn slot(&self) -> MutexGuard<'_, Option<Conn>> {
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

    /// One statement on one connection: `USE` first when `keyspace`
    /// differs; a prepared statement the node forgot is prepared again.
    async fn on_conn(
        conn: &mut Conn,
        keyspace: Option<&str>,
        stmt: Stmt<'_>,
        consistency: Consistency,
        page_size: Option<i32>,
        paging_state: Option<&[u8]>,
    ) -> frame::Reply<Outcome> {
        let plain = |cl| frame::Page { consistency: cl, values: &[], page_size: None, paging_state: None };
        if let Some(ks) = keyspace
            && conn.keyspace.as_deref() != Some(ks)
            && let Err(mut e) = conn.query(&format!("USE {}", quote(ks)), &plain(Consistency::LocalOne)).await?
        {
            e.message = format!("USE {ks}: {} — check the keyspace in the connection settings", e.message);
            return Ok(Err(e));
        }
        match stmt {
            Stmt::Raw(cql) => {
                conn.query(cql, &frame::Page { consistency, values: &[], page_size, paging_state }).await
            }
            Stmt::Bound(cql, values) => {
                for attempt in 0..2 {
                    let p = match conn.prepare(cql).await? {
                        Ok(p) => p,
                        Err(e) => return Ok(Err(e)),
                    };
                    if p.params.len() != values.len() {
                        return Err(DbError::new("internal error: bound value count mismatch"));
                    }
                    let mut bound = Vec::with_capacity(values.len());
                    for (spec, v) in p.params.iter().zip(values) {
                        let b = types::encode_value(&spec.ty, v)
                            .map_err(|e| DbError::new(format!("{}: {}", spec.name, e.message())))?;
                        bound.push(b);
                    }
                    let page = frame::Page { consistency, values: &bound, page_size, paging_state };
                    match conn.execute(&p, &page).await? {
                        Err(e) if e.code == UNPREPARED && attempt == 0 => conn.forget_prepared(cql),
                        other => return Ok(other),
                    }
                }
                unreachable!()
            }
        }
    }

    /// Run a statement on a pooled connection. A lost connection is
    /// dropped; `retry` (reads) tries once more on a fresh one.
    async fn run(
        &self,
        keyspace: Option<&str>,
        stmt: Stmt<'_>,
        consistency: Consistency,
        page_size: Option<i32>,
        paging_state: Option<&[u8]>,
        retry: bool,
    ) -> Result<Outcome, DbError> {
        let mut guard = self.slot().await;
        for attempt in 0..2 {
            // Out of the slot for the round trip: a dropped call (cancelled
            // query) drops the half-read connection with it.
            let mut conn = match guard.take() {
                Some(c) => c,
                None => self.open().await?,
            };
            let res = Self::on_conn(&mut conn, keyspace, stmt, consistency, page_size, paging_state).await;
            if !conn.broken {
                *guard = Some(conn);
            }
            match res {
                Ok(Ok(out)) => return Ok(out),
                Ok(Err(server)) => return Err(server.into()),
                Err(e) if attempt == 1 || !retry => return Err(e),
                Err(_) => {}
            }
        }
        unreachable!()
    }

    /// Every row of a catalog query, decoded.
    async fn select_all(&self, cql: &str, values: &[Value]) -> Result<Vec<Row>, DbError> {
        let mut out = Vec::new();
        let mut state: Option<Vec<u8>> = None;
        loop {
            let stmt = if values.is_empty() { Stmt::Raw(cql) } else { Stmt::Bound(cql, values) };
            let rows = match self
                .run(None, stmt, Consistency::LocalOne, Some(CATALOG_PAGE), state.as_deref(), true)
                .await?
            {
                Outcome::Rows(r) => r,
                _ => return Ok(out),
            };
            out.extend(decode_rows(&rows));
            match rows.paging_state {
                Some(s) => state = Some(s),
                None => return Ok(out),
            }
        }
    }

    fn meta(&self, t: &TableRef) -> Result<Arc<TableMeta>, DbError> {
        self.tables
            .lock()
            .unwrap()
            .get(&(t.schema.clone(), t.name.clone()))
            .cloned()
            .ok_or_else(|| DbError::new(format!("{}.{} is not in the tree — refresh it", t.schema, t.name)))
    }

    /// Up to `limit` rows from `state`, asking again while the server
    /// returns short pages. Returns the rows and where the next page starts.
    async fn fill(
        &self,
        cql: &str,
        values: &[Value],
        limit: usize,
        mut state: Option<Vec<u8>>,
    ) -> Result<(Vec<Row>, Option<Vec<u8>>), DbError> {
        let mut rows = Vec::new();
        for _ in 0..MAX_FILL_ROUNDS {
            let want = (limit - rows.len()).max(1) as i32;
            let stmt = Stmt::Bound(cql, values);
            let got = match self.run(None, stmt, Consistency::LocalOne, Some(want), state.as_deref(), true).await? {
                Outcome::Rows(r) => r,
                _ => return Ok((rows, None)),
            };
            rows.extend(decode_rows(&got));
            state = got.paging_state;
            if state.is_none() || rows.len() >= limit {
                break;
            }
        }
        Ok((rows, state))
    }

    async fn size_estimate(&self, t: &TableRef) -> Option<i64> {
        let rows = self
            .select_all(
                "SELECT partitions_count FROM system.size_estimates WHERE keyspace_name = ? AND table_name = ?",
                &[Value::Str(t.schema.clone()), Value::Str(t.name.clone())],
            )
            .await
            .ok()?;
        let sum: i64 = rows.iter().filter_map(|r| match r.first() { Some(Value::Int(n)) => Some(*n), _ => None }).sum();
        (sum > 0).then_some(sum)
    }

    fn forget_pages(&self) {
        self.cursors.lock().unwrap().clear();
    }

    /// `"col" = ? AND …` over the key cells, with their values.
    fn key_clause(meta: &TableMeta, pk: &[CellChange]) -> Result<(String, Vec<Value>), DbError> {
        let mut parts = Vec::new();
        let mut values = Vec::new();
        for c in meta.columns.iter().filter(|c| c.primary_key) {
            let cell = pk
                .iter()
                .find(|p| p.column == c.name)
                .ok_or_else(|| DbError::new(format!("the row has no value for key column {}", c.name)))?;
            parts.push(format!("{} = ?", quote(&c.name)));
            values.push(cell.value.clone());
        }
        if parts.is_empty() {
            return Err(DbError::new("the table has no primary key columns"));
        }
        Ok((parts.join(" AND "), values))
    }
}

fn decode_rows(rows: &frame::Rows) -> Vec<Row> {
    rows.rows
        .iter()
        .map(|r| {
            r.iter()
                .zip(&rows.columns)
                .map(|(cell, spec)| types::decode_value(&spec.ty, cell.as_deref()))
                .collect()
        })
        .collect()
}

fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::Str(s)) => s.clone(),
        Some(other) => other.edit_string(),
        None => String::new(),
    }
}

/// Columns of one table from `system_schema.columns` rows
/// (`column_name, kind, position, type`), in cqlsh order.
fn order_columns(mut cols: Vec<(String, String, i64, String)>) -> Vec<ColumnMeta> {
    let rank = |kind: &str| match kind {
        "partition_key" => 0,
        "clustering" => 1,
        "static" => 2,
        _ => 3,
    };
    cols.sort_by(|a, b| {
        rank(&a.1).cmp(&rank(&b.1)).then_with(|| {
            if rank(&a.1) < 2 { a.2.cmp(&b.2) } else { a.0.cmp(&b.0) }
        })
    });
    cols.into_iter()
        .map(|(name, kind, _, type_)| {
            let key = rank(&kind) < 2;
            ColumnMeta {
                kind: types::kind_of(&type_),
                name,
                type_,
                nullable: !key,
                primary_key: key,
                auto_increment: false,
                has_default: false,
            }
        })
        .collect()
}

/// The grid's filters as a CQL `WHERE` clause with bound values.
fn where_clause(meta: &TableMeta, q: &RowQuery) -> Result<(String, Vec<Value>), DbError> {
    if let Some((col, _)) = &q.sort {
        return Err(DbError::new(format!(
            "Cassandra sorts rows only inside one partition, so the grid cannot sort by {col} — \
             use ORDER BY on a clustering column in the query editor"
        )));
    }
    let mut parts = Vec::new();
    let mut values = Vec::new();
    for f in &q.filters {
        let col = meta.columns.iter().find(|c| c.name == f.column);
        let is_collection = col.is_some_and(|c| {
            let t = c.type_.to_ascii_lowercase();
            t.starts_with("list") || t.starts_with("set") || t.starts_with("frozen<list") || t.starts_with("frozen<set")
        });
        let op = match f.op {
            FilterOp::Eq => "=",
            FilterOp::Lt => "<",
            FilterOp::Le => "<=",
            FilterOp::Gt => ">",
            FilterOp::Ge => ">=",
            FilterOp::Contains if is_collection => "CONTAINS",
            FilterOp::Contains => {
                return Err(DbError::new(format!(
                    "CQL has no substring search ({} contains …) — filter with =, <, >",
                    f.column
                )));
            }
            FilterOp::Ne | FilterOp::IsNull | FilterOp::NotNull => {
                return Err(DbError::new(format!("CQL cannot filter with \"{}\"", f.op.label())));
            }
        };
        parts.push(format!("{} {op} ?", quote(&f.column)));
        values.push(f.value.clone());
    }
    if parts.is_empty() {
        return Ok((String::new(), values));
    }
    Ok((format!(" WHERE {} ALLOW FILTERING", parts.join(" AND ")), values))
}

fn query_page(out: Outcome, limit: u64, t0: Instant) -> QueryPage {
    let elapsed_ms = t0.elapsed().as_millis() as u32;
    match out {
        Outcome::Rows(r) => {
            let columns = r
                .columns
                .iter()
                .map(|c| {
                    let label = types::type_label(&c.ty);
                    ColumnMeta {
                        name: c.name.clone(),
                        kind: types::kind_of(&label),
                        type_: label,
                        nullable: true,
                        primary_key: false,
                        auto_increment: false,
                        has_default: false,
                    }
                })
                .collect();
            let mut rows = decode_rows(&r);
            let truncated = r.paging_state.is_some() || rows.len() as u64 > limit;
            rows.truncate(limit as usize);
            QueryPage { columns, rows, rows_affected: 0, truncated, elapsed_ms }
        }
        _ => QueryPage { columns: Vec::new(), rows: Vec::new(), rows_affected: 0, truncated: false, elapsed_ms },
    }
}

#[async_trait]
impl DbSession for CassandraSession {
    async fn ping(&self) -> Result<Ping, DbError> {
        let t0 = Instant::now();
        self.run(None, Stmt::Raw("SELECT release_version FROM system.local"), Consistency::LocalOne, None, None, true)
            .await?;
        Ok(Ping { status: ConnectionStatus::Connected, latency_ms: t0.elapsed().as_millis() as u32 })
    }

    async fn list_schemas(&self) -> Result<Vec<SchemaMeta>, DbError> {
        let named = self.target()?.keyspace.clone();
        let keyspaces = self.select_all("SELECT keyspace_name FROM system_schema.keyspaces", &[]).await?;
        let tables = self.select_all("SELECT keyspace_name, table_name FROM system_schema.tables", &[]).await?;
        let views = self.select_all("SELECT keyspace_name, view_name FROM system_schema.views", &[]).await?;
        let columns = self
            .select_all("SELECT keyspace_name, table_name, column_name, kind, position, type FROM system_schema.columns", &[])
            .await?;
        let shown = |ks: &str| !hidden_keyspace(ks) || named.as_deref() == Some(ks);
        let mut cols: HashMap<(String, String), Vec<(String, String, i64, String)>> = HashMap::new();
        for r in &columns {
            let ks = text(r.first());
            if !shown(&ks) {
                continue;
            }
            let pos = match r.get(4) { Some(Value::Int(p)) => *p, _ => -1 };
            cols.entry((ks, text(r.get(1)))).or_default().push((text(r.get(2)), text(r.get(3)), pos, text(r.get(5))));
        }
        let mut names: Vec<String> = keyspaces.iter().map(|r| text(r.first())).filter(|k| shown(k)).collect();
        names.sort();
        let mut by_ks: HashMap<String, SchemaMeta> = names
            .iter()
            .map(|k| (k.clone(), SchemaMeta { name: k.clone(), tables: Vec::new(), views: Vec::new(), functions: Vec::new() }))
            .collect();
        let mut metas = HashMap::new();
        for (list, kind) in [(&tables, NodeKind::Table), (&views, NodeKind::View)] {
            for r in list.iter() {
                let (ks, name) = (text(r.first()), text(r.get(1)));
                let Some(schema) = by_ks.get_mut(&ks) else { continue };
                let meta = Arc::new(TableMeta {
                    columns: order_columns(cols.remove(&(ks.clone(), name.clone())).unwrap_or_default()),
                    name: name.clone(),
                    schema: ks.clone(),
                    kind,
                    row_count: 0,
                });
                metas.insert((ks, name), meta.clone());
                if kind == NodeKind::View { schema.views.push(meta) } else { schema.tables.push(meta) }
            }
        }
        *self.tables.lock().unwrap() = metas;
        {
            // A keyspace from the connection settings that does not exist
            // (a typo, a data centre name) would fail every editor run on
            // its `USE`: fall back to the first user keyspace.
            let all: Vec<String> = keyspaces.iter().map(|r| text(r.first())).collect();
            let mut ks = self.editor_ks.lock().unwrap();
            if ks.as_ref().is_none_or(|k| !all.contains(k)) {
                *ks = names.first().cloned();
            }
        }
        let mut out: Vec<SchemaMeta> = names.iter().filter_map(|k| by_ks.remove(k)).collect();
        for s in &mut out {
            s.tables.sort_by(|a, b| a.name.cmp(&b.name));
            s.views.sort_by(|a, b| a.name.cmp(&b.name));
        }
        Ok(out)
    }

    /// CQL has no foreign keys.
    async fn list_relations(&self, _schema: &str) -> Result<Vec<Relation>, DbError> {
        Ok(Vec::new())
    }

    async fn fetch_rows(&self, table: TableRef, query: RowQuery, offset: u64, limit: u64) -> Result<Page, DbError> {
        let t0 = Instant::now();
        let meta = self.meta(&table)?;
        let (filter, values) = where_clause(&meta, &query)?;
        let cols: Vec<String> = meta.columns.iter().map(|c| quote(&c.name)).collect();
        let cql = format!("SELECT {} FROM {}.{}{filter}", cols.join(", "), quote(&table.schema), quote(&table.name));
        let limit = limit.max(1) as usize;
        let key = format!("{cql}\u{0}{values:?}\u{0}{limit}");
        let idx = offset as usize / limit;
        let skip = offset as usize % limit;
        if offset == 0 {
            self.cursors.lock().unwrap().insert(key.clone(), Cursor { states: vec![None], last: None, estimate: None });
        }
        // Walk from the furthest known page start to the wanted one.
        loop {
            let (known, last) = {
                let mut cursors = self.cursors.lock().unwrap();
                let c = cursors.entry(key.clone()).or_insert(Cursor { states: vec![None], last: None, estimate: None });
                (c.states.len(), c.last)
            };
            if idx < known || last.is_some_and(|l| idx > l) {
                break;
            }
            let start = self.cursors.lock().unwrap()[&key].states[known - 1].clone();
            let (_, next) = self.fill(&cql, &values, limit, start).await?;
            let mut cursors = self.cursors.lock().unwrap();
            let c = cursors.get_mut(&key).expect("cursor");
            match next {
                Some(s) => c.states.push(Some(s)),
                None => {
                    c.last = Some(known - 1);
                    break;
                }
            }
        }
        let (start, past_end) = {
            let cursors = self.cursors.lock().unwrap();
            let c = &cursors[&key];
            (c.states.get(idx).cloned(), c.last.is_some_and(|l| idx > l))
        };
        let (mut rows, next) = match start {
            Some(s) if !past_end => self.fill(&cql, &values, limit, s).await?,
            _ => (Vec::new(), None),
        };
        rows.drain(..skip.min(rows.len()));
        {
            let mut cursors = self.cursors.lock().unwrap();
            if let Some(c) = cursors.get_mut(&key) {
                match &next {
                    Some(s) if c.states.len() == idx + 1 => c.states.push(Some(s.clone())),
                    None => c.last = Some(idx),
                    _ => {}
                }
            }
        }
        let shown = offset + rows.len() as u64;
        let (total, exact) = if next.is_none() {
            (shown, true)
        } else {
            let estimate = if query.filters.is_empty() {
                let cached = self.cursors.lock().unwrap().get(&key).and_then(|c| c.estimate);
                match cached {
                    Some(e) => Some(e),
                    None => {
                        let e = self.size_estimate(&table).await;
                        if let (Some(e), Some(c)) = (e, self.cursors.lock().unwrap().get_mut(&key)) {
                            c.estimate = Some(e);
                        }
                        e
                    }
                }
            } else {
                None
            };
            ((estimate.unwrap_or(0).max(0) as u64).max(shown + 1), false)
        };
        Ok(Page {
            rows,
            total,
            exact,
            truncated: false,
            elapsed_ms: t0.elapsed().as_millis() as u32,
            columns: None,
            documents: None,
        })
    }

    async fn execute(&self, sql: &str, limit: u64, cancel: &CancelToken) -> Result<QueryPage, DbError> {
        let cql = sql.trim().trim_end_matches(';').trim().to_string();
        if cql.is_empty() {
            return Err(DbError::new("nothing to run"));
        }
        let read = is_select_like(&cql);
        let ks = self.editor_ks.lock().unwrap().clone();
        let work = async {
            let t0 = Instant::now();
            let cl = if read { Consistency::LocalOne } else { Consistency::LocalQuorum };
            let page = Some((limit.clamp(1, i32::MAX as u64)) as i32);
            let out = self.run(ks.as_deref(), Stmt::Raw(&cql), cl, page, None, false).await?;
            if let Outcome::SetKeyspace(k) = &out {
                *self.editor_ks.lock().unwrap() = Some(k.clone());
            }
            if !read {
                self.forget_pages();
            }
            Ok(query_page(out, limit, t0))
        };
        cancellable(work, cancel, None::<std::future::Ready<()>>).await
    }

    async fn update_row(&self, table: TableRef, pk: Vec<CellChange>, changes: Vec<CellChange>) -> Result<u64, DbError> {
        let meta = self.meta(&table)?;
        if let Some(c) = changes.iter().find(|c| meta.columns.iter().any(|m| m.name == c.column && m.primary_key)) {
            return Err(DbError::new(format!(
                "{} is part of the primary key and cannot change — delete the row and insert it again",
                c.column
            )));
        }
        if changes.is_empty() {
            return Ok(0);
        }
        let set: Vec<String> = changes.iter().map(|c| format!("{} = ?", quote(&c.column))).collect();
        let (key, key_values) = Self::key_clause(&meta, &pk)?;
        let cql = format!("UPDATE {}.{} SET {} WHERE {key}", quote(&table.schema), quote(&table.name), set.join(", "));
        let mut values: Vec<Value> = changes.iter().map(|c| c.value.clone()).collect();
        values.extend(key_values);
        self.run(None, Stmt::Bound(&cql, &values), Consistency::LocalQuorum, None, None, false).await?;
        self.forget_pages();
        Ok(1)
    }

    async fn insert_row(&self, table: TableRef, values: Vec<CellChange>) -> Result<u64, DbError> {
        let values: Vec<CellChange> = values.into_iter().filter(|v| v.value != Value::Null).collect();
        if values.is_empty() {
            return Err(DbError::new("enter the primary key columns"));
        }
        let names: Vec<String> = values.iter().map(|v| quote(&v.column)).collect();
        let marks = vec!["?"; values.len()].join(", ");
        let cql = format!(
            "INSERT INTO {}.{} ({}) VALUES ({marks}) IF NOT EXISTS",
            quote(&table.schema),
            quote(&table.name),
            names.join(", ")
        );
        let bound: Vec<Value> = values.iter().map(|v| v.value.clone()).collect();
        let out = self.run(None, Stmt::Bound(&cql, &bound), Consistency::LocalQuorum, None, None, false).await?;
        // A lightweight transaction answers with `[applied]`.
        if let Outcome::Rows(r) = &out
            && let Some(Value::Bool(false)) = decode_rows(r).first().and_then(|row| row.first().cloned())
        {
            return Err(DbError::new("a row with this primary key already exists"));
        }
        self.forget_pages();
        Ok(1)
    }

    async fn delete_row(&self, table: TableRef, pk: Vec<CellChange>) -> Result<u64, DbError> {
        let meta = self.meta(&table)?;
        let (key, values) = Self::key_clause(&meta, &pk)?;
        let cql = format!("DELETE FROM {}.{} WHERE {key}", quote(&table.schema), quote(&table.name));
        self.run(None, Stmt::Bound(&cql, &values), Consistency::LocalQuorum, None, None, false).await?;
        self.forget_pages();
        Ok(1)
    }

    async fn drop_table(&self, table: TableRef) -> Result<(), DbError> {
        let what = if table.kind == NodeKind::View { "MATERIALIZED VIEW" } else { "TABLE" };
        let cql = format!("DROP {what} {}.{}", quote(&table.schema), quote(&table.name));
        self.run(None, Stmt::Raw(&cql), Consistency::LocalQuorum, None, None, false).await?;
        self.tables.lock().unwrap().remove(&(table.schema, table.name));
        self.forget_pages();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{ColumnKind, Filter};

    fn meta() -> TableMeta {
        TableMeta {
            name: "t".into(),
            schema: "ks".into(),
            kind: NodeKind::Table,
            columns: order_columns(vec![
                ("v".into(), "regular".into(), -1, "text".into()),
                ("ck".into(), "clustering".into(), 0, "int".into()),
                ("tags".into(), "regular".into(), -1, "set<text>".into()),
                ("id".into(), "partition_key".into(), 0, "uuid".into()),
                ("a".into(), "static".into(), -1, "int".into()),
            ]),
            row_count: 0,
        }
    }

    #[test]
    fn columns_follow_cqlsh_order_and_mark_the_key() {
        let m = meta();
        let names: Vec<_> = m.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["id", "ck", "a", "tags", "v"]);
        assert!(m.columns[0].primary_key && m.columns[1].primary_key && !m.columns[2].primary_key);
        assert_eq!(m.columns[3].kind, ColumnKind::Json);
    }

    #[test]
    fn filters_bind_values_and_refuse_what_cql_lacks() {
        let m = meta();
        let f = |column: &str, op, value: Value| Filter {
            column: column.into(),
            kind: ColumnKind::Text,
            type_: String::new(),
            op,
            value,
        };
        let q = RowQuery { filters: vec![f("ck", FilterOp::Ge, Value::Int(3)), f("tags", FilterOp::Contains, Value::Str("x".into()))], sort: None };
        let (sql, vals) = where_clause(&m, &q).unwrap();
        assert_eq!(sql, " WHERE \"ck\" >= ? AND \"tags\" CONTAINS ? ALLOW FILTERING");
        assert_eq!(vals.len(), 2);
        for bad in [
            RowQuery { filters: vec![f("v", FilterOp::Contains, Value::Str("x".into()))], sort: None },
            RowQuery { filters: vec![f("v", FilterOp::IsNull, Value::Null)], sort: None },
            RowQuery { filters: vec![], sort: Some(("v".into(), false)) },
        ] {
            assert!(where_clause(&m, &bad).is_err());
        }
    }

    #[test]
    fn key_clause_covers_every_key_column() {
        let m = meta();
        let pk = vec![
            CellChange::new("id", ColumnKind::Uuid, Value::Str("6ba7b810-9dad-11d1-80b4-00c04fd430c8".into())),
            CellChange::new("ck", ColumnKind::Int, Value::Int(1)),
        ];
        let (sql, vals) = CassandraSession::key_clause(&m, &pk).unwrap();
        assert_eq!(sql, "\"id\" = ? AND \"ck\" = ?");
        assert_eq!(vals.len(), 2);
        assert!(CassandraSession::key_clause(&m, &pk[..1]).is_err());
    }

    #[test]
    fn system_keyspaces_are_hidden() {
        assert!(hidden_keyspace("system_schema") && hidden_keyspace("system_distributed_everywhere"));
        assert!(!hidden_keyspace("shop"));
    }

    /// `CASSANDRA_URL=cassandra://localhost:9042 cargo test cassandra_live -- --ignored`
    /// (creates and drops keyspace `databridge_test`). `CASSANDRA_DC=<dc>`
    /// replicates it with NetworkTopologyStrategy (RF 3) instead of
    /// SimpleStrategy, which ScyllaDB Cloud refuses.
    #[test]
    #[ignore = "needs a live Cassandra or ScyllaDB (CASSANDRA_URL)"]
    fn cassandra_live() {
        let url = std::env::var("CASSANDRA_URL").unwrap_or("cassandra://localhost:9042".into());
        let conn = DbConnection {
            id: "t".into(),
            name: "t".into(),
            db_type: crate::core::model::DbType::Cassandra,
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
            let s = CassandraSession::new(&conn);
            let c = CancelToken::new();
            s.ping().await.unwrap();
            let replication = match std::env::var("CASSANDRA_DC") {
                Ok(dc) => format!("{{'class': 'NetworkTopologyStrategy', '{dc}': 3}}"),
                Err(_) => "{'class': 'SimpleStrategy', 'replication_factor': 1}".into(),
            };
            for cql in [
                "DROP KEYSPACE IF EXISTS databridge_test".to_string(),
                format!("CREATE KEYSPACE databridge_test WITH replication = {replication}"),
                "CREATE TABLE databridge_test.t (id int, ck int, v text, tags set<text>, PRIMARY KEY (id, ck))".into(),
            ] {
                s.execute(&cql, 10, &c).await.unwrap();
            }
            for i in 0..25 {
                s.execute(&format!("INSERT INTO databridge_test.t (id, ck, v, tags) VALUES ({}, {i}, 'v{i}', {{'a'}})", i % 3), 10, &c)
                    .await
                    .unwrap();
            }
            s.list_schemas().await.unwrap();
            let t = TableRef { schema: "databridge_test".into(), name: "t".into(), kind: NodeKind::Table };
            let mut seen = 0;
            for page in 0..3 {
                let p = s.fetch_rows(t.clone(), RowQuery::default(), page * 10, 10).await.unwrap();
                seen += p.rows.len();
                assert_eq!(p.exact, page == 2);
            }
            assert_eq!(seen, 25);
            let key = |id, ck| vec![CellChange::new("id", ColumnKind::Int, Value::Int(id)), CellChange::new("ck", ColumnKind::Int, Value::Int(ck))];
            s.update_row(t.clone(), key(0, 0), vec![CellChange::new("tags", ColumnKind::Json, Value::Str(r#"["x","y"]"#.into()))])
                .await
                .unwrap();
            let q = s.execute("SELECT tags FROM databridge_test.t WHERE id = 0 AND ck = 0", 10, &c).await.unwrap();
            assert_eq!(q.rows[0][0], Value::Str(r#"["x","y"]"#.into()));
            let mut row = key(0, 0);
            row.push(CellChange::new("v", ColumnKind::Text, Value::Str("dup".into())));
            assert!(s.insert_row(t.clone(), row).await.is_err(), "IF NOT EXISTS refuses a duplicate");
            s.delete_row(t, key(0, 0)).await.unwrap();
            s.execute("DROP KEYSPACE databridge_test", 10, &c).await.unwrap();
        });
    }
}
