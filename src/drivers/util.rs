//! Shared helpers for the sqlx drivers.

/// Decode one cell of a dynamically-typed sqlx row into a domain `Value`.
///
/// Grid rows arrive with runtime-known types, so concrete decodings are
/// tried from the narrowest type outward; the first compatible one wins.
/// Anything that fails every attempt (or is SQL NULL) becomes
/// [`Value::Null`]. Dates, UUIDs and JSON are stringified; raw byte
/// arrays become [`Value::Bytes`].
///
/// UUID and JSON decoding is gated on the column's type name: SQLite
/// hands any 16-byte TEXT to `Uuid` (so 'Валентин' — 16 UTF-8 bytes —
/// came back as `d092d0b0-…`) and any JSON-looking TEXT to
/// `serde_json::Value`.
///
/// This is a macro (not a generic fn) on purpose: `Row::try_get` bounds
/// (`T: Decode<DB> + Type<DB>`) can only be proven per concrete database,
/// so the ladder must expand against each driver's row type.
macro_rules! dyn_cell {
    ($row:expr, $i:expr) => {{
        use sqlx::{Column as _, Row, TypeInfo as _};
        let type_name = $row.column($i).type_info().name().to_ascii_uppercase();
        if let Ok(v) = $row.try_get::<Option<i64>, _>($i) {
            v.map($crate::core::model::Value::Int)
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Ok(v) = $row.try_get::<Option<i32>, _>($i) {
            v.map(|x| $crate::core::model::Value::Int(x as i64))
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Ok(v) = $row.try_get::<Option<i16>, _>($i) {
            v.map(|x| $crate::core::model::Value::Int(x as i64))
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Ok(v) = $row.try_get::<Option<i8>, _>($i) {
            v.map(|x| $crate::core::model::Value::Int(x as i64))
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Ok(v) = $row.try_get::<Option<f64>, _>($i) {
            v.map($crate::core::model::Value::Float)
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Ok(v) = $row.try_get::<Option<f32>, _>($i) {
            v.map(|x| $crate::core::model::Value::Float(x as f64))
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Ok(v) = $row.try_get::<Option<bool>, _>($i) {
            v.map($crate::core::model::Value::Bool)
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Ok(v) = $row.try_get::<Option<chrono::NaiveDateTime>, _>($i) {
            v.map(|t| $crate::core::model::Value::Str(t.to_string()))
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Ok(v) = $row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>($i) {
            v.map(|t| $crate::core::model::Value::Str(t.to_string()))
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Ok(v) = $row.try_get::<Option<chrono::NaiveDate>, _>($i) {
            v.map(|t| $crate::core::model::Value::Str(t.to_string()))
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Ok(v) = $row.try_get::<Option<chrono::NaiveTime>, _>($i) {
            v.map(|t| $crate::core::model::Value::Str(t.to_string()))
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Some(Ok(v)) = (type_name == "UUID")
            .then(|| $row.try_get::<Option<uuid::Uuid>, _>($i))
        {
            v.map(|u| $crate::core::model::Value::Str(u.to_string()))
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Some(Ok(v)) = (type_name == "JSON" || type_name == "JSONB")
            .then(|| $row.try_get::<Option<serde_json::Value>, _>($i))
        {
            v.map(|j| $crate::core::model::Value::Str(j.to_string()))
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Ok(v) = $row.try_get::<Option<String>, _>($i) {
            v.map($crate::core::model::Value::Str)
                .unwrap_or($crate::core::model::Value::Null)
        } else if let Ok(v) = $row.try_get::<Option<Vec<u8>>, _>($i) {
            v.map($crate::core::model::Value::Bytes)
                .unwrap_or($crate::core::model::Value::Null)
        } else {
            $crate::core::model::Value::Null
        }
    }};
}
pub(crate) use dyn_cell;

/// Bind one typed cell onto any sqlx query. NULL binds as a typed
/// `Option<T>::None` so PostgreSQL can infer the parameter type; the
/// non-null variants bind by their own value type. A macro for the same
/// reason as [`dyn_cell`]: `Encode`/`Type` bounds are proven per
/// concrete database.
macro_rules! bind_cell {
    ($query:expr, $cell:expr) => {{
        use $crate::core::model::{ColumnKind, Value};
        match (&$cell.value, $cell.kind) {
            (Value::Int(v), _) => $query.bind(*v),
            (Value::Float(v), _) => $query.bind(*v),
            (Value::Bool(v), _) => $query.bind(*v),
            (Value::Str(s), _) => $query.bind(s.clone()),
            (Value::Bytes(b), _) => $query.bind(b.clone()),
            (Value::Null, ColumnKind::Int) => $query.bind(Option::<i64>::None),
            (Value::Null, ColumnKind::Float) => $query.bind(Option::<f64>::None),
            (Value::Null, ColumnKind::Bool) => $query.bind(Option::<bool>::None),
            (Value::Null, _) => $query.bind(Option::<String>::None),
        }
    }};
}
pub(crate) use bind_cell;

/// A failed action with the server's own reason (`FOREIGN KEY constraint
/// failed`, `no such table: dual`, …). The UI shows only the message, never
/// the source, so a bare "failed to insert the row" leaves the user guessing.
pub(crate) fn failed(what: &str, e: sqlx::Error) -> crate::core::error::DbError {
    let detail = match e.as_database_error() {
        Some(db) => db.message().to_string(),
        None => e.to_string(),
    };
    crate::core::error::DbError::with_source(format!("{what}: {detail}"), e)
}

/// [`failed`] for a statement the user wrote.
pub(crate) fn query_error(e: sqlx::Error) -> crate::core::error::DbError {
    failed("query failed", e)
}

/// Run a block of one or more statements (the query editor's selection,
/// an AI chat code block) in order on ONE connection — the caller's, so
/// `BEGIN; …; ROLLBACK;` stays one transaction. A prepared statement holds
/// a single command, and separate `execute` calls take separate pooled
/// connections, so neither sending the block whole nor splitting it
/// across calls worked.
///
/// `run_script!(sql, open_tx, |stmt| run_statement(&mut conn, stmt, limit))`
/// — `$run` is a future per statement. One statement runs as given
/// (unchanged behavior). For several: stops at the first error
/// ("statement 2 of 3: …"); the result is the last one that returned rows
/// (else the last), with `rows_affected` and `elapsed_ms` summed
/// ([`ScriptResult`]).
///
/// `open_tx: &mut bool` tracks a transaction the block opened and has not
/// closed (`model::tx_control`); it lives outside the future so the
/// caller still sees it after a cancel, and rolls it back
/// ([`tx_rolled_back`]) before the connection returns to the pool.
///
/// A macro, not an `async fn` taking an `AsyncFnMut`: the drivers'
/// `execute` futures must be `Send` (`async_trait`), which rustc cannot
/// prove through a generic async closure call (higher-ranked lifetimes).
macro_rules! run_script {
    ($sql:expr, $open_tx:expr, |$stmt:ident| $run:expr) => {{
        let sql: &str = $sql;
        let open_tx: &mut bool = $open_tx;
        let ranges = $crate::core::model::statement_ranges(sql);
        if ranges.len() <= 1 {
            let $stmt: &str = sql;
            let res = $run.await;
            if res.is_ok() {
                $crate::drivers::util::track_tx(open_tx, sql);
            }
            res
        } else {
            let mut acc = $crate::drivers::util::ScriptResult::new(ranges.len());
            let mut failed = None;
            for (k, r) in ranges.into_iter().enumerate() {
                let $stmt: &str = &sql[r];
                match $run.await {
                    Ok(page) => {
                        $crate::drivers::util::track_tx(open_tx, $stmt);
                        acc.push(page);
                    }
                    Err(e) => {
                        failed = Some(acc.failed_at(k, e));
                        break;
                    }
                }
            }
            match failed {
                Some(e) => Err(e),
                None => Ok(acc.finish()),
            }
        }
    }};
}
pub(crate) use run_script;

/// Note what `stmt` (which succeeded) did to an explicit transaction.
pub(crate) fn track_tx(open_tx: &mut bool, stmt: &str) {
    use crate::core::model::{TxControl, tx_control};
    match tx_control(stmt) {
        TxControl::Begin => *open_tx = true,
        TxControl::End => *open_tx = false,
        TxControl::Other => {}
    }
}

/// The combined outcome of a multi-statement block (`run_script!`).
pub(crate) struct ScriptResult {
    total: usize,
    rows: Option<crate::core::model::QueryPage>,
    last: Option<crate::core::model::QueryPage>,
    affected: u64,
    elapsed: u32,
}

impl ScriptResult {
    pub(crate) fn new(total: usize) -> Self {
        Self { total, rows: None, last: None, affected: 0, elapsed: 0 }
    }

    pub(crate) fn push(&mut self, page: crate::core::model::QueryPage) {
        self.affected += page.rows_affected;
        self.elapsed = self.elapsed.saturating_add(page.elapsed_ms);
        if page.columns.is_empty() {
            self.last = Some(page);
        } else {
            self.rows = Some(page);
        }
    }

    /// Statement `k` (0-based) failed: the error names it.
    pub(crate) fn failed_at(&self, k: usize, e: crate::core::error::DbError) -> crate::core::error::DbError {
        crate::core::error::DbError::new(format!("statement {} of {}: {}", k + 1, self.total, e.message()))
    }

    pub(crate) fn finish(self) -> crate::core::model::QueryPage {
        let mut page = self.rows.or(self.last).unwrap_or_else(|| crate::core::model::QueryPage {
            columns: Vec::new(),
            rows: Vec::new(),
            rows_affected: 0,
            truncated: false,
            elapsed_ms: 0,
        });
        page.rows_affected = self.affected;
        page.elapsed_ms = self.elapsed;
        page
    }
}

/// The outcome of a block that left a transaction open, after the driver
/// tried `ROLLBACK` (`rolled_back`): always an error, so the user (or the
/// AI chat) learns the work was not committed.
pub(crate) fn tx_rolled_back(
    res: Result<crate::core::model::QueryPage, crate::core::error::DbError>,
    rolled_back: bool,
) -> Result<crate::core::model::QueryPage, crate::core::error::DbError> {
    let note = if rolled_back {
        "the transaction it opened was rolled back"
    } else {
        "the transaction it opened could not be rolled back; the connection was closed"
    };
    Err(crate::core::error::DbError::new(match res {
        Ok(_) => format!(
            "the block opened a transaction and did not end it — {note}. \
             Put BEGIN … COMMIT (or ROLLBACK) in one block."
        ),
        Err(e) => format!("{} — {note}", e.message()),
    }))
}

#[cfg(test)]
mod tests {
    use super::{ScriptResult, track_tx, tx_rolled_back};
    use crate::core::error::DbError;
    use crate::core::model::{ColumnKind, ColumnMeta, QueryPage, Value};

    fn page(cols: usize, affected: u64, ms: u32) -> QueryPage {
        QueryPage {
            columns: (0..cols)
                .map(|i| ColumnMeta {
                    name: format!("c{i}"),
                    type_: "int4".into(),
                    nullable: true,
                    primary_key: false,
                    auto_increment: false,
                    has_default: false,
                    kind: ColumnKind::Int,
                })
                .collect(),
            rows: if cols > 0 { vec![vec![Value::Int(1)]] } else { Vec::new() },
            rows_affected: affected,
            truncated: false,
            elapsed_ms: ms,
        }
    }

    #[test]
    fn a_script_shows_its_last_result_set_and_sums_counts() {
        let mut acc = ScriptResult::new(4);
        acc.push(page(0, 0, 1)); // BEGIN
        acc.push(page(1, 1, 2)); // INSERT … RETURNING
        acc.push(page(0, 3, 3)); // UPDATE
        acc.push(page(0, 0, 1)); // ROLLBACK
        let p = acc.finish();
        assert_eq!(p.columns.len(), 1);
        assert_eq!((p.rows_affected, p.elapsed_ms), (4, 7));
        let e = ScriptResult::new(3).failed_at(1, DbError::new("query failed: boom"));
        assert_eq!(e.message(), "statement 2 of 3: query failed: boom");
    }

    #[test]
    fn open_transactions_are_tracked_and_reported() {
        let mut open = false;
        for (stmt, want) in [("BEGIN", true), ("INSERT INTO t VALUES (1)", true), ("ROLLBACK TO s", true), ("COMMIT", false)] {
            track_tx(&mut open, stmt);
            assert_eq!(open, want, "{stmt}");
        }
        let left_open = tx_rolled_back(Ok(page(0, 1, 1)), true).err().unwrap();
        assert!(left_open.message().contains("did not end it"));
        let failed = tx_rolled_back(Err(DbError::new("statement 2 of 3: query failed: x")), true).err().unwrap();
        assert!(failed.message().starts_with("statement 2 of 3") && failed.message().contains("rolled back"));
    }
}
