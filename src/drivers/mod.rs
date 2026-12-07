//! Per-database implementations of the DbSession contract.
//!
//! The sqlx drivers are gated behind their cargo features (`postgres` /
//! `mysql` / `sqlite`); MongoDB, Redis and Cassandra are our own light
//! clients (only `bson` beyond crates already in the tree; `net` is their
//! shared TCP + TLS) and ClickHouse speaks its HTTP interface through `reqwest`
//! — all always compiled in. Drivers are reachable only through
//! `core::registry` — the UI never imports them. `ssh` wraps any of them
//! in an SSH tunnel (russh).

#[cfg(any(feature = "postgres", feature = "mysql", feature = "sqlite"))]
mod util;

pub mod cassandra;
pub mod clickhouse;
pub mod mongo;
mod net;
pub mod redis;
pub mod ssh;
#[cfg(feature = "mysql")]
pub mod mysql;
#[cfg(feature = "postgres")]
pub mod postgres;
#[cfg(feature = "sqlite")]
pub mod sqlite;
