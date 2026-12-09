//! PostgreSQL driver: `DbSession` over a lazily-connected sqlx `PgPool`.
//!
//! Introspection runs in batches per schema (relations, columns, primary
//! keys, routines) instead of per table, and row counts are deliberately
//! not fetched (`COUNT(*)` on a production table can be prohibitive; the
//! grid computes the real total on the first page load).
//!
//! Also serves the PostgreSQL-protocol products (`Engine::Postgres`:
//! CockroachDB, YugabyteDB, TimescaleDB, Neon, Supabase). Their quirks
//! hang off `flavor`: CockroachDB hides its `rowid` column from `SELECT *`
//! (`is_hidden`) and cancels by session (`CANCEL QUERIES`, no
//! `pg_cancel_backend`); TimescaleDB hypertables keep `reltuples` at 0 on
//! the parent, so their estimate is `approximate_row_count`.
//!
//! Cells go through `pg_cell`: NUMERIC, `"char"`, `oid` and the `reg*`
//! types are decoded from their binary wire format here (sqlx's decimal
//! features are not enabled; the rest it does not map to our types), and
//! `reg*` ids are turned into names; everything else goes through
//! `util::dyn_cell!`.
//!
//! `execute` runs a block statement by statement on one connection
//! (`util::run_script`), so `BEGIN; …; ROLLBACK;` works; a transaction the
//! block leaves open is rolled back before the connection returns to the
//! pool (`end_open_tx`).

use std::collections::{BTreeMap, HashSet};
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions, PgRow, PgValueFormat};
use sqlx::{Column as _, Row, TypeInfo as _, ValueRef as _};
use tokio::sync::OnceCell;

use crate::core::error::DbError;
use crate::core::model::{is_select_like, total_without_count};
use crate::core::model::{
    CellChange, ColumnKind, ColumnMeta, ConnectionStatus, DbConnection, DbType, NodeKind, Page, Ping,
    QueryPage, Relation, RowQuery, SchemaMeta, SqlDialect, TableMeta, TableRef, Value,
};
use crate::core::session::{CancelToken, DbSession, cancellable};
use crate::drivers::util::{bind_cell, dyn_cell, run_script, tx_rolled_back};

pub struct PostgresSession {
    opts: PgConnectOptions,
    /// When set, parsed natively by sqlx (preserving query options).
    url: Option<String>,
    pool: OnceCell<PgPool>,
    /// Which PostgreSQL-protocol product this is (see the module docs).
    flavor: DbType,
}

impl PostgresSession {
    pub fn new(conn: &DbConnection) -> Self {
        let mut opts = PgConnectOptions::new()
            .host(&conn.host)
            .port(conn.port)
            .username(&conn.user)
            .database(&conn.database);
        if !conn.password.is_empty() {
            opts = opts.password(&conn.password);
        }
        Self {
            opts,
            url: conn.url.clone(),
            pool: OnceCell::new(),
            flavor: conn.db_type,
        }
    }

    /// The pool is created on first use (connect errors surface as
    /// `DbError` on the first session call, e.g. the wizard's ping).
    async fn pool(&self) -> Result<&PgPool, DbError> {
        self.pool
            .get_or_try_init(|| async {
                let opts = match &self.url {
                    Some(url) => PgConnectOptions::from_str(url).map_err(|e| {
                        DbError::with_source("invalid PostgreSQL connection URL", e)
                    })?,
                    None => self.opts.clone(),
                };
                PgPoolOptions::new()
                    .max_connections(4)
                    .acquire_timeout(Duration::from_secs(8))
                    .connect_with(opts)
                    .await
                    .map_err(|e| DbError::with_source("failed to connect to PostgreSQL", e))
            })
            .await
    }
}

/// `"schema"."table"` with embedded quotes doubled. Both parts come from
/// our own introspection, never from user input.
fn pg_ident(schema: &str, name: &str) -> String {
    format!(
        "\"{}\".\"{}\"",
        schema.replace('"', "\"\""),
        name.replace('"', "\"\"")
    )
}

/// Maps both the short `udt_name` ("int8") and the descriptive
/// `data_type` ("integer") spellings.
fn pg_kind(t: &str) -> ColumnKind {
    match t {
        "int2" | "int4" | "int8" | "smallint" | "integer" | "bigint" => ColumnKind::Int,
        "float4" | "float8" | "numeric" | "real" | "double precision" => ColumnKind::Float,
        "bool" | "boolean" => ColumnKind::Bool,
        "json" | "jsonb" => ColumnKind::Json,
        "uuid" => ColumnKind::Uuid,
        "bytea" => ColumnKind::Binary,
        "date" | "timestamp" | "timestamptz" | "timestamp with time zone"
        | "timestamp without time zone" | "time" | "timetz" | "time with time zone"
        | "time without time zone" | "interval" => ColumnKind::Date,
        _ => ColumnKind::Text,
    }
}

/// One result cell. `NUMERIC` is decoded here: sqlx 0.8 reads it only
/// through its `rust_decimal` / `bigdecimal` features (not enabled — no
/// extra crates), so `dyn_cell!` alone turned every NUMERIC into NULL.
/// The exact decimal text is kept (`Value::Str`, "1200.00" as psql
/// prints it) rather than a lossy `f64`.
fn pg_cell(row: &PgRow, i: usize) -> Value {
    let name = row.columns()[i].type_info().name();
    let raw_kind = match name {
        "NUMERIC" => Some(RawKind::Numeric),
        "\"CHAR\"" => Some(RawKind::Char),
        n if n == "OID" || is_reg_type(n) => Some(RawKind::Oid),
        _ => None,
    };
    if let (Some(kind), Ok(raw)) = (raw_kind, row.try_get_raw(i)) {
        if raw.is_null() {
            return Value::Null;
        }
        let decoded = match (raw.format(), kind) {
            (PgValueFormat::Text, _) => raw.as_str().ok().map(|t| Value::Str(t.to_string())),
            (PgValueFormat::Binary, RawKind::Numeric) => {
                raw.as_bytes().ok().and_then(numeric_text).map(Value::Str)
            }
            // `"char"`: one byte (`pg_constraint.contype` = 'f', 'p', …).
            (PgValueFormat::Binary, RawKind::Char) => raw
                .as_bytes()
                .ok()
                .map(|b| Value::Str(b.iter().map(|&c| c as char).collect())),
            // `oid` and `reg*` send the 4-byte object id; `run_statement`
            // swaps reg* ids for names (`name_reg_columns`).
            (PgValueFormat::Binary, RawKind::Oid) => raw
                .as_bytes()
                .ok()
                .and_then(|b| <[u8; 4]>::try_from(b).ok())
                .map(|b| Value::Int(u32::from_be_bytes(b) as i64)),
        };
        if let Some(v) = decoded {
            return v;
        }
    }
    dyn_cell!(row, i)
}

/// Types `dyn_cell!` cannot decode (sqlx reads them only through
/// features or types we do not use), decoded from raw bytes in `pg_cell`.
#[derive(Clone, Copy)]
enum RawKind {
    Numeric,
    Char,
    Oid,
}

/// The object-identifier alias types (`regclass`, `regtype`, …), as sqlx
/// names them (catalog `typname`, any case).
fn is_reg_type(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "regclass" | "regtype" | "regproc" | "regprocedure" | "regoper" | "regoperator"
            | "regnamespace" | "regrole" | "regconfig" | "regdictionary" | "regcollation"
    )
}

/// `reg*` columns arrive as object ids; show the names psql shows
/// (`order_items`, not 16412) with one lookup per such column. On any
/// failure (e.g. inside an aborted transaction) the ids stay.
async fn name_reg_columns(conn: &mut sqlx::PgConnection, columns: &[ColumnMeta], rows: &mut [Vec<Value>]) {
    for (ci, col) in columns.iter().enumerate() {
        let ty = col.type_.to_ascii_lowercase();
        if !is_reg_type(&ty) {
            continue;
        }
        let ids: Vec<i64> = rows
            .iter()
            .filter_map(|r| match r.get(ci) {
                Some(Value::Int(v)) => Some(*v),
                _ => None,
            })
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if ids.is_empty() {
            continue;
        }
        // `ty` is one of the fixed names `is_reg_type` accepts, never user input.
        let sql = format!("SELECT o, o::oid::{ty}::text FROM unnest($1::int8[]) AS o");
        let Ok(pairs) = sqlx::query_as::<_, (i64, String)>(&sql).bind(&ids).fetch_all(&mut *conn).await else {
            continue;
        };
        let names: std::collections::HashMap<i64, String> = pairs.into_iter().collect();
        for r in rows.iter_mut() {
            if let Some(Value::Int(v)) = r.get(ci) {
                if let Some(n) = names.get(v) {
                    r[ci] = Value::Str(n.clone());
                }
            }
        }
    }
}

/// PostgreSQL's binary NUMERIC (`numeric_send`): `ndigits`, `weight`,
/// `sign`, `dscale` (all 16-bit, big-endian), then `ndigits` base-10000
/// digits; the value is Σ digit[k]·10000^(weight−k). Rendered like
/// `numeric_out`: `dscale` fraction digits, `NaN` / `Infinity`.
/// `None` for a malformed buffer.
fn numeric_text(b: &[u8]) -> Option<String> {
    use std::fmt::Write as _;
    let word = |k: usize| -> Option<u16> { Some(u16::from_be_bytes([*b.get(k)?, *b.get(k + 1)?])) };
    let ndigits = word(0)? as usize;
    let weight = word(2)? as i16 as i64;
    let sign = word(4)?;
    let dscale = word(6)? as usize;
    match sign {
        0x0000 | 0x4000 => {}
        0xC000 => return Some("NaN".into()),
        0xD000 => return Some("Infinity".into()),
        0xF000 => return Some("-Infinity".into()),
        _ => return None,
    }
    let digits = (0..ndigits)
        .map(|k| word(8 + 2 * k).filter(|d| *d < 10_000))
        .collect::<Option<Vec<u16>>>()?;
    let digit = |k: i64| -> u16 {
        usize::try_from(k).ok().and_then(|k| digits.get(k).copied()).unwrap_or(0)
    };
    let mut s = String::new();
    if sign == 0x4000 && digits.iter().any(|d| *d != 0) {
        s.push('-');
    }
    if weight < 0 {
        s.push('0');
    } else {
        for k in 0..=weight {
            let _ = if k == 0 { write!(s, "{}", digit(k)) } else { write!(s, "{:04}", digit(k)) };
        }
    }
    if dscale > 0 {
        let mut frac = String::with_capacity(dscale + 4);
        let mut k = weight + 1;
        while frac.len() < dscale {
            let _ = write!(frac, "{:04}", digit(k));
            k += 1;
        }
        frac.truncate(dscale);
        s.push('.');
        s.push_str(&frac);
    }
    Some(s)
}

fn type_label(udt: &str, char_len: Option<i32>, num_prec: Option<i32>, num_scale: Option<i32>) -> String {
    if let Some(n) = char_len {
        if n > 0 {
            return format!("{udt}({n})");
        }
    }
    if udt == "numeric" {
        if let (Some(p), Some(s)) = (num_prec, num_scale) {
            return format!("numeric({p},{s})");
        }
    }
    udt.to_string()
}

#[async_trait]
impl DbSession for PostgresSession {
    async fn ping(&self) -> Result<Ping, DbError> {
        let pool = self.pool().await?;
        let t0 = Instant::now();
        sqlx::query_scalar::<_, i32>("SELECT 1")
            .fetch_one(pool)
            .await
            .map_err(|e| DbError::with_source("PostgreSQL ping failed", e))?;
        Ok(Ping {
            status: ConnectionStatus::Connected,
            latency_ms: t0.elapsed().as_millis() as u32,
        })
    }

    async fn list_schemas(&self) -> Result<Vec<SchemaMeta>, DbError> {
        let pool = self.pool().await?.clone();
        let names: Vec<String> = sqlx::query_scalar(
            "SELECT nspname FROM pg_namespace \
             WHERE nspname NOT IN ('pg_catalog', 'information_schema', \
                                   'crdb_internal', 'pg_extension') \
               AND nspname NOT LIKE 'pg\\_temp%' \
               AND nspname NOT LIKE 'pg\\_toast%' \
               AND nspname NOT LIKE '\\_timescaledb\\_%' \
               AND nspname NOT LIKE 'timescaledb\\_%' \
             ORDER BY nspname",
        )
        .fetch_all(&pool)
        .await
        .map_err(|e| DbError::with_source("failed to list PostgreSQL schemas", e))?;
        // Schemas introspect concurrently (bounded by the pool size).
        let mut set = tokio::task::JoinSet::new();
        let flavor = self.flavor;
        for (ix, name) in names.into_iter().enumerate() {
            let pool = pool.clone();
            set.spawn(async move { (ix, schema_meta(&pool, name, flavor).await) });
        }
        let mut out = Vec::new();
        while let Some(done) = set.join_next().await {
            let (ix, meta) = done.map_err(|_| DbError::new("schema introspection task failed"))?;
            out.push((ix, meta?));
        }
        out.sort_by_key(|(ix, _)| *ix);
        Ok(out.into_iter().map(|(_, m)| m).collect())
    }

    async fn list_relations(&self, schema: &str) -> Result<Vec<Relation>, DbError> {
        let pool = self.pool().await?;
        let rows: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT tc.table_name, kcu.column_name, ccu.table_name, ccu.column_name \
             FROM information_schema.table_constraints tc \
             JOIN information_schema.key_column_usage kcu \
               ON kcu.constraint_name = tc.constraint_name \
              AND kcu.table_schema = tc.table_schema \
             JOIN information_schema.constraint_column_usage ccu \
               ON ccu.constraint_name = tc.constraint_name \
              AND ccu.table_schema = tc.table_schema \
             WHERE tc.constraint_type = 'FOREIGN KEY' AND tc.table_schema = $1",
        )
        .bind(schema)
        .fetch_all(pool)
        .await
        .map_err(|e| {
            DbError::with_source(format!("failed to read foreign keys of {schema}"), e)
        })?;
        Ok(rows
            .into_iter()
            .map(|(ft, fc, tt, tc)| Relation {
                from_table: ft,
                from_column: fc,
                to_table: tt,
                to_column: tc,
            })
            .collect())
    }

    async fn fetch_rows(
        &self,
        table: TableRef,
        query: RowQuery,
        offset: u64,
        limit: u64,
    ) -> Result<Page, DbError> {
        let pool = self.pool().await?;
        let t0 = Instant::now();
        let ident = pg_ident(&table.schema, &table.name);
        let cl = SqlDialect::Postgres.clauses(&query, 3);
        let filtered = query.is_filtered();
        // The page and the planner's row estimate in parallel (two pool
        // connections); an exact COUNT(*) only when neither settles the
        // total (see `total_without_count`). Filtered pages skip the
        // estimate — it describes the whole table.
        let page_sql = format!(
            "SELECT * FROM {ident}{}{} LIMIT $1 OFFSET $2",
            cl.where_, cl.order
        );
        let mut page = sqlx::query(&page_sql).bind(limit as i64).bind(offset as i64);
        for b in &cl.binds {
            page = bind_cell!(page, b);
        }
        let page = page.fetch_all(pool);
        // reltuples: -1 = never analyzed (PG 14+), 0 for views.
        let estimate = async {
            if filtered {
                return Ok(None);
            }
            if self.flavor == DbType::TimescaleDb {
                // Hypertables and plain tables alike; any error (an old
                // extension, a view) falls back to reltuples.
                let approx = sqlx::query_scalar::<_, Option<i64>>(
                    "SELECT approximate_row_count(format('%I.%I', $1::text, $2::text)::regclass)",
                )
                .bind(&table.schema)
                .bind(&table.name)
                .fetch_optional(pool)
                .await;
                if let Ok(Some(Some(n))) = approx {
                    if n > 0 {
                        return Ok(Some(Some(n)));
                    }
                }
            }
            sqlx::query_scalar::<_, Option<i64>>(
                "SELECT c.reltuples::bigint FROM pg_class c \
                 JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE n.nspname = $1 AND c.relname = $2",
            )
            .bind(&table.schema)
            .bind(&table.name)
            .fetch_optional(pool)
            .await
        };
        let (rows, estimate) = tokio::join!(page, estimate);
        let rows = rows.map_err(super::util::query_error)?;
        let estimate = estimate.ok().flatten().flatten();
        let (total, exact) = match total_without_count(offset, limit, rows.len(), estimate) {
            Some(t) => t,
            None => {
                // Same WHERE, parameters renumbered from $1.
                let cc = SqlDialect::Postgres.clauses(&query, 1);
                let count_sql = format!("SELECT COUNT(*) FROM {ident}{}", cc.where_);
                let mut q = sqlx::query_scalar::<_, i64>(&count_sql);
                for b in &cc.binds {
                    q = bind_cell!(q, b);
                }
                let n: i64 = q
                    .fetch_one(pool)
                    .await
                    .map_err(|e| {
                        DbError::with_source(
                            format!("failed to count {}.{}", table.schema, table.name),
                            e,
                        )
                    })?;
                (n as u64, true)
            }
        };
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            let mut r = Vec::with_capacity(row.len());
            for i in 0..row.len() {
                r.push(pg_cell(row, i));
            }
            out.push(r);
        }
        Ok(Page {
            rows: out,
            total,
            exact,
            truncated: total > offset + limit,
            elapsed_ms: t0.elapsed().as_millis() as u32,
            columns: None,
            documents: None,
        })
    }

    async fn execute(
        &self,
        sql: &str,
        limit: u64,
        cancel: &CancelToken,
    ) -> Result<QueryPage, DbError> {
        let pool = self.pool().await?;
        let mut conn = pool
            .acquire()
            .await
            .map_err(|e| DbError::with_source("failed to connect to PostgreSQL", e))?;
        if self.flavor == DbType::CockroachDb {
            // No pg_cancel_backend: cancel this session's running
            // statements by the session id, from another pool connection.
            let session: String = sqlx::query_scalar("SHOW session_id")
                .fetch_one(&mut *conn)
                .await
                .map_err(super::util::query_error)?;
            let kill = async move {
                let _ = sqlx::query(
                    "CANCEL QUERIES IF EXISTS (SELECT query_id FROM [SHOW CLUSTER STATEMENTS] \
                     WHERE session_id = $1)",
                )
                .bind(session)
                .execute(pool)
                .await;
            };
            let mut open_tx = false;
            let res = cancellable(
                async { run_script!(sql, &mut open_tx, |s| run_statement(&mut conn, s, limit)) },
                cancel,
                Some(kill),
            )
            .await;
            return end_open_tx(conn, open_tx, res).await;
        }
        // The backend pid lets Stop cancel the statement server-side
        // (`pg_cancel_backend` from another pool connection).
        let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *conn)
            .await
            .map_err(super::util::query_error)?;
        let kill = async move {
            let _ = sqlx::query("SELECT pg_cancel_backend($1)")
                .bind(pid)
                .execute(pool)
                .await;
        };
        let mut open_tx = false;
        let res = cancellable(
            async { run_script!(sql, &mut open_tx, |s| run_statement(&mut conn, s, limit)) },
            cancel,
            Some(kill),
        )
        .await;
        end_open_tx(conn, open_tx, res).await
    }

    async fn update_row(
        &self,
        table: TableRef,
        pk: Vec<CellChange>,
        changes: Vec<CellChange>,
    ) -> Result<u64, DbError> {
        let pool = self.pool().await?;
        if changes.is_empty() {
            return Ok(0);
        }
        let ident = pg_ident(&table.schema, &table.name);
        let mut sets = String::new();
        for (i, ch) in changes.iter().enumerate() {
            if i > 0 {
                sets.push_str(", ");
            }
            sets.push_str(&format!("\"{}\" = ${}", ch.column.replace('"', "\"\""), i + 1));
        }
        let mut where_ = String::new();
        for (i, key) in pk.iter().enumerate() {
            if i > 0 {
                where_.push_str(" AND ");
            }
            where_.push_str(&format!(
                "\"{}\" = ${}",
                key.column.replace('"', "\"\""),
                changes.len() + i + 1
            ));
        }
        let sql = format!("UPDATE {ident} SET {sets} WHERE {where_}");
        let mut q = sqlx::query(&sql);
        for ch in &changes {
            q = bind_cell!(q, ch);
        }
        for key in &pk {
            q = bind_cell!(q, key);
        }
        let res = q
            .execute(pool)
            .await
            .map_err(|e| DbError::with_source("failed to update the row", e))?;
        Ok(res.rows_affected())
    }

    async fn insert_row(&self, table: TableRef, values: Vec<CellChange>) -> Result<u64, DbError> {
        let pool = self.pool().await?;
        if values.is_empty() {
            return Ok(0);
        }
        let ident = pg_ident(&table.schema, &table.name);
        let cols = values
            .iter()
            .map(|v| format!("\"{}\"", v.column.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(", ");
        let marks = (1..=values.len())
            .map(|i| format!("${i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!("INSERT INTO {ident} ({cols}) VALUES ({marks})");
        let mut q = sqlx::query(&sql);
        for v in &values {
            q = bind_cell!(q, v);
        }
        let res = q
            .execute(pool)
            .await
            .map_err(|e| DbError::with_source("failed to insert the row", e))?;
        Ok(res.rows_affected())
    }

    async fn delete_row(&self, table: TableRef, pk: Vec<CellChange>) -> Result<u64, DbError> {
        let pool = self.pool().await?;
        let ident = pg_ident(&table.schema, &table.name);
        let mut where_ = String::new();
        for (i, key) in pk.iter().enumerate() {
            if i > 0 {
                where_.push_str(" AND ");
            }
            where_.push_str(&format!("\"{}\" = ${}", key.column.replace('"', "\"\""), i + 1));
        }
        let sql = format!("DELETE FROM {ident} WHERE {where_}");
        let mut q = sqlx::query(&sql);
        for key in &pk {
            q = bind_cell!(q, key);
        }
        let res = q
            .execute(pool)
            .await
            .map_err(|e| DbError::with_source("failed to delete the row", e))?;
        Ok(res.rows_affected())
    }

    async fn drop_table(&self, table: TableRef) -> Result<(), DbError> {
        let Some(keyword) = table.kind.drop_keyword() else {
            return Err(DbError::new(format!("{} cannot be dropped from here", table.name)));
        };
        let pool = self.pool().await?;
        let sql = format!("DROP {keyword} {}", pg_ident(&table.schema, &table.name));
        sqlx::query(&sql)
            .execute(pool)
            .await
            .map_err(|e| DbError::with_source(format!("failed to drop {}", table.name), e))?;
        Ok(())
    }
}

/// Introspect one schema: relations with batched columns and primary keys.
async fn schema_meta(pool: &PgPool, schema: String, flavor: DbType) -> Result<SchemaMeta, DbError> {
    // relkind: 'r' table, 'p' partitioned table, 'v' view, 'm' matview.
    // The four catalog queries run in parallel (pool connections) — one
    // round trip of latency per schema instead of four.
    let rels = async {
        sqlx::query_as::<_, (String, String)>(
            "SELECT c.relname, c.relkind::text AS relkind \
             FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = $1 AND c.relkind IN ('r', 'p', 'v', 'm') \
             ORDER BY c.relname",
        )
        .bind(&schema)
        .fetch_all(pool)
        .await
        .map_err(|e| DbError::with_source(format!("failed to list relations of {schema}"), e))
    };

    // CockroachDB lists its implicit `rowid` key, which `SELECT *` skips.
    let hidden = if flavor == DbType::CockroachDb { " AND is_hidden = 'NO'" } else { "" };
    let cols_sql = format!(
        "SELECT table_name, column_name, udt_name, is_nullable, \
                character_maximum_length, numeric_precision, numeric_scale, \
                column_default, is_identity::text \
         FROM information_schema.columns \
         WHERE table_schema = $1{hidden} \
         ORDER BY table_name, ordinal_position"
    );
    #[allow(clippy::type_complexity)]
    let cols = sqlx::query_as::<
        _,
        (String, String, String, String, Option<i32>, Option<i32>, Option<i32>, Option<String>, String),
    >(&cols_sql)
    .bind(&schema)
    .fetch_all(pool);
    let cols = async {
        cols.await
            .map_err(|e| DbError::with_source(format!("failed to read columns of {schema}"), e))
    };

    let pks = sqlx::query_as::<_, (String, String)>(
        "SELECT tc.table_name, kcu.column_name \
         FROM information_schema.table_constraints tc \
         JOIN information_schema.key_column_usage kcu \
           ON kcu.constraint_name = tc.constraint_name \
          AND kcu.table_schema = tc.table_schema \
         WHERE tc.constraint_type = 'PRIMARY KEY' AND tc.table_schema = $1",
    )
    .bind(&schema)
    .fetch_all(pool);
    let pks = async {
        pks.await
            .map_err(|e| DbError::with_source(format!("failed to read primary keys of {schema}"), e))
    };

    let funcs = sqlx::query_as::<_, (String, String)>(
        "SELECT routine_name, data_type \
         FROM information_schema.routines \
         WHERE routine_schema = $1 AND routine_type = 'FUNCTION' \
         ORDER BY routine_name",
    )
    .bind(&schema)
    .fetch_all(pool);
    let funcs = async {
        funcs.await
            .map_err(|e| DbError::with_source(format!("failed to list functions of {schema}"), e))
    };

    let (rels, cols, pks, funcs) = tokio::try_join!(rels, cols, pks, funcs)?;

    let pk_set: HashSet<(String, String)> = pks.into_iter().collect();

    // Columns grouped per table, in ordinal order.
    let mut by_table: BTreeMap<String, Vec<ColumnMeta>> = BTreeMap::new();
    for (t, c, udt, nullable, char_len, num_prec, num_scale, default, identity) in cols {
        let is_identity = identity == "YES";
        // CockroachDB's SERIAL default is unique_rowid().
        let is_serial = default
            .as_deref()
            .is_some_and(|d| d.starts_with("nextval(") || d.starts_with("unique_rowid("));
        by_table.entry(t).or_default().push(ColumnMeta {
            name: c,
            type_: type_label(&udt, char_len, num_prec, num_scale),
            nullable: nullable == "YES",
            primary_key: false,
            auto_increment: is_identity || is_serial,
            has_default: is_identity || default.is_some(),
            kind: pg_kind(&udt),
        });
    }

    let mut tables: Vec<Arc<TableMeta>> = Vec::new();
    let mut views: Vec<Arc<TableMeta>> = Vec::new();
    for (name, relkind) in rels {
        let mut columns = by_table.remove(&name).unwrap_or_default();
        for c in &mut columns {
            c.primary_key = pk_set.contains(&(name.clone(), c.name.clone()));
        }
        let is_view = relkind == "v" || relkind == "m";
        let meta = Arc::new(TableMeta {
            name: name.clone(),
            schema: schema.clone(),
            kind: if is_view { NodeKind::View } else { NodeKind::Table },
            // No COUNT(*) at introspection time; see the module docs.
            row_count: 0,
            columns,
        });
        if is_view {
            views.push(meta);
        } else {
            tables.push(meta);
        }
    }

    let functions = funcs
        .into_iter()
        .map(|(name, ret)| {
            Arc::new(TableMeta {
                name,
                schema: schema.clone(),
                kind: NodeKind::Function,
                row_count: 0,
                columns: vec![ColumnMeta {
                    name: "returns".into(),
                    type_: ret.clone(),
                    nullable: true,
                    primary_key: false,
                    auto_increment: false,
                    has_default: false,
                    kind: pg_kind(&ret),
                }],
            })
        })
        .collect();

    Ok(SchemaMeta {
        name: schema,
        tables,
        views,
        functions,
    })
}

/// One statement of the query editor on a dedicated connection (the
/// caller may cancel it by its server-side id).
/// After a block: a transaction it opened and left open (or failed
/// inside) is rolled back here, so the connection never goes back to the
/// pool "idle in transaction" for the next caller. A connection that
/// cannot roll back is closed instead of returned.
async fn end_open_tx(
    mut conn: sqlx::pool::PoolConnection<sqlx::Postgres>,
    open_tx: bool,
    res: Result<QueryPage, DbError>,
) -> Result<QueryPage, DbError> {
    if !open_tx {
        return res;
    }
    let rolled_back = sqlx::query("ROLLBACK").execute(&mut *conn).await.is_ok();
    if !rolled_back {
        let _ = conn.close().await;
    }
    tx_rolled_back(res, rolled_back)
}

async fn run_statement(
    conn: &mut sqlx::PgConnection,
    sql: &str,
    limit: u64,
) -> Result<QueryPage, DbError> {
    let t0 = Instant::now();
    if !is_select_like(sql) {
        let res = sqlx::query(sql)
            .execute(&mut *conn)
            .await
            .map_err(super::util::query_error)?;
        return Ok(QueryPage {
            columns: Vec::new(),
            rows: Vec::new(),
            rows_affected: res.rows_affected(),
            truncated: false,
            elapsed_ms: t0.elapsed().as_millis() as u32,
        });
    }
    let rows = sqlx::query(sql)
        .fetch_all(&mut *conn)
        .await
        .map_err(super::util::query_error)?;
    let mut columns: Vec<ColumnMeta> = rows
        .first()
        .map(|r| {
            r.columns()
                .iter()
                .map(|c| ColumnMeta {
                    name: c.name().to_string(),
                    type_: c.type_info().to_string(),
                    nullable: true,
                    primary_key: false,
                    auto_increment: false,
                    has_default: false,
                    kind: pg_kind(c.type_info().name()),
                })
                .collect()
        })
        .unwrap_or_default();
    if columns.is_empty() && rows.is_empty() {
        // `SELECT` with no rows still knows its column list through
        // the statement metadata — fall back to a re-run via `fetch`
        // is overkill; report an empty result set.
        columns = Vec::new();
    }
    let truncated = rows.len() > limit as usize;
    let mut out = Vec::with_capacity(rows.len().min(limit as usize));
    for row in rows.into_iter().take(limit as usize) {
        let mut r = Vec::with_capacity(row.len());
        for i in 0..row.len() {
            r.push(pg_cell(&row, i));
        }
        out.push(r);
    }
    name_reg_columns(conn, &columns, &mut out).await;
    Ok(QueryPage {
        columns,
        rows: out,
        rows_affected: 0,
        truncated,
        elapsed_ms: t0.elapsed().as_millis() as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::numeric_text;

    /// `numeric_send` bytes: header words, then base-10000 digits.
    fn wire(weight: i16, sign: u16, dscale: u16, digits: &[u16]) -> Vec<u8> {
        let mut b = Vec::new();
        for w in [digits.len() as u16, weight as u16, sign, dscale] {
            b.extend_from_slice(&w.to_be_bytes());
        }
        for d in digits {
            b.extend_from_slice(&d.to_be_bytes());
        }
        b
    }

    #[test]
    fn numeric_renders_like_numeric_out() {
        let t = |w, s, sc, d: &[u16]| numeric_text(&wire(w, s, sc, d)).unwrap();
        assert_eq!(t(0, 0, 2, &[1200]), "1200.00");
        assert_eq!(t(1, 0, 5, &[2, 6383]), "26383.00000");
        assert_eq!(t(1, 0, 0, &[1]), "10000");
        assert_eq!(t(0, 0, 0, &[]), "0");
        assert_eq!(t(0, 0, 2, &[]), "0.00");
        assert_eq!(t(-1, 0x4000, 4, &[123]), "-0.0123");
        assert_eq!(t(-2, 0, 6, &[100]), "0.000001");
        assert_eq!(t(0, 0x4000, 3, &[12, 3450]), "-12.345");
        assert_eq!(t(2, 0, 1, &[9, 9999, 9999, 5000]), "999999999.5");
    }

    #[test]
    fn numeric_special_values_and_garbage() {
        assert_eq!(numeric_text(&wire(0, 0xC000, 0, &[])).as_deref(), Some("NaN"));
        assert_eq!(numeric_text(&wire(0, 0xD000, 0, &[])).as_deref(), Some("Infinity"));
        assert_eq!(numeric_text(&wire(0, 0xF000, 0, &[])).as_deref(), Some("-Infinity"));
        assert_eq!(numeric_text(&[0, 1, 0]), None); // truncated header
        let mut short = wire(0, 0, 0, &[5]);
        short.pop(); // truncated digit
        assert_eq!(numeric_text(&short), None);
        assert_eq!(numeric_text(&wire(0, 0, 0, &[10_000])), None); // not base 10000
    }

    /// `POSTGRES_URL=postgres://…/db` (or `POSTGRES_CONN=<remembered name>`)
    /// `cargo test postgres_live -- --ignored`. Touches only temp tables.
    #[test]
    #[ignore]
    fn postgres_live() {
        use crate::core::model::{ConnectionStatus, DbConnection, DbType, QueryPage, Value};
        use crate::core::session::{CancelToken, DbSession};
        // A URL, or a remembered connection by name (`POSTGRES_CONN`): its
        // password comes from the keyring, never through the environment.
        let conn = match std::env::var("POSTGRES_CONN") {
            Ok(name) => crate::core::storage::load_connections()
                .into_iter()
                .find(|c| c.name == name)
                .expect("no remembered connection with that name"),
            Err(_) => DbConnection {
                id: "t".into(),
                name: "t".into(),
                db_type: DbType::PostgreSql,
                host: String::new(),
                port: 0,
                database: String::new(),
                user: String::new(),
                password: String::new(),
                url: Some(std::env::var("POSTGRES_URL").expect("set POSTGRES_URL or POSTGRES_CONN")),
                status: ConnectionStatus::Disconnected,
                latency_ms: 0,
                ssh: None,
            },
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let s = super::PostgresSession::new(&conn);
            let run = |sql: &'static str| {
                let s = &s;
                async move { s.execute(sql, 100, &CancelToken::new()).await }
            };
            let cell = |p: &QueryPage, c: usize| p.rows[0][c].clone();

            // One block = one connection: a temp table (per-connection)
            // survives across its statements, and ROLLBACK undoes the
            // INSERT; the result is the last result set.
            let p = run("CREATE TEMP TABLE tx_t (x int); BEGIN; INSERT INTO tx_t VALUES (1) RETURNING x;                          ROLLBACK; SELECT count(*) AS n FROM tx_t")
                .await
                .unwrap();
            assert_eq!(cell(&p, 0), Value::Int(0));

            // A failing statement inside BEGIN … ROLLBACK: named, and the
            // transaction is rolled back before the connection is reused.
            let e = run("CREATE TEMP TABLE tx_u (x int CHECK (x > 0)); BEGIN; INSERT INTO tx_u VALUES (0); ROLLBACK")
                .await
                .err()
                .unwrap();
            assert!(e.message().starts_with("statement 3 of 4"), "{}", e.message());
            assert!(e.message().contains("rolled back"), "{}", e.message());

            // A block that leaves a transaction open is rolled back too.
            let e = run("BEGIN; SELECT 1").await.err().unwrap();
            assert!(e.message().contains("did not end it"), "{}", e.message());

            // No pooled connection was left inside a transaction (the
            // server's view; assumes no other client holds one open).
            let p = run("SELECT count(*) FROM pg_stat_activity WHERE state LIKE 'idle in transaction%'")
                .await
                .unwrap();
            assert_eq!(cell(&p, 0), Value::Int(0));

            // Dollar-quoted bodies stay one statement.
            run("DO $$ BEGIN PERFORM 1; PERFORM 2; END $$").await.unwrap();

            // Types dyn_cell! cannot read.
            let p = run("SELECT 1.50::numeric, 'f'::\"char\", 26::oid, 'pg_class'::regclass, 'int4'::regtype")
                .await
                .unwrap();
            assert_eq!(cell(&p, 0), Value::Str("1.50".into()));
            assert_eq!(cell(&p, 1), Value::Str("f".into()));
            assert_eq!(cell(&p, 2), Value::Int(26));
            assert_eq!(cell(&p, 3), Value::Str("pg_class".into()));
            assert_eq!(cell(&p, 4), Value::Str("integer".into()));
        });
    }
}
