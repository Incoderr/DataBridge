//! MySQL driver: `DbSession` over a lazily-connected sqlx `MySqlPool`.
//!
//! MySQL "schemas" are databases. Introspection runs in batches per
//! schema; row counts are not fetched at introspection time (the grid
//! computes the real total on the first page load).
//!
//! Also serves the MySQL-protocol products (`Engine::MySql`: MariaDB,
//! TiDB, PlanetScale, SingleStore, StarRocks, Doris, OceanBase). Their
//! quirks hang off `flavor`: extra system databases to hide, catalogs
//! without `table_constraints` / `routines` (an empty result instead of a
//! failed tree — no PK means the grid inserts only), and a
//! `CONNECTION_ID()` that may come back signed.

use std::collections::{BTreeMap, HashSet};
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use sqlx::mysql::{MySqlConnectOptions, MySqlPool, MySqlPoolOptions, MySqlRow};
use sqlx::{Column as _, Row, TypeInfo as _};
use tokio::sync::OnceCell;

use crate::core::error::DbError;
use crate::core::model::{is_select_like, total_without_count};
use crate::core::model::{
    CellChange, ColumnKind, ColumnMeta, ConnectionStatus, DbConnection, DbType, NodeKind, Page, Ping,
    QueryPage, Relation, RowQuery, SchemaMeta, SqlDialect, TableMeta, TableRef, Value,
};
use crate::core::session::{CancelToken, DbSession, cancellable};
use crate::drivers::util::{bind_cell, dyn_cell, run_script, tx_rolled_back};

/// One result cell. `DECIMAL` arrives as ASCII digits in both the text
/// and the binary protocol, but sqlx 0.8 maps it only to its
/// `rust_decimal` / `bigdecimal` types (not enabled), so `dyn_cell!`
/// alone turned every DECIMAL into NULL. Read the text unchecked and
/// keep it exact (`Value::Str`).
fn mysql_cell(row: &MySqlRow, i: usize) -> Value {
    if row.columns()[i].type_info().name().starts_with("DECIMAL") {
        if let Ok(v) = row.try_get_unchecked::<Option<String>, _>(i) {
            return v.map(Value::Str).unwrap_or(Value::Null);
        }
    }
    dyn_cell!(row, i)
}

pub struct MySqlSession {
    opts: MySqlConnectOptions,
    /// When set, parsed natively by sqlx (preserving query options).
    url: Option<String>,
    pool: OnceCell<MySqlPool>,
    /// Which MySQL-protocol product this is (see the module docs).
    flavor: DbType,
}

impl MySqlSession {
    pub fn new(conn: &DbConnection) -> Self {
        let mut opts = MySqlConnectOptions::new()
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

    async fn pool(&self) -> Result<&MySqlPool, DbError> {
        self.pool
            .get_or_try_init(|| async {
                let opts = match &self.url {
                    Some(url) => MySqlConnectOptions::from_str(url).map_err(|e| {
                        DbError::with_source("invalid MySQL connection URL", e)
                    })?,
                    None => self.opts.clone(),
                };
                MySqlPoolOptions::new()
                    .max_connections(4)
                    .acquire_timeout(Duration::from_secs(8))
                    .connect_with(opts)
                    .await
                    .map_err(|e| DbError::with_source("failed to connect to MySQL", e))
            })
            .await
    }
}

/// System databases hidden from the tree (compared lower-cased: TiDB
/// reports `INFORMATION_SCHEMA` under a binary collation).
fn system_schemas(flavor: DbType) -> &'static [&'static str] {
    const MYSQL: &[&str] = &["information_schema", "mysql", "performance_schema", "sys"];
    match flavor {
        DbType::TiDb => &["information_schema", "mysql", "performance_schema", "sys", "metrics_schema"],
        DbType::SingleStore => &["information_schema", "mysql", "performance_schema", "sys", "memsql", "cluster"],
        DbType::StarRocks => &["information_schema", "mysql", "performance_schema", "sys", "_statistics_"],
        DbType::Doris => &["information_schema", "mysql", "performance_schema", "sys", "__internal_schema"],
        DbType::OceanBase => &[
            "information_schema", "mysql", "performance_schema", "sys", "oceanbase", "lbacsys",
            "oraauditor", "__public", "__recyclebin",
        ],
        _ => MYSQL,
    }
}

/// Whether the catalog is MySQL's own (MySQL / MariaDB): elsewhere a
/// missing `table_constraints` / `routines` view leaves the keys or
/// functions empty instead of failing the whole tree.
fn full_catalog(flavor: DbType) -> bool {
    matches!(flavor, DbType::MySql | DbType::MariaDb)
}

/// `` `schema`.`table` `` with embedded backticks doubled. Both parts come
/// from our own introspection, never from user input.
fn mysql_ident(schema: &str, name: &str) -> String {
    format!(
        "`{}`.`{}`",
        schema.replace('`', "``"),
        name.replace('`', "``")
    )
}

/// `column_type` carries the width (`tinyint(1)`); `data_type` is the
/// bare type name.
fn mysql_kind(column_type: &str, data_type: &str) -> ColumnKind {
    if column_type == "tinyint(1)" {
        return ColumnKind::Bool;
    }
    match data_type {
        "tinyint" | "smallint" | "mediumint" | "int" | "bigint" | "year" => ColumnKind::Int,
        "decimal" | "numeric" | "float" | "double" => ColumnKind::Float,
        "json" => ColumnKind::Json,
        "binary" | "varbinary" | "blob" | "tinyblob" | "mediumblob" | "longblob" => {
            ColumnKind::Binary
        }
        "date" | "datetime" | "timestamp" | "time" => ColumnKind::Date,
        _ => ColumnKind::Text,
    }
}

#[async_trait]
impl DbSession for MySqlSession {
    async fn ping(&self) -> Result<Ping, DbError> {
        let pool = self.pool().await?;
        let t0 = Instant::now();
        sqlx::query_scalar::<_, i64>("SELECT 1")
            .fetch_one(pool)
            .await
            .map_err(|e| DbError::with_source("MySQL ping failed", e))?;
        Ok(Ping {
            status: ConnectionStatus::Connected,
            latency_ms: t0.elapsed().as_millis() as u32,
        })
    }

    async fn list_schemas(&self) -> Result<Vec<SchemaMeta>, DbError> {
        let pool = self.pool().await?.clone();
        let names: Vec<String> = sqlx::query_scalar(
            "SELECT schema_name FROM information_schema.schemata ORDER BY schema_name",
        )
        .fetch_all(&pool)
        .await
        .map_err(|e| DbError::with_source("failed to list MySQL databases", e))?;
        let hidden = system_schemas(self.flavor);
        let names = names
            .into_iter()
            .filter(|n| !hidden.contains(&n.to_ascii_lowercase().as_str()));
        // Databases introspect concurrently (bounded by the pool size).
        let mut set = tokio::task::JoinSet::new();
        let flavor = self.flavor;
        for (ix, name) in names.enumerate() {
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
            "SELECT table_name, column_name, referenced_table_name, referenced_column_name \
             FROM information_schema.key_column_usage \
             WHERE table_schema = ? AND referenced_table_name IS NOT NULL",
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
        let ident = mysql_ident(&table.schema, &table.name);
        let cl = SqlDialect::MySql.clauses(&query, 1);
        let filtered = query.is_filtered();
        // The page and InnoDB's row estimate in parallel; an exact
        // COUNT(*) only when neither settles the total. Filter values
        // bind first (positional `?`), then LIMIT / OFFSET.
        let page_sql = format!("SELECT * FROM {ident}{}{} LIMIT ? OFFSET ?", cl.where_, cl.order);
        let mut page = sqlx::query(&page_sql);
        for b in &cl.binds {
            page = bind_cell!(page, b);
        }
        let page = page.bind(limit).bind(offset).fetch_all(pool);
        // TABLE_ROWS: an estimate for InnoDB, NULL for views.
        let estimate = async {
            if filtered {
                return Ok(None);
            }
            sqlx::query_scalar::<_, Option<u64>>(
                "SELECT TABLE_ROWS FROM information_schema.TABLES \
                 WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ?",
            )
            .bind(&table.schema)
            .bind(&table.name)
            .fetch_optional(pool)
            .await
        };
        let (rows, estimate) = tokio::join!(page, estimate);
        let rows = rows.map_err(super::util::query_error)?;
        let estimate = estimate.ok().flatten().flatten().map(|n| n.min(i64::MAX as u64) as i64);
        let (total, exact) = match total_without_count(offset, limit, rows.len(), estimate) {
            Some(t) => t,
            None => {
                let count_sql = format!("SELECT COUNT(*) FROM {ident}{}", cl.where_);
                let mut q = sqlx::query_scalar::<_, i64>(&count_sql);
                for b in &cl.binds {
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
                r.push(mysql_cell(row, i));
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
            .map_err(|e| DbError::with_source("failed to connect to MySQL", e))?;
        // The connection id lets Stop end the statement server-side
        // (`KILL QUERY` from another pool connection; the connection
        // itself survives). Unsigned on MySQL, signed on some products;
        // without an id Stop just drops the call.
        let id = sqlx::query("SELECT CONNECTION_ID()")
            .fetch_one(&mut *conn)
            .await
            .ok()
            .and_then(|row| {
                row.try_get::<u64, _>(0)
                    .or_else(|_| row.try_get::<i64, _>(0).map(|v| v as u64))
                    .ok()
            });
        let kill = id.map(|id| async move {
            // `id` is the server's own integer — never user input.
            let _ = sqlx::raw_sql(&format!("KILL QUERY {id}")).execute(pool).await;
        });
        let mut open_tx = false;
        let res = cancellable(
            async { run_script!(sql, &mut open_tx, |s| run_statement(&mut conn, s, limit)) },
            cancel,
            kill,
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
        let ident = mysql_ident(&table.schema, &table.name);
        let sets = changes
            .iter()
            .map(|ch| format!("`{}` = ?", ch.column.replace('`', "``")))
            .collect::<Vec<_>>()
            .join(", ");
        let where_ = pk
            .iter()
            .map(|key| format!("`{}` = ?", key.column.replace('`', "``")))
            .collect::<Vec<_>>()
            .join(" AND ");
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
        let ident = mysql_ident(&table.schema, &table.name);
        let cols = values
            .iter()
            .map(|v| format!("`{}`", v.column.replace('`', "``")))
            .collect::<Vec<_>>()
            .join(", ");
        let marks = vec!["?"; values.len()].join(", ");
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
        let ident = mysql_ident(&table.schema, &table.name);
        let where_ = pk
            .iter()
            .map(|key| format!("`{}` = ?", key.column.replace('`', "``")))
            .collect::<Vec<_>>()
            .join(" AND ");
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
        let sql = format!("DROP {keyword} {}", mysql_ident(&table.schema, &table.name));
        sqlx::query(&sql)
            .execute(pool)
            .await
            .map_err(|e| DbError::with_source(format!("failed to drop {}", table.name), e))?;
        Ok(())
    }
}

/// Introspect one database: tables/views with batched columns and keys.
async fn schema_meta(pool: &MySqlPool, schema: String, flavor: DbType) -> Result<SchemaMeta, DbError> {
    // The four catalog queries run in parallel (pool connections) — one
    // round trip of latency per database instead of four.
    let rels = async {
        sqlx::query_as::<_, (String, String)>(
            "SELECT table_name, table_type FROM information_schema.tables \
             WHERE table_schema = ? AND table_type IN ('BASE TABLE', 'VIEW', 'MATERIALIZED VIEW') \
             ORDER BY table_name",
        )
        .bind(&schema)
        .fetch_all(pool)
        .await
        .map_err(|e| DbError::with_source(format!("failed to list tables of {schema}"), e))
    };

    #[allow(clippy::type_complexity)]
    let cols = async {
        sqlx::query_as::<_, (String, String, String, String, String, Option<String>, Option<String>)>(
            "SELECT table_name, column_name, column_type, data_type, is_nullable, \
                    column_default, extra \
             FROM information_schema.columns \
             WHERE table_schema = ? \
             ORDER BY table_name, ordinal_position",
        )
        .bind(&schema)
        .fetch_all(pool)
        .await
        .map_err(|e| DbError::with_source(format!("failed to read columns of {schema}"), e))
    };

    let pks = async {
        sqlx::query_as::<_, (String, String)>(
            "SELECT tc.table_name, kcu.column_name \
             FROM information_schema.table_constraints tc \
             JOIN information_schema.key_column_usage kcu \
               ON kcu.constraint_name = tc.constraint_name \
              AND kcu.table_schema = tc.table_schema \
             WHERE tc.constraint_type = 'PRIMARY KEY' AND tc.table_schema = ?",
        )
        .bind(&schema)
        .fetch_all(pool)
        .await
        .map_err(|e| {
            DbError::with_source(format!("failed to read primary keys of {schema}"), e)
        })
    };

    let funcs = async {
        sqlx::query_as::<_, (String, String)>(
            "SELECT routine_name, data_type \
             FROM information_schema.routines \
             WHERE routine_schema = ? AND routine_type = 'FUNCTION' \
             ORDER BY routine_name",
        )
        .bind(&schema)
        .fetch_all(pool)
        .await
        .map_err(|e| DbError::with_source(format!("failed to list functions of {schema}"), e))
    };

    // Products with a partial catalog: missing keys / routines are empty.
    let pks = async {
        match pks.await {
            Err(_) if !full_catalog(flavor) => Ok(Vec::new()),
            r => r,
        }
    };
    let funcs = async {
        match funcs.await {
            Err(_) if !full_catalog(flavor) => Ok(Vec::new()),
            r => r,
        }
    };
    let (rels, cols, pks, funcs) = tokio::try_join!(rels, cols, pks, funcs)?;

    let pk_set: HashSet<(String, String)> = pks.into_iter().collect();

    let mut by_table: BTreeMap<String, Vec<ColumnMeta>> = BTreeMap::new();
    for (t, c, column_type, data_type, nullable, default, extra) in cols {
        let auto_increment = extra
            .is_some_and(|e| e.to_ascii_lowercase().contains("auto_increment"));
        by_table.entry(t).or_default().push(ColumnMeta {
            name: c,
            type_: column_type.clone(),
            nullable: nullable == "YES",
            primary_key: false,
            auto_increment,
            has_default: auto_increment || default.is_some(),
            kind: mysql_kind(&column_type, &data_type),
        });
    }

    let mut tables: Vec<Arc<TableMeta>> = Vec::new();
    let mut views: Vec<Arc<TableMeta>> = Vec::new();
    for (name, table_type) in rels {
        let mut columns = by_table.remove(&name).unwrap_or_default();
        for c in &mut columns {
            c.primary_key = pk_set.contains(&(name.clone(), c.name.clone()));
        }
        let is_view = table_type != "BASE TABLE";
        let meta = Arc::new(TableMeta {
            name: name.clone(),
            schema: schema.clone(),
            kind: if is_view { NodeKind::View } else { NodeKind::Table },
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
                    kind: mysql_kind(&ret, &ret),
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
/// After a block: roll back a transaction it left open (see the Postgres
/// driver's `end_open_tx`). MySQL also ends a transaction implicitly on
/// DDL; a `ROLLBACK` then is a harmless no-op.
async fn end_open_tx(
    mut conn: sqlx::pool::PoolConnection<sqlx::MySql>,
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
    conn: &mut sqlx::MySqlConnection,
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
    let columns: Vec<ColumnMeta> = rows
        .first()
        .map(|r| {
            r.columns()
                .iter()
                .map(|c| {
                    let t = c.type_info().name().to_lowercase();
                    ColumnMeta {
                        name: c.name().to_string(),
                        type_: c.type_info().to_string(),
                        nullable: true,
                        primary_key: false,
                        auto_increment: false,
                        has_default: false,
                        kind: mysql_kind(&t, &t),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let truncated = rows.len() > limit as usize;
    let mut out = Vec::with_capacity(rows.len().min(limit as usize));
    for row in rows.into_iter().take(limit as usize) {
        let mut r = Vec::with_capacity(row.len());
        for i in 0..row.len() {
            r.push(mysql_cell(&row, i));
        }
        out.push(r);
    }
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
    use super::*;

    #[test]
    fn products_hide_their_own_system_databases() {
        assert!(system_schemas(DbType::TiDb).contains(&"metrics_schema"));
        assert!(system_schemas(DbType::Doris).contains(&"__internal_schema"));
        // A user database named like another product's system one stays.
        assert!(!system_schemas(DbType::MySql).contains(&"cluster"));
        assert!(full_catalog(DbType::MariaDb) && !full_catalog(DbType::StarRocks));
    }
}
