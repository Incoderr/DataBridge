//! Domain model shared by the UI and every database driver.
//!
//! These types form the future `DbSession` contract: each driver maps its
//! dialect rows into [`Value`] and its introspection into [`SchemaMeta`] /
//! [`TableMeta`]. The mock in `core::mock` generates data from these types
//! deterministically.

// ---------- Types (the future backend contract) ----------

use std::sync::Arc;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStatus {
    Connected,
    Disconnected,
    Error,
    #[allow(dead_code)]
    Connecting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DbType {
    PostgreSql,
    MySql,
    Sqlite,
    MongoDb,
    Redis,
    MariaDb,
    ClickHouse,
    Cassandra,
    ScyllaDb,
    // PostgreSQL wire protocol: served by the Postgres driver.
    CockroachDb,
    YugabyteDb,
    TimescaleDb,
    Neon,
    Supabase,
    // MySQL wire protocol: served by the MySQL driver.
    TiDb,
    PlanetScale,
    SingleStore,
    StarRocks,
    Doris,
    OceanBase,
    // MongoDB wire protocol: served by the own Mongo client.
    FerretDb,
    DocumentDb,
    CosmosDb,
    // RESP: served by the own Redis client.
    Valkey,
    KeyDb,
    Dragonfly,
}

/// The wire protocol / driver family a [`DbType`] belongs to. Everything
/// driver- or dialect-shaped (registry, quoting, templates, mock trees)
/// matches on this; [`DbType`] itself only adds branding and the small
/// per-product quirks the shared driver handles (`flavor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Engine {
    Postgres,
    MySql,
    Sqlite,
    Mongo,
    ClickHouse,
    Redis,
    Cassandra,
}

impl DbType {
    /// Every type, in the wizard's order: the base engines, the
    /// wire-compatible products grouped by engine, the stubs last.
    pub const ALL: [DbType; 26] = [
        DbType::PostgreSql,
        DbType::MySql,
        DbType::MariaDb,
        DbType::Sqlite,
        DbType::MongoDb,
        DbType::ClickHouse,
        DbType::CockroachDb,
        DbType::YugabyteDb,
        DbType::TimescaleDb,
        DbType::Neon,
        DbType::Supabase,
        DbType::TiDb,
        DbType::PlanetScale,
        DbType::SingleStore,
        DbType::StarRocks,
        DbType::Doris,
        DbType::OceanBase,
        DbType::FerretDb,
        DbType::DocumentDb,
        DbType::CosmosDb,
        DbType::Redis,
        DbType::Valkey,
        DbType::KeyDb,
        DbType::Dragonfly,
        DbType::Cassandra,
        DbType::ScyllaDb,
    ];

    /// The wizard's short list; the rest of `ALL` sits behind "More".
    pub const MAIN: [DbType; 6] = [
        DbType::PostgreSql,
        DbType::MySql,
        DbType::MariaDb,
        DbType::Sqlite,
        DbType::MongoDb,
        DbType::ClickHouse,
    ];

    pub fn engine(self) -> Engine {
        match self {
            DbType::PostgreSql
            | DbType::CockroachDb
            | DbType::YugabyteDb
            | DbType::TimescaleDb
            | DbType::Neon
            | DbType::Supabase => Engine::Postgres,
            DbType::MySql
            | DbType::MariaDb
            | DbType::TiDb
            | DbType::PlanetScale
            | DbType::SingleStore
            | DbType::StarRocks
            | DbType::Doris
            | DbType::OceanBase => Engine::MySql,
            DbType::Sqlite => Engine::Sqlite,
            DbType::MongoDb | DbType::FerretDb | DbType::DocumentDb | DbType::CosmosDb => {
                Engine::Mongo
            }
            DbType::ClickHouse => Engine::ClickHouse,
            DbType::Redis | DbType::Valkey | DbType::KeyDb | DbType::Dragonfly => Engine::Redis,
            DbType::Cassandra | DbType::ScyllaDb => Engine::Cassandra,
        }
    }

    /// The base engine's own type (`TiDb` → `MySql`): a product reuses its
    /// glyph until it ships its own.
    pub fn base(self) -> DbType {
        match self.engine() {
            Engine::Postgres => DbType::PostgreSql,
            Engine::MySql => DbType::MySql,
            Engine::Sqlite => DbType::Sqlite,
            Engine::Mongo => DbType::MongoDb,
            Engine::ClickHouse => DbType::ClickHouse,
            Engine::Redis => DbType::Redis,
            Engine::Cassandra => DbType::Cassandra,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            DbType::PostgreSql => "PostgreSQL",
            DbType::MySql => "MySQL",
            DbType::Sqlite => "SQLite",
            DbType::MongoDb => "MongoDB",
            DbType::Redis => "Redis",
            DbType::MariaDb => "MariaDB",
            DbType::ClickHouse => "ClickHouse",
            DbType::Cassandra => "Cassandra",
            DbType::ScyllaDb => "ScyllaDB",
            DbType::CockroachDb => "CockroachDB",
            DbType::YugabyteDb => "YugabyteDB",
            DbType::TimescaleDb => "TimescaleDB",
            DbType::Neon => "Neon",
            DbType::Supabase => "Supabase",
            DbType::TiDb => "TiDB",
            DbType::PlanetScale => "PlanetScale",
            DbType::SingleStore => "SingleStore",
            DbType::StarRocks => "StarRocks",
            DbType::Doris => "Apache Doris",
            DbType::OceanBase => "OceanBase",
            DbType::FerretDb => "FerretDB",
            DbType::DocumentDb => "Amazon DocumentDB",
            DbType::CosmosDb => "Azure Cosmos DB",
            DbType::Valkey => "Valkey",
            DbType::KeyDb => "KeyDB",
            DbType::Dragonfly => "Dragonfly",
        }
    }

    /// Brand color, e.g. `0x4169E1`: simple-icons' hex, except where it is
    /// black / near-black and would vanish in the dark theme.
    pub fn brand_color(&self) -> u32 {
        match self {
            DbType::PostgreSql => 0x4169E1,
            DbType::MySql => 0x4479A1,
            DbType::Sqlite => 0x003B57,
            DbType::MongoDb => 0x47A248,
            DbType::Redis => 0xFF4438,
            DbType::MariaDb => 0x003545,
            DbType::ClickHouse => 0xFFCC01,
            DbType::Cassandra => 0x1287B1,
            DbType::ScyllaDb => 0x6CD5E7,
            DbType::CockroachDb => 0x6933FF,
            DbType::YugabyteDb => 0xFF6E42,
            DbType::TimescaleDb => 0xFDB515,
            DbType::Neon => 0x34D59A,
            DbType::Supabase => 0x3FCF8E,
            DbType::TiDb => 0xDC150B,
            DbType::PlanetScale => 0x8C8C8C,
            DbType::SingleStore => 0xAA00FF,
            DbType::StarRocks => 0x5B5BD6,
            DbType::Doris => 0x444FD9,
            DbType::OceanBase => 0x0181FD,
            DbType::FerretDb => 0x3BA0D8,
            DbType::DocumentDb => 0xC925D1,
            DbType::CosmosDb => 0x0078D4,
            DbType::Valkey => 0x6983FF,
            DbType::KeyDb => 0xE8392C,
            DbType::Dragonfly => 0x8B5CF6,
        }
    }

    /// Asset path of the brand glyph (`ui/assets.rs`): simple-icons paths,
    /// plus own glyphs in its style for products it lacks.
    pub fn brand_icon(&self) -> &'static str {
        match self {
            DbType::PostgreSql => "brand/postgresql.svg",
            DbType::MySql => "brand/mysql.svg",
            DbType::Sqlite => "brand/sqlite.svg",
            DbType::MongoDb => "brand/mongodb.svg",
            DbType::Redis => "brand/redis.svg",
            DbType::MariaDb => "brand/mariadb.svg",
            DbType::ClickHouse => "brand/clickhouse.svg",
            DbType::Cassandra => "brand/apachecassandra.svg",
            DbType::ScyllaDb => "brand/scylladb.svg",
            DbType::CockroachDb => "brand/cockroachlabs.svg",
            DbType::TimescaleDb => "brand/timescale.svg",
            DbType::Neon => "brand/neon.svg",
            DbType::Supabase => "brand/supabase.svg",
            DbType::TiDb => "brand/tidb.svg",
            DbType::PlanetScale => "brand/planetscale.svg",
            DbType::SingleStore => "brand/singlestore.svg",
            DbType::Doris => "brand/apachedoris.svg",
            DbType::OceanBase => "brand/oceanbase.svg",
            DbType::FerretDb => "brand/ferretdb.svg",
            DbType::DocumentDb => "brand/amazondocumentdb.svg",
            // Not in simple-icons: own glyphs in its style (unofficial).
            DbType::YugabyteDb => "brand/yugabytedb.svg",
            DbType::StarRocks => "brand/starrocks.svg",
            DbType::CosmosDb => "brand/azurecosmosdb.svg",
            DbType::Valkey => "brand/valkey.svg",
            DbType::KeyDb => "brand/keydb.svg",
            DbType::Dragonfly => "brand/dragonfly.svg",
        }
    }

    pub fn default_port(&self) -> u16 {
        match self {
            DbType::Sqlite => 0,
            // The HTTP interface (drivers/clickhouse.rs); TLS is 8443.
            DbType::ClickHouse => 8123,
            DbType::Redis | DbType::Valkey | DbType::KeyDb | DbType::Dragonfly => 6379,
            DbType::Cassandra | DbType::ScyllaDb => 9042,
            DbType::CockroachDb => 26257,
            DbType::YugabyteDb => 5433,
            DbType::TiDb => 4000,
            // The MySQL-protocol port of the frontend (FE) nodes.
            DbType::StarRocks | DbType::Doris => 9030,
            DbType::OceanBase => 2881,
            DbType::CosmosDb => 10255,
            t => match t.engine() {
                Engine::Postgres => 5432,
                Engine::MySql => 3306,
                _ => 27017,
            },
        }
    }

    /// Example connection URL (the wizard's URL placeholder).
    pub fn url_example(&self) -> &'static str {
        match self {
            DbType::PostgreSql => "postgres://user:password@localhost:5432/database",
            DbType::MySql => "mysql://user:password@localhost:3306/database",
            DbType::Sqlite => "sqlite:///path/to/file.db",
            DbType::MongoDb => "mongodb+srv://user:password@cluster0.xxxxx.mongodb.net/database",
            DbType::Redis => "redis://default:password@localhost:6379/0",
            DbType::Valkey => "valkey://default:password@localhost:6379/0",
            DbType::KeyDb | DbType::Dragonfly => "redis://default:password@localhost:6379/0",
            DbType::MariaDb => "mariadb://user:password@localhost:3306/database",
            DbType::ClickHouse => "clickhouse://user:password@localhost:8123/database",
            DbType::Cassandra => "cassandra://user:password@localhost:9042/keyspace",
            DbType::ScyllaDb => "scylla://user:password@localhost:9042/keyspace",
            DbType::CockroachDb => {
                "postgresql://user:password@localhost:26257/defaultdb?sslmode=verify-full"
            }
            DbType::YugabyteDb => "postgres://yugabyte:password@localhost:5433/yugabyte",
            DbType::TimescaleDb => {
                "postgres://tsdbadmin:password@xxxx.tsdb.cloud.timescale.com:5432/tsdb?sslmode=require"
            }
            DbType::Neon => {
                "postgresql://user:password@ep-xxxx.eu-central-1.aws.neon.tech/neondb?sslmode=require"
            }
            DbType::Supabase => {
                "postgresql://postgres.xxxx:password@aws-0-eu-central-1.pooler.supabase.com:5432/postgres"
            }
            DbType::TiDb => "mysql://user:password@localhost:4000/database",
            DbType::PlanetScale => {
                "mysql://user:password@aws.connect.psdb.cloud/database?ssl-mode=required"
            }
            DbType::SingleStore => "mysql://user:password@localhost:3306/database",
            DbType::StarRocks | DbType::Doris => "mysql://root@localhost:9030/database",
            DbType::OceanBase => "mysql://root%40tenant:password@localhost:2881/database",
            DbType::FerretDb => "mongodb://user:password@localhost:27017/database",
            DbType::DocumentDb => {
                "mongodb://user:password@docdb-xxxx.cluster-xxxx.us-east-1.docdb.amazonaws.com:27017/?tls=true&tlsCAFile=global-bundle.pem"
            }
            DbType::CosmosDb => {
                "mongodb://account:key@account.mongo.cosmos.azure.com:10255/?ssl=true&replicaSet=globaldb"
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct DbConnection {
    pub id: String,
    pub name: String,
    pub db_type: DbType,
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    /// Kept in memory only; Stage 3 moves it to the OS keyring.
    pub password: String,
    /// When set, drivers connect via this URL (parsed natively by sqlx,
    /// preserving query options like `sslmode`). The structured fields are
    /// display-only, best-effort extracted from the URL.
    pub url: Option<String>,
    pub status: ConnectionStatus,
    /// how many ms the (mock) ping took
    pub latency_ms: u32,
    /// Reach the database through an SSH tunnel (`drivers/ssh.rs`).
    pub ssh: Option<SshConfig>,
}

/// How the SSH tunnel authenticates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SshAuth {
    #[default]
    Password,
    /// A private key file (OpenSSH / PEM), optionally passphrase-protected.
    Key,
    /// A running agent: the OpenSSH agent or Pageant on Windows,
    /// `SSH_AUTH_SOCK` elsewhere.
    Agent,
}

/// SSH tunnel of a connection: the database host/port are dialled from
/// the SSH server (so `localhost` means the bastion itself).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    #[serde(default)]
    pub auth: SshAuth,
    /// Private key file ([`SshAuth::Key`]); `~` expands to the home dir.
    #[serde(default)]
    pub key_path: String,
    /// The password ([`SshAuth::Password`]) or key passphrase
    /// ([`SshAuth::Key`]). Never serialized — it lives in the OS keyring.
    #[serde(skip)]
    pub secret: String,
}

impl SshConfig {
    /// `user@host:port` — the tunnel's identity in dedupe keys and labels.
    pub fn label(&self) -> String {
        format!("{}@{}:{}", self.user, self.host, self.port)
    }
}

/// Point a connection URL at another `host:port`, keeping the scheme,
/// credentials, path and options (the SSH tunnel's local end). `None`
/// for URLs without an authority, and for seed lists (`h1,h2`) and
/// `+srv` URLs, which a single forwarded port cannot serve.
pub fn rewrite_url_host(url: &str, host: &str, port: u16) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme.ends_with("+srv") {
        return None;
    }
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, authority),
    };
    if hostport.is_empty() || hostport.contains(',') {
        return None;
    }
    let user = userinfo.map(|u| format!("{u}@")).unwrap_or_default();
    Some(format!("{scheme}://{user}{host}:{port}{tail}"))
}

/// Connection-target identity: two recents entries describe the same
/// connection when their targets match (ids, names and credentials are
/// irrelevant). URL mode parses the URL — so the same server matches
/// with or without a password — while structured-fields mode compares
/// the fields. This is the dedupe key of the recents list: repeated
/// connects of one server must reuse its entry, not stack duplicates.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TargetKey {
    pub db_type: DbType,
    /// URL scheme when the connection was created in URL mode, e.g.
    /// `postgres`; `None` for structured-fields connections.
    pub scheme: Option<String>,
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    /// The SSH tunnel (`user@host:port`), if any: `localhost:5432` behind
    /// two different bastions are two different targets.
    pub via: Option<String>,
}

impl TargetKey {
    /// The same target reached through `ssh` (see [`TargetKey::via`]).
    pub fn via(mut self, ssh: Option<&SshConfig>) -> Self {
        self.via = ssh.map(SshConfig::label);
        self
    }

    /// Build from raw parts — either an in-memory [`DbConnection`] or
    /// its stored JSON copy (whose `url` is password-stripped). A URL
    /// overrides the structured fields; a port missing from the URL
    /// falls back to the passed-in one (already normalized by the
    /// wizard's validation).
    pub fn build(
        db_type: DbType,
        url: Option<&str>,
        host: &str,
        port: u16,
        database: &str,
        user: &str,
    ) -> Self {
        let Some(url) = url else {
            return Self {
                db_type,
                scheme: None,
                host: host.into(),
                port,
                database: database.into(),
                user: user.into(),
                via: None,
            };
        };
        let scheme = url.split_once("://").map(|(s, _)| s.to_string());
        match parse_db_url(url) {
            Some(x) => Self {
                db_type,
                scheme,
                host: x.host,
                port: if x.port > 0 { x.port } else { port },
                database: x.database,
                user: x.user,
                via: None,
            },
            None => Self {
                db_type,
                scheme,
                host: host.into(),
                port,
                database: database.into(),
                user: user.into(),
                via: None,
            },
        }
    }
}

impl DbConnection {
    /// The dedupe key of this connection (see [`TargetKey`]).
    pub fn target_key(&self) -> TargetKey {
        TargetKey::build(
            self.db_type,
            self.url.as_deref(),
            &self.host,
            self.port,
            &self.database,
            &self.user,
        )
        .via(self.ssh.as_ref())
    }
}

/// Display-oriented parse of `scheme://[user[:password]@]host[:port][/db][?…]`.
/// The drivers re-parse with sqlx (keeping query options), so this only
/// feeds the host/port/user labels; percent-encoding is left as-is.
pub struct UrlParts {
    pub user: String,
    pub host: String,
    pub port: u16,
    pub database: String,
}

/// What stands in for a secret in a URL shown to the user.
pub const SECRET_MASK: &str = "••••••";

/// Query parameters whose value is a credential (compared case-insensitively).
const SECRET_PARAMS: &[&str] = &[
    "password", "passwd", "pwd", "pass", "sslpassword", "secret", "token",
    "access_token", "auth_token", "api_key", "apikey",
    // Redis Sentinel's own credentials (drivers/redis/target.rs).
    "sentinel_password", "sentinelpassword",
];

fn is_secret_param(key: &str) -> bool {
    SECRET_PARAMS.iter().any(|k| k.eq_ignore_ascii_case(key))
}

/// The secrets [`mask_url_secrets`] took out of a URL: the userinfo
/// password and credential query parameters, as written (still
/// percent-encoded).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UrlSecrets {
    pub password: Option<String>,
    pub params: Vec<(String, String)>,
}

impl UrlSecrets {
    /// Take in what a newer mask found (a password typed over the mask).
    pub fn merge(&mut self, newer: UrlSecrets) {
        if newer.password.is_some() {
            self.password = newer.password;
        }
        for (k, v) in newer.params {
            match self.params.iter_mut().find(|(have, _)| have.eq_ignore_ascii_case(&k)) {
                Some(slot) => slot.1 = v,
                None => self.params.push((k, v)),
            }
        }
    }
}

/// Rewrite a URL's userinfo password and credential query values.
/// `password` / `param` get the current value and return the replacement
/// (`None` drops it). Text without `scheme://` comes back unchanged.
fn rewrite_url_secrets(
    url: &str,
    mut password: impl FnMut(&str) -> Option<String>,
    mut param: impl FnMut(&str, &str) -> Option<String>,
) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let authority = match authority.rsplit_once('@') {
        Some((userinfo, host)) => match userinfo.split_once(':') {
            Some((user, pass)) => match password(pass) {
                Some(p) => format!("{user}:{p}@{host}"),
                None => format!("{user}@{host}"),
            },
            None => authority.to_string(),
        },
        None => authority.to_string(),
    };
    let (before, fragment) = match tail.find('#') {
        Some(ix) => tail.split_at(ix),
        None => (tail, ""),
    };
    let tail = match before.split_once('?') {
        Some((path, query)) => {
            let pairs: Vec<String> = query
                .split('&')
                .filter_map(|pair| match pair.split_once('=') {
                    Some((k, v)) if is_secret_param(k) => param(k, v).map(|v| format!("{k}={v}")),
                    _ => Some(pair.to_string()),
                })
                .collect();
            if pairs.is_empty() {
                path.to_string()
            } else {
                format!("{path}?{}", pairs.join("&"))
            }
        }
        None => before.to_string(),
    };
    format!("{scheme}://{authority}{tail}{fragment}")
}

/// Replace the secrets of a connection URL with [`SECRET_MASK`] for display
/// and return the ones that changed. Parts that are already masked stay as
/// they are, so masking twice changes nothing. Text typed next to a mask
/// (`••••••x`) edits the secret behind it, taken from `prev`.
pub fn mask_url_secrets(url: &str, prev: &UrlSecrets) -> (String, UrlSecrets) {
    let mut found = UrlSecrets::default();
    // A whole mask stands for the old secret; stray mask dots (a mask cut by
    // Backspace) stand for nothing — the secret is being erased.
    let expand = |value: &str, old: Option<&str>| {
        value.replace(SECRET_MASK, old.unwrap_or("")).replace('•', "")
    };
    let masked = rewrite_url_secrets(
        url,
        |pass| {
            if pass.is_empty() || pass == SECRET_MASK {
                return Some(pass.to_string());
            }
            let secret = expand(pass, prev.password.as_deref());
            let shown = if secret.is_empty() { String::new() } else { SECRET_MASK.to_string() };
            found.password = Some(secret);
            Some(shown)
        },
        |key, value| {
            if value.is_empty() || value == SECRET_MASK {
                return Some(value.to_string());
            }
            let old = prev
                .params
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v.as_str());
            let secret = expand(value, old);
            let shown = if secret.is_empty() { String::new() } else { SECRET_MASK.to_string() };
            found.params.push((key.to_string(), secret));
            Some(shown)
        },
    );
    (masked, found)
}

/// Put the secrets back where the masked URL still shows the mask. A mask
/// with nothing behind it is dropped rather than sent as a password.
pub fn unmask_url_secrets(masked: &str, secrets: &UrlSecrets) -> String {
    rewrite_url_secrets(
        masked,
        |pass| {
            if pass == SECRET_MASK {
                secrets.password.clone()
            } else {
                Some(pass.to_string())
            }
        },
        |key, value| {
            if value == SECRET_MASK {
                secrets
                    .params
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(key))
                    .map(|(_, v)| v.clone())
            } else {
                Some(value.to_string())
            }
        },
    )
}

/// The URL without its secrets (kept on disk next to the keyring copy).
pub fn strip_url_secrets(url: &str) -> String {
    rewrite_url_secrets(url, |_| None, |_, _| None)
}

pub fn parse_db_url(url: &str) -> Option<UrlParts> {
    let rest = url.split_once("://")?.1;
    let (authority, path) = match rest.find(['/', '?']) {
        Some(ix) => (&rest[..ix], &rest[ix..]),
        None => (rest, ""),
    };
    let (user_part, host_part) = match authority.rsplit_once('@') {
        Some((u, h)) => (u, h),
        None => ("", authority),
    };
    let user = user_part.split_once(':').map(|(u, _)| u).unwrap_or(user_part);
    let (host, port) = if let Some(close) = host_part.find(']') {
        // IPv6 literal: the port, if any, follows the closing bracket.
        let (h, tail) = host_part.split_at(close + 1);
        (h, tail.strip_prefix(':').and_then(|s| s.parse().ok()).unwrap_or(0))
    } else {
        match host_part.rsplit_once(':') {
            Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
                (h, p.parse().unwrap_or(0))
            }
            Some((h, "")) => (h, 0),
            _ => (host_part, 0),
        }
    };
    let database = path
        .trim_start_matches('/')
        .split(['?', '#'])
        .next()
        .unwrap_or_default();
    Some(UrlParts {
        user: user.to_string(),
        host: host.to_string(),
        port,
        database: database.to_string(),
    })
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Connection,
    Schema,
    Table,
    View,
    Function,
    Procedure,
}

impl NodeKind {
    /// The `DROP <keyword>` for objects the tree's context menu can drop;
    /// `None` for everything else (routines stay out of reach).
    pub fn drop_keyword(self) -> Option<&'static str> {
        match self {
            NodeKind::Table => Some("TABLE"),
            NodeKind::View => Some("VIEW"),
            _ => None,
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnKind {
    Int,
    Float,
    Text,
    Json,
    Bool,
    Date,
    Uuid,
    Binary,
}

#[derive(Debug, Clone)]
pub struct ColumnMeta {
    pub name: String,
    /// Dialect type label, e.g. "varchar(255)", "numeric(10,2)", "INTEGER".
    pub type_: String,
    pub nullable: bool,
    pub primary_key: bool,
    /// Auto-increment / identity / serial: generated by the database on
    /// insert — the editor leaves it empty and omits it from INSERTs.
    pub auto_increment: bool,
    /// The column has a DEFAULT (or is identity): empty input on insert
    /// falls back to it instead of being reported as required.
    pub has_default: bool,
    pub kind: ColumnKind,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct TableMeta {
    pub name: String,
    pub schema: String,
    pub kind: NodeKind,
    pub columns: Vec<ColumnMeta>,
    /// total rows (mock)
    pub row_count: u64,
}

/// A cell value in a row. Rows are ordered by their table's columns.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    /// Raw binary (BLOB / BYTEA); rendered as a truncated hex preview.
    Bytes(Vec<u8>),
}

impl Value {
    /// The raw string form (as `String(v)` in the web version).
    pub fn display(&self) -> String {
        match self {
            Value::Null => "null".into(),
            Value::Int(v) => v.to_string(),
            Value::Float(v) => format!("{v:.2}"),
            Value::Bool(v) => v.to_string(),
            Value::Str(s) => s.clone(),
            Value::Bytes(b) => {
                let head: String = b.iter().take(32).map(|x| format!("{x:02x}")).collect();
                if b.len() > 32 {
                    format!("0x{head}… ({} bytes)", b.len())
                } else {
                    format!("0x{head}")
                }
            }
        }
    }

    /// The editable text form for the simplified editor: unlike
    /// [`Self::display`], floats keep full precision and NULL is empty.
    pub fn edit_string(&self) -> String {
        match self {
            Value::Null => String::new(),
            Value::Float(v) => format!("{v}"),
            other => other.display(),
        }
    }
}

pub type Row = Vec<Value>;

#[derive(Debug, Clone)]
pub struct SchemaMeta {
    pub name: String,
    pub tables: Vec<Arc<TableMeta>>,
    pub views: Vec<Arc<TableMeta>>,
    pub functions: Vec<Arc<TableMeta>>,
}

/// One page of fetched rows; the session reports how long the query took.
#[allow(dead_code)]
pub struct Page {
    pub rows: Vec<Row>,
    pub total: u64,
    /// `false` when `total` is a planner/statistics estimate (big tables:
    /// an exact `COUNT(*)` would scan them) — the grid shows `~total` and
    /// pages on while pages come back full.
    pub exact: bool,
    pub truncated: bool,
    pub elapsed_ms: u32,
    /// Set when the driver discovered (or widened) the result's columns
    /// while fetching — schemaless sources (MongoDB) whose tree carries no
    /// columns until a collection is opened. Rows are ordered by these.
    pub columns: Option<Vec<ColumnMeta>>,
    /// Document stores: each row's full document (parallel to `rows`) —
    /// nested fields and keys missing from `columns` included. Drives the
    /// grid's JSON view, the document tree and the whole-document editor.
    pub documents: Option<Vec<DocNode>>,
}

/// One value of a document (MongoDB), already rendered for display:
/// leaves carry their mongosh literal, which [`format_document`] joins
/// into text the driver parses back (the document editor round trip).
#[derive(Debug, Clone, PartialEq)]
pub enum DocNode {
    /// A leaf as a mongosh literal: `"text"`, `42`, `NumberLong(7)`,
    /// `ObjectId("…")`, `ISODate("…")`, … `kind` picks the color;
    /// `None` is `null`.
    Scalar {
        text: String,
        kind: Option<ColumnKind>,
    },
    Object(Vec<(String, DocNode)>),
    Array(Vec<DocNode>),
}

impl DocNode {
    /// Collapsed label of a container: `{ 3 fields }`, `[ 5 items ]`.
    pub fn summary(&self) -> String {
        let plural = |n: usize, one: &str, many: &str| {
            format!("{n} {}", if n == 1 { one } else { many })
        };
        match self {
            DocNode::Scalar { text, .. } => text.clone(),
            DocNode::Object(f) => format!("{{ {} }}", plural(f.len(), "field", "fields")),
            DocNode::Array(a) => format!("[ {} ]", plural(a.len(), "item", "items")),
        }
    }

    /// The value of a top-level field.
    pub fn field(&self, name: &str) -> Option<&DocNode> {
        match self {
            DocNode::Object(f) => f.iter().find(|(k, _)| k == name).map(|(_, v)| v),
            _ => None,
        }
    }

    /// This document without one top-level field (Duplicate drops `_id`).
    pub fn without(&self, name: &str) -> DocNode {
        match self {
            DocNode::Object(f) => {
                DocNode::Object(f.iter().filter(|(k, _)| k != name).cloned().collect())
            }
            other => other.clone(),
        }
    }
}

/// A document as indented mongosh text (2 spaces; short scalar arrays
/// inline). Keys are quoted only when they are not plain identifiers.
pub fn format_document(node: &DocNode) -> String {
    fn key(k: &str) -> String {
        let plain = k
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
            && k.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$');
        if plain {
            k.to_string()
        } else {
            serde_json::to_string(k).unwrap_or_else(|_| format!("\"{k}\""))
        }
    }
    fn go(n: &DocNode, depth: usize, out: &mut String) {
        let pad = "  ".repeat(depth + 1);
        let close = "  ".repeat(depth);
        match n {
            DocNode::Scalar { text, .. } => out.push_str(text),
            DocNode::Object(f) if f.is_empty() => out.push_str("{}"),
            DocNode::Array(a) if a.is_empty() => out.push_str("[]"),
            DocNode::Array(a)
                if a.iter().all(|x| matches!(x, DocNode::Scalar { .. }))
                    && a.iter().map(|x| x.summary().len() + 2).sum::<usize>() <= 60 =>
            {
                let items: Vec<String> = a.iter().map(DocNode::summary).collect();
                out.push('[');
                out.push_str(&items.join(", "));
                out.push(']');
            }
            DocNode::Object(f) => {
                out.push_str("{\n");
                for (i, (k, v)) in f.iter().enumerate() {
                    out.push_str(&pad);
                    out.push_str(&key(k));
                    out.push_str(": ");
                    go(v, depth + 1, out);
                    out.push_str(if i + 1 < f.len() { ",\n" } else { "\n" });
                }
                out.push_str(&close);
                out.push('}');
            }
            DocNode::Array(a) => {
                out.push_str("[\n");
                for (i, v) in a.iter().enumerate() {
                    out.push_str(&pad);
                    go(v, depth + 1, out);
                    out.push_str(if i + 1 < a.len() { ",\n" } else { "\n" });
                }
                out.push_str(&close);
                out.push(']');
            }
        }
    }
    let mut out = String::new();
    go(node, 0, &mut out);
    out
}

/// Tables at least this big (by the statistics estimate) get no exact
/// `COUNT(*)` on page loads.
#[cfg_attr(not(any(feature = "postgres", feature = "mysql", feature = "sqlite")), allow(dead_code))]
pub const ESTIMATE_THRESHOLD: u64 = 100_000;

/// The page's `(total, exact)` when it can be had without `COUNT(*)`:
/// a short page ends the table (exact), and a statistics estimate of a
/// big table is good enough (approximate — but never below what the
/// grid already knows exists, so "next page" stays enabled). `None`
/// means: run the exact count.
#[cfg_attr(not(any(feature = "postgres", feature = "mysql", feature = "sqlite")), allow(dead_code))]
pub fn total_without_count(offset: u64, limit: u64, fetched: usize, estimate: Option<i64>) -> Option<(u64, bool)> {
    let fetched = fetched as u64;
    if fetched < limit && (fetched > 0 || offset == 0) {
        return Some((offset + fetched, true));
    }
    match estimate {
        Some(e) if e >= ESTIMATE_THRESHOLD as i64 => Some(((e as u64).max(offset + fetched + 1), false)),
        _ => None,
    }
}

/// `24,812`, or `~24,812` for an estimate.
pub fn total_label(total: u64, exact: bool) -> String {
    if exact {
        group_digits(total)
    } else {
        format!("~{}", group_digits(total))
    }
}

/// Result of an arbitrary SQL statement (Stage 5): either a result set
/// (`columns` + `rows`) or a mutation report (`rows_affected` > 0).
pub struct QueryPage {
    /// Best-effort column metadata of the result set; empty for mutations.
    pub columns: Vec<ColumnMeta>,
    pub rows: Vec<Row>,
    /// Rows touched by a mutation (INSERT/UPDATE/DELETE/DDL reports 0).
    pub rows_affected: u64,
    pub truncated: bool,
    pub elapsed_ms: u32,
}

impl QueryPage {
    /// True when the statement returned a result set.
    #[allow(dead_code)]
    pub fn is_result_set(&self) -> bool {
        !self.columns.is_empty() || !self.rows.is_empty()
    }
}

/// One typed cell for the write path (simplified editor): the column
/// name, its kind (typed NULL binding + validation) and the new value.
#[derive(Debug, Clone)]
pub struct CellChange {
    pub column: String,
    pub kind: ColumnKind,
    pub value: Value,
}

impl CellChange {
    pub fn new(column: impl Into<String>, kind: ColumnKind, value: Value) -> Self {
        Self {
            column: column.into(),
            kind,
            value,
        }
    }
}

// ---------------- grid filter + sort ----------------

/// Comparison of one grid filter condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    /// Case-insensitive substring (`ILIKE '%v%'` / `$regex`).
    Contains,
    IsNull,
    NotNull,
}

impl FilterOp {
    pub const ALL: [FilterOp; 9] = [
        FilterOp::Eq,
        FilterOp::Ne,
        FilterOp::Lt,
        FilterOp::Le,
        FilterOp::Gt,
        FilterOp::Ge,
        FilterOp::Contains,
        FilterOp::IsNull,
        FilterOp::NotNull,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FilterOp::Eq => "=",
            FilterOp::Ne => "≠",
            FilterOp::Lt => "<",
            FilterOp::Le => "≤",
            FilterOp::Gt => ">",
            FilterOp::Ge => "≥",
            FilterOp::Contains => "contains",
            FilterOp::IsNull => "is null",
            FilterOp::NotNull => "is not null",
        }
    }

    pub fn takes_value(self) -> bool {
        !matches!(self, FilterOp::IsNull | FilterOp::NotNull)
    }

    pub(crate) fn sql(self) -> &'static str {
        match self {
            FilterOp::Eq => "=",
            FilterOp::Ne => "<>",
            FilterOp::Lt => "<",
            FilterOp::Le => "<=",
            FilterOp::Gt => ">",
            FilterOp::Ge => ">=",
            FilterOp::Contains => "LIKE",
            FilterOp::IsNull => "IS NULL",
            FilterOp::NotNull => "IS NOT NULL",
        }
    }
}

/// One `column op value` condition of the records grid. The column comes
/// from the grid's own (introspected) column list; the value is typed by
/// the column (`parse_filter_value`) and always bound as a parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct Filter {
    pub column: String,
    pub kind: ColumnKind,
    /// The column's dialect type label (PostgreSQL casts text values to it).
    pub type_: String,
    pub op: FilterOp,
    /// Ignored for `IsNull` / `NotNull`; a `Str` for `Contains`.
    pub value: Value,
}

impl Filter {
    /// In-memory evaluation (the mock driver).
    pub fn matches(&self, v: &Value) -> bool {
        match self.op {
            FilterOp::IsNull => matches!(v, Value::Null),
            FilterOp::NotNull => !matches!(v, Value::Null),
            FilterOp::Contains => {
                !matches!(v, Value::Null)
                    && v.display().to_lowercase().contains(&self.value.display().to_lowercase())
            }
            _ if matches!(v, Value::Null) => false,
            op => {
                let ord = cmp_values(v, &self.value);
                match op {
                    FilterOp::Eq => ord.is_eq(),
                    FilterOp::Ne => ord.is_ne(),
                    FilterOp::Lt => ord.is_lt(),
                    FilterOp::Le => ord.is_le(),
                    FilterOp::Gt => ord.is_gt(),
                    _ => ord.is_ge(),
                }
            }
        }
    }
}

/// Typed filter value for a column: like the editor's `parse_cell`, but
/// `Contains` always takes text and empty input is an error.
pub fn parse_filter_value(c: &ColumnMeta, op: FilterOp, raw: &str) -> Result<Value, String> {
    if !op.takes_value() {
        return Ok(Value::Null);
    }
    if raw.trim().is_empty() {
        return Err(format!("{}: enter a value", c.name));
    }
    if op == FilterOp::Contains {
        return Ok(Value::Str(raw.trim().to_string()));
    }
    let mut c = c.clone();
    c.nullable = false;
    parse_cell(&c, raw)
}

/// Total order for in-memory sorting/filtering: NULL first, numbers by
/// value, everything else by its display text.
pub fn cmp_values(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let num = |v: &Value| match v {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    };
    match (a, b) {
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Less,
        (_, Value::Null) => Ordering::Greater,
        _ => match (num(a), num(b)) {
            (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
            _ => a.display().cmp(&b.display()),
        },
    }
}

/// What the records grid asks for besides the page window: AND-ed
/// conditions and an optional sort column (`true` = descending).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RowQuery {
    pub filters: Vec<Filter>,
    pub sort: Option<(String, bool)>,
}

#[cfg_attr(not(any(feature = "postgres", feature = "mysql", feature = "sqlite")), allow(dead_code))]
impl RowQuery {
    pub fn is_filtered(&self) -> bool {
        !self.filters.is_empty()
    }
}

/// The SQL dialects the grid's WHERE / ORDER BY builder speaks.
#[cfg_attr(not(any(feature = "postgres", feature = "mysql", feature = "sqlite")), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqlDialect {
    Postgres,
    MySql,
    Sqlite,
}

/// ` WHERE …` / ` ORDER BY …` fragments plus the cells to bind, in order.
#[derive(Debug, Default)]
pub struct SqlClauses {
    pub where_: String,
    pub order: String,
    pub binds: Vec<CellChange>,
}

#[cfg_attr(not(any(feature = "postgres", feature = "mysql", feature = "sqlite")), allow(dead_code))]
impl SqlDialect {
    pub fn quote(self, ident: &str) -> String {
        match self {
            SqlDialect::MySql => format!("`{}`", ident.replace('`', "``")),
            _ => format!("\"{}\"", ident.replace('"', "\"\"")),
        }
    }

    /// Placeholder for the `n`-th (1-based) parameter.
    fn param(self, n: usize) -> String {
        match self {
            SqlDialect::Postgres => format!("${n}"),
            _ => "?".into(),
        }
    }

    /// Build the clauses; PostgreSQL parameters start at `$first`.
    pub fn clauses(self, q: &RowQuery, first: usize) -> SqlClauses {
        let mut out = SqlClauses::default();
        let mut conds = Vec::new();
        for f in &q.filters {
            let col = self.quote(&f.column);
            if !f.op.takes_value() {
                conds.push(format!("{col} {}", f.op.sql()));
                continue;
            }
            let mut p = self.param(first + out.binds.len());
            if f.op == FilterOp::Contains {
                let like = match self {
                    SqlDialect::Postgres => format!("{col}::text ILIKE {p}"),
                    SqlDialect::MySql => format!("CAST({col} AS CHAR) LIKE {p}"),
                    SqlDialect::Sqlite => format!("CAST({col} AS TEXT) LIKE {p}"),
                };
                conds.push(like);
                let pat = format!("%{}%", f.value.display().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
                out.binds.push(CellChange::new(&f.column, ColumnKind::Text, Value::Str(pat)));
                if self == SqlDialect::Sqlite {
                    conds.last_mut().unwrap().push_str(" ESCAPE '\\'");
                }
                continue;
            }
            // PostgreSQL is strict about `date = text`: cast text values
            // to the column's own (introspected) type.
            if self == SqlDialect::Postgres
                && matches!(f.value, Value::Str(_))
                && !matches!(f.kind, ColumnKind::Text)
                && is_plain_type(&f.type_)
            {
                p = format!("CAST({p} AS {})", f.type_);
            }
            conds.push(format!("{col} {} {p}", f.op.sql()));
            out.binds.push(CellChange::new(&f.column, f.kind, f.value.clone()));
        }
        if !conds.is_empty() {
            out.where_ = format!(" WHERE {}", conds.join(" AND "));
        }
        if let Some((col, desc)) = &q.sort {
            out.order = format!(" ORDER BY {} {}", self.quote(col), if *desc { "DESC" } else { "ASC" });
        }
        out
    }
}

/// A type label safe to splice into `CAST(… AS <type>)`: introspected
/// labels like `timestamptz`, `numeric(10,2)`, `character varying`.
#[cfg_attr(not(any(feature = "postgres", feature = "mysql", feature = "sqlite")), allow(dead_code))]
fn is_plain_type(t: &str) -> bool {
    !t.is_empty()
        && t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '(' | ')' | ','))
}

/// One RFC 4180 CSV line: NULL is an empty field, floats keep full
/// precision, fields with `,` `"` or line breaks are quoted.
pub fn csv_line<'a>(cells: impl IntoIterator<Item = Option<&'a Value>>) -> String {
    cells
        .into_iter()
        .map(|v| {
            let s = v.map(Value::edit_string).unwrap_or_default();
            if s.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", s.replace('"', "\"\""))
            } else {
                s
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// The statement's first keyword, lowercased — leading whitespace, `(`
/// and SQL comments (`-- …`, `/* … */`) skipped. Empty when there is none.
pub fn first_keyword(sql: &str) -> String {
    let mut rest = sql;
    loop {
        rest = rest.trim_start_matches(|c: char| c == '(' || c.is_whitespace());
        if let Some(r) = rest.strip_prefix("--") {
            rest = r.split_once('\n').map_or("", |(_, tail)| tail);
        } else if let Some(r) = rest.strip_prefix("/*") {
            rest = r.split_once("*/").map_or("", |(_, tail)| tail);
        } else {
            break;
        }
    }
    rest.chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase()
}

/// Statement sniff for the query editor: row-returning statements go
/// through the fetch path (result rows), everything else through the
/// execute path (rows affected). Row-returning = a reading first keyword,
/// or a DML statement with a `RETURNING` clause. Multi-statement strings
/// are not supported by design — one editor run is one statement.
/// What a statement does to an explicit transaction.
#[cfg_attr(not(any(feature = "postgres", feature = "mysql")), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxControl {
    /// `BEGIN …`, `START TRANSACTION …`.
    Begin,
    /// `COMMIT`, `END`, `ABORT`, `ROLLBACK` — not `ROLLBACK TO [SAVEPOINT]`.
    End,
    Other,
}

/// [`TxControl`] of one statement, by its leading keywords. The drivers
/// use it to roll back a transaction a block opened and left open, before
/// the pooled connection goes back to the pool.
#[cfg_attr(not(any(feature = "postgres", feature = "mysql")), allow(dead_code))]
pub fn tx_control(stmt: &str) -> TxControl {
    let kw = first_keyword(stmt);
    let lower = stmt.to_ascii_lowercase();
    let next: String = lower
        .find(kw.as_str())
        .map(|i| &lower[i + kw.len()..])
        .unwrap_or("")
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    match kw.as_str() {
        "begin" => TxControl::Begin,
        "start" if next == "transaction" => TxControl::Begin,
        "commit" | "end" | "abort" => TxControl::End,
        "rollback" if next != "to" => TxControl::End,
        _ => TxControl::Other,
    }
}

pub fn is_select_like(sql: &str) -> bool {
    match first_keyword(sql).as_str() {
        "select" | "with" | "show" | "explain" | "table" | "values" | "pragma" | "describe"
        | "desc" => true,
        "insert" | "update" | "delete" | "replace" => sql
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|w| w.eq_ignore_ascii_case("returning")),
        _ => false,
    }
}

/// Byte ranges of the statements in a script, split on `;` outside quotes
/// ('…', "…", `…`) and `--` / `//` / `/* */` comments. Each range is
/// trimmed of surrounding whitespace and excludes its `;`; empty pieces
/// are dropped. (`//` covers mongosh scripts; in SQL it never appears
/// outside a string.) A CQL batch (`BEGIN [UNLOGGED | COUNTER] BATCH …
/// APPLY BATCH`) is one statement despite the `;` inside it.
pub fn statement_ranges(sql: &str) -> Vec<std::ops::Range<usize>> {
    merge_cql_batches(sql, split_on_semicolons(sql))
}

/// The first `n` words of a statement, lowercased.
fn leading_words(stmt: &str, n: usize) -> Vec<String> {
    stmt.split_whitespace().take(n).map(str::to_ascii_lowercase).collect()
}

/// Joins the pieces from `BEGIN … BATCH` through `APPLY BATCH`. A
/// `BEGIN` with no `APPLY BATCH` after it (an SQL transaction) stays apart.
fn merge_cql_batches(sql: &str, ranges: Vec<std::ops::Range<usize>>) -> Vec<std::ops::Range<usize>> {
    let opens = |r: &std::ops::Range<usize>| {
        let w = leading_words(&sql[r.clone()], 3);
        let word = |i: usize, s: &[&str]| w.get(i).is_some_and(|x| s.contains(&x.as_str()));
        word(0, &["begin"])
            && (word(1, &["batch"]) || (word(1, &["unlogged", "logged", "counter"]) && word(2, &["batch"])))
    };
    let closes = |r: &std::ops::Range<usize>| leading_words(&sql[r.clone()], 2) == ["apply", "batch"];
    let mut out = Vec::with_capacity(ranges.len());
    let mut i = 0;
    while i < ranges.len() {
        if opens(&ranges[i])
            && let Some(end) = ranges[i..].iter().position(closes)
        {
            out.push(ranges[i].start..ranges[i + end].end);
            i += end + 1;
        } else {
            out.push(ranges[i].clone());
            i += 1;
        }
    }
    out
}

fn split_on_semicolons(sql: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut push = |start: usize, end: usize| {
        let piece = &sql[start..end];
        let lead = piece.len() - piece.trim_start().len();
        let trail = piece.len() - piece.trim_end().len();
        if lead < piece.len() {
            out.push(start + lead..end - trail);
        }
    };
    let bytes = sql.as_bytes();
    let mut start = 0;
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                b'\'' | b'"' | b'`' => quote = Some(c),
                // PostgreSQL dollar quoting (`$$ … $$`, `$fn$ … $fn$`):
                // function bodies are full of `;`. Not `$1` (a parameter)
                // and not `a$b` (`$` inside an identifier).
                b'$' if !i.checked_sub(1).is_some_and(|p| {
                    bytes[p].is_ascii_alphanumeric() || bytes[p] == b'_' || bytes[p] == b'$'
                }) =>
                {
                    let tag_end = bytes[i + 1..]
                        .iter()
                        .position(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
                        .map(|n| i + 1 + n);
                    if let Some(t) = tag_end.filter(|&t| {
                        bytes[t] == b'$' && !bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
                    }) {
                        let tag = &sql[i..=t];
                        i = sql[t + 1..]
                            .find(tag)
                            .map_or(bytes.len(), |n| t + 1 + n + tag.len() - 1);
                    }
                }
                b'-' | b'/' if bytes.get(i + 1) == Some(&c) => {
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                }
                b'/' if bytes.get(i + 1) == Some(&b'*') => {
                    i += 2;
                    while i < bytes.len() && !(bytes[i] == b'/' && bytes[i - 1] == b'*') {
                        i += 1;
                    }
                }
                b';' => {
                    push(start, i);
                    start = i + 1;
                }
                _ => {}
            },
        }
        i += 1;
    }
    push(start, sql.len());
    out
}

/// What the SQL editor runs: the selection when there is one, else the
/// statement under the cursor (the cursor may sit right after its `;`, or
/// in the whitespace after it), else the whole text. Returns the range in
/// `sql` to execute; `None` when there is nothing to run.
pub fn statement_at(sql: &str, selection: std::ops::Range<usize>) -> Option<std::ops::Range<usize>> {
    if selection.start < selection.end {
        let piece = &sql[selection.clone()];
        let lead = piece.len() - piece.trim_start().len();
        let trail = piece.len() - piece.trim_end().len();
        return (lead < piece.len()).then(|| selection.start + lead..selection.end - trail);
    }
    let ranges = statement_ranges(sql);
    let cursor = selection.start;
    // The statement containing the cursor, or ending right before it
    // (`SELECT 1;|`); else the nearest statement before the cursor; else
    // the first one after it.
    ranges
        .iter()
        .find(|r| r.start <= cursor && cursor <= r.end)
        .or_else(|| {
            ranges.iter().rev().find(|r| {
                r.end <= cursor && sql[r.end..cursor].trim_start_matches(';').trim().is_empty()
            })
        })
        .or_else(|| ranges.iter().rev().find(|r| r.end <= cursor))
        .or_else(|| ranges.first())
        .cloned()
}

/// Statements after which the schema tree must reload: SQL DDL, and the
/// mongosh calls that create or drop collections/databases (an insert
/// into a missing collection creates it).
pub fn changes_schema(stmt: &str) -> bool {
    match first_keyword(stmt).as_str() {
        "create" | "drop" | "alter" | "rename" => true,
        "db" => [
            ".drop(",
            ".dropDatabase(",
            ".createCollection(",
            ".createView(",
            ".renameCollection(",
            ".insert",
        ]
        .iter()
        .any(|m| stmt.contains(m)),
        _ => false,
    }
}

/// Parse the simplified editor's input for one column into a typed
/// [`Value`]. Empty input becomes NULL (only when the column allows it);
/// numeric and boolean columns parse strictly; binary columns are not
/// editable (the editor keeps them read-only).
pub fn parse_cell(c: &ColumnMeta, raw: &str) -> Result<Value, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return if c.nullable {
            Ok(Value::Null)
        } else {
            Err(format!("{} is required", c.name))
        };
    }
    match c.kind {
        ColumnKind::Int => raw
            .parse::<i64>()
            .map(Value::Int)
            .map_err(|_| format!("{} expects an integer", c.name)),
        ColumnKind::Float => raw
            .parse::<f64>()
            .map(Value::Float)
            .map_err(|_| format!("{} expects a number", c.name)),
        ColumnKind::Bool => match raw.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Ok(Value::Bool(true)),
            "false" | "0" | "no" => Ok(Value::Bool(false)),
            _ => Err(format!("{} expects true/false", c.name)),
        },
        ColumnKind::Binary => Err(format!("{} (binary) is read-only", c.name)),
        _ => Ok(Value::Str(raw.to_string())),
    }
}

/// Result of a liveness probe.
#[allow(dead_code)]
pub struct Ping {
    pub status: ConnectionStatus,
    pub latency_ms: u32,
}

/// Identifies a table/view/routine inside a connection.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct TableRef {
    pub schema: String,
    pub name: String,
    pub kind: NodeKind,
}

impl TableRef {
    pub fn of(meta: &TableMeta) -> Self {
        Self {
            schema: meta.schema.clone(),
            name: meta.name.clone(),
            kind: meta.kind,
        }
    }
}

/// A foreign-key edge between two tables of one schema — the input of the
/// schema diagram (relationships view).
#[derive(Debug, Clone)]
pub struct Relation {
    /// The table that declares the foreign key.
    pub from_table: String,
    pub from_column: String,
    /// The referenced (usually primary-key) table.
    pub to_table: String,
    pub to_column: String,
}

/// Result metadata status line: `N rows fetched in X ms`.
pub fn status_line(elapsed_ms: u32, row_count: usize, total: u64, exact: bool) -> String {
    let plural = if row_count == 1 { "" } else { "s" };
    if total > row_count as u64 {
        format!(
            "{row_count} row{plural} fetched in {elapsed_ms} ms (truncated; {} total)",
            total_label(total, exact)
        )
    } else {
        format!("{row_count} row{plural} fetched in {elapsed_ms} ms")
    }
}

/// `Number.toLocaleString("en-US")` equivalent: 24812 -> "24,812".
pub fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    let bytes = s.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(*b as char);
    }
    out
}

#[cfg(test)]
mod url_secret_tests {
    use super::*;

    #[test]
    fn masks_password_and_credential_params_and_puts_them_back() {
        let url = "postgres://alice:s3cr%40t@db.io:5432/app?sslmode=require&sslpassword=k3y#x";
        let (masked, secrets) = mask_url_secrets(url, &UrlSecrets::default());
        assert_eq!(
            masked,
            format!("postgres://alice:{SECRET_MASK}@db.io:5432/app?sslmode=require&sslpassword={SECRET_MASK}#x")
        );
        assert_eq!(secrets.password.as_deref(), Some("s3cr%40t"));
        assert_eq!(unmask_url_secrets(&masked, &secrets), url);
        // Masking a masked URL finds nothing new.
        assert_eq!(mask_url_secrets(&masked, &secrets), (masked.clone(), UrlSecrets::default()));
    }

    #[test]
    fn edits_around_the_mask_keep_the_secret() {
        let (masked, secrets) = mask_url_secrets("mysql://root:pw@localhost/db", &UrlSecrets::default());
        let edited = masked.replace("localhost", "10.0.0.5:3307");
        assert_eq!(unmask_url_secrets(&edited, &secrets), "mysql://root:pw@10.0.0.5:3307/db");
        // A password typed over the mask wins; an orphan mask is dropped.
        let mut s = secrets.clone();
        let (masked, newer) = mask_url_secrets(&edited.replace(SECRET_MASK, "new"), &s);
        s.merge(newer);
        assert_eq!(unmask_url_secrets(&masked, &s), "mysql://root:new@10.0.0.5:3307/db");
        assert_eq!(unmask_url_secrets(&masked, &UrlSecrets::default()), "mysql://root@10.0.0.5:3307/db");
    }

    /// Typing a secret parameter char by char: the first char is masked at
    /// once, every next one lands after the mask and extends the secret.
    #[test]
    fn typing_after_the_mask_extends_the_secret() {
        let mut secrets = UrlSecrets::default();
        let mut field = String::new();
        for ch in "h/?token=k3y".chars() {
            field.push(ch);
            let (masked, found) = mask_url_secrets(&format!("x://{field}"), &secrets);
            secrets.merge(found);
            field = masked["x://".len()..].to_string();
        }
        assert_eq!(field, format!("h/?token={SECRET_MASK}"));
        assert_eq!(unmask_url_secrets(&format!("x://{field}"), &secrets), "x://h/?token=k3y");
        // Backspace into the mask erases the secret instead of keeping dots.
        let cut = format!("x://h/?token={}", &SECRET_MASK[..SECRET_MASK.len() - '•'.len_utf8()]);
        let (masked, found) = mask_url_secrets(&cut, &secrets);
        secrets.merge(found);
        assert_eq!(masked, "x://h/?token=");
        assert_eq!(unmask_url_secrets(&masked, &secrets), "x://h/?token=");
    }

    #[test]
    fn urls_without_secrets_are_untouched() {
        for url in ["sqlite:///tmp/a.db", "clickhouse://default@h:8123/?secure=true", "not a url", "redis://h:6379"] {
            assert_eq!(mask_url_secrets(url, &UrlSecrets::default()), (url.to_string(), UrlSecrets::default()));
            assert_eq!(strip_url_secrets(url), url);
        }
        assert_eq!(strip_url_secrets("https://u:p@h/?password=x&db=a"), "https://u@h/?db=a");
        assert_eq!(strip_url_secrets("https://h/?token=x"), "https://h/");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ALL` lists every variant once, each maps to an engine whose base
    /// type is itself, and the wizard data (port, URL example) is set.
    #[test]
    fn every_db_type_is_listed_once_with_its_engine() {
        let all = DbType::ALL;
        for (i, t) in all.iter().enumerate() {
            assert!(!all[i + 1..].contains(t), "{t:?} listed twice");
            assert_eq!(t.base().engine(), t.engine(), "{t:?}");
            assert_eq!(t.base().base(), t.base(), "{t:?}");
            assert!(t.url_example().contains("://"), "{t:?}");
            assert!(t.brand_icon().starts_with("brand/"), "{t:?}");
        }
        assert_eq!(DbType::CockroachDb.engine(), Engine::Postgres);
        assert_eq!(DbType::TiDb.base(), DbType::MySql);
        assert_eq!(DbType::DocumentDb.engine(), Engine::Mongo);
        assert_eq!(DbType::CockroachDb.default_port(), 26257);
        assert_eq!(DbType::Neon.default_port(), 5432);
        assert_eq!(DbType::FerretDb.default_port(), 27017);
    }

    #[test]
    fn statements_split_outside_quotes_and_comments() {
        let sql = "SELECT ';' FROM t; -- a;b\nSELECT 2 /* ; */ ;\n\n  db.c.find() // x;y\n";
        let pieces: Vec<&str> = statement_ranges(sql).into_iter().map(|r| &sql[r]).collect();
        assert_eq!(pieces, ["SELECT ';' FROM t", "-- a;b\nSELECT 2 /* ; */", "db.c.find() // x;y"]);
        assert!(statement_ranges(" ; ;\n").is_empty());
    }

    #[test]
    fn a_cql_batch_is_one_statement() {
        let cql = "BEGIN UNLOGGED BATCH\nINSERT INTO t (a) VALUES (';');\nINSERT INTO t (a) VALUES (2);\nAPPLY BATCH;\nSELECT 1;";
        let pieces: Vec<&str> = statement_ranges(cql).into_iter().map(|r| &cql[r]).collect();
        assert_eq!(pieces.len(), 2);
        assert!(pieces[0].starts_with("BEGIN UNLOGGED BATCH") && pieces[0].ends_with("APPLY BATCH"));
        let cursor = cql.find("APPLY").unwrap();
        assert_eq!(statement_at(cql, cursor..cursor).map(|r| r.start), Some(0));
        assert_eq!(statement_ranges("BEGIN; SELECT 1;").len(), 2);
    }

    #[test]
    fn dollar_quoted_bodies_are_one_statement() {
        let sql = "CREATE FUNCTION f() RETURNS int AS $$ BEGIN RETURN 1; END; $$ LANGUAGE plpgsql;\n\
                   DO $body$ BEGIN PERFORM 1; END $body$;\n\
                   SELECT $1, a$b FROM t WHERE x = 'it''s; fine'";
        let pieces: Vec<&str> = statement_ranges(sql).into_iter().map(|r| &sql[r]).collect();
        assert_eq!(pieces.len(), 3, "{pieces:?}");
        assert!(pieces[0].ends_with("LANGUAGE plpgsql"));
        assert_eq!(pieces[1], "DO $body$ BEGIN PERFORM 1; END $body$");
        // An unterminated dollar quote swallows the rest, like the server.
        assert_eq!(statement_ranges("SELECT $$a; b").len(), 1);
    }

    #[test]
    fn transaction_control_keywords() {
        use TxControl::*;
        for (sql, want) in [
            ("BEGIN", Begin),
            ("begin transaction isolation level serializable", Begin),
            ("START TRANSACTION READ ONLY", Begin),
            ("-- note\nCOMMIT", End),
            ("END", End),
            ("ROLLBACK", End),
            ("rollback work", End),
            ("ROLLBACK TO SAVEPOINT s1", Other),
            ("SAVEPOINT s1", Other),
            ("START REPLICA", Other),
            ("SELECT 'begin'", Other),
        ] {
            assert_eq!(tx_control(sql), want, "{sql}");
        }
    }

    #[test]
    fn the_editor_runs_the_statement_under_the_cursor() {
        let sql = "SELECT 1;\nSELECT 2;\n\nSELECT 3";
        let at = |c: usize| statement_at(sql, c..c).map(|r| &sql[r]);
        assert_eq!(at(3), Some("SELECT 1"));
        assert_eq!(at(9), Some("SELECT 1")); // right after `;`
        assert_eq!(at(10), Some("SELECT 2")); // start of the next line
        assert_eq!(at(20), Some("SELECT 2")); // the blank line after it
        assert_eq!(at(sql.len()), Some("SELECT 3"));
        // A selection wins (trimmed).
        assert_eq!(statement_at(sql, 0..12).map(|r| &sql[r]), Some("SELECT 1;\nSE"));
        assert_eq!(statement_at("  \n", 1..1), None);
        assert_eq!(statement_at("\n\nSELECT 9", 0..0).map(|r| r.start), Some(2));
    }

    fn flt(column: &str, kind: ColumnKind, type_: &str, op: FilterOp, value: Value) -> Filter {
        Filter { column: column.into(), kind, type_: type_.into(), op, value }
    }

    #[test]
    fn grid_query_builds_parameterized_sql() {
        let q = RowQuery {
            filters: vec![
                flt("age", ColumnKind::Int, "int4", FilterOp::Ge, Value::Int(18)),
                flt("na\"me", ColumnKind::Text, "text", FilterOp::Contains, Value::Str("50%".into())),
                flt("created", ColumnKind::Date, "timestamptz", FilterOp::Lt, Value::Str("2024-01-01".into())),
                flt("deleted_at", ColumnKind::Date, "timestamptz", FilterOp::IsNull, Value::Null),
            ],
            sort: Some(("age".into(), true)),
        };
        let pg = SqlDialect::Postgres.clauses(&q, 3);
        assert_eq!(
            pg.where_,
            " WHERE \"age\" >= $3 AND \"na\"\"me\"::text ILIKE $4 AND \"created\" < CAST($5 AS timestamptz) AND \"deleted_at\" IS NULL"
        );
        assert_eq!(pg.order, " ORDER BY \"age\" DESC");
        assert_eq!(pg.binds.len(), 3);
        // The user's text never reaches the SQL; `%` in it is escaped.
        assert_eq!(pg.binds[1].value, Value::Str("%50\\%%".into()));
        let my = SqlDialect::MySql.clauses(&q, 1);
        assert!(my.where_.starts_with(" WHERE `age` >= ? AND CAST(`na\"me` AS CHAR) LIKE ?"));
        let lite = SqlDialect::Sqlite.clauses(&q, 1);
        assert!(lite.where_.contains("LIKE ? ESCAPE '\\'"));
        assert!(SqlDialect::Sqlite.clauses(&RowQuery::default(), 1).where_.is_empty());
    }

    #[test]
    fn filters_match_in_memory_and_parse_typed() {
        let f = flt("n", ColumnKind::Int, "int", FilterOp::Gt, Value::Int(5));
        assert!(f.matches(&Value::Int(7)) && !f.matches(&Value::Int(5)) && !f.matches(&Value::Null));
        let c = flt("s", ColumnKind::Text, "text", FilterOp::Contains, Value::Str("ALI".into()));
        assert!(c.matches(&Value::Str("Alice".into())));
        let col = ColumnMeta {
            name: "n".into(),
            type_: "int".into(),
            nullable: true,
            primary_key: false,
            auto_increment: false,
            has_default: false,
            kind: ColumnKind::Int,
        };
        assert_eq!(parse_filter_value(&col, FilterOp::Eq, "42"), Ok(Value::Int(42)));
        assert!(parse_filter_value(&col, FilterOp::Eq, "x").is_err());
        assert!(parse_filter_value(&col, FilterOp::Eq, " ").is_err());
        assert_eq!(parse_filter_value(&col, FilterOp::Contains, "4"), Ok(Value::Str("4".into())));
    }

    #[test]
    fn csv_lines_quote_and_blank_nulls() {
        let row = [Value::Int(1), Value::Null, Value::Str("a,\"b\"".into()), Value::Float(0.125)];
        assert_eq!(csv_line(row.iter().map(Some)), "1,,\"a,\"\"b\"\"\",0.125");
        assert_eq!(csv_line([None, Some(&Value::Bool(true))]), ",true");
    }

    #[test]
    fn first_keyword_skips_comments_and_parens() {
        assert_eq!(first_keyword("  -- note\n/* x */ (SELECT 1)"), "select");
        assert_eq!(first_keyword("/* unterminated"), "");
    }

    #[test]
    fn select_like_sniff() {
        assert!(is_select_like("PRAGMA table_info(t)"));
        assert!(is_select_like("VALUES (1), (2)"));
        assert!(is_select_like("insert into t(a) values (1) RETURNING id"));
        assert!(!is_select_like("insert into t(returning_flag) values (1)"));
        assert!(!is_select_like("CREATE TABLE t (id int)"));
        assert!(!is_select_like("tablespace_thing"));
    }

    #[test]
    fn totals_without_count() {
        // Short first page: the whole table.
        assert_eq!(total_without_count(0, 50, 7, None), Some((7, true)));
        assert_eq!(total_without_count(0, 50, 0, None), Some((0, true)));
        // Short later page.
        assert_eq!(total_without_count(100, 50, 3, Some(10)), Some((103, true)));
        // Full page, small or unknown estimate: count it.
        assert_eq!(total_without_count(0, 50, 50, Some(500)), None);
        assert_eq!(total_without_count(0, 50, 50, Some(-1)), None);
        // Past the end: count.
        assert_eq!(total_without_count(100, 50, 0, Some(10)), None);
        // Big table: the estimate, never below the rows already seen.
        assert_eq!(total_without_count(0, 50, 50, Some(2_000_000)), Some((2_000_000, false)));
        assert_eq!(total_without_count(300_000, 50, 50, Some(200_000)), Some((300_051, false)));
        assert_eq!(total_label(1234, false), "~1,234");
    }

    #[test]
    fn documents_format_as_mongosh() {
        let s = |t: &str| DocNode::Scalar { text: t.into(), kind: Some(ColumnKind::Text) };
        let doc = DocNode::Object(vec![
            ("_id".into(), s("ObjectId(\"65a1b2c3d4e5f60718293a4b\")")),
            ("tags".into(), DocNode::Array(vec![s("\"a\""), s("\"b\"")])),
            ("my key".into(), DocNode::Object(vec![("n".into(), s("1"))])),
            ("empty".into(), DocNode::Object(vec![])),
        ]);
        assert_eq!(
            format_document(&doc),
            "{\n  _id: ObjectId(\"65a1b2c3d4e5f60718293a4b\"),\n  tags: [\"a\", \"b\"],\n  \
             \"my key\": {\n    n: 1\n  },\n  empty: {}\n}"
        );
        assert_eq!(doc.field("tags").unwrap().summary(), "[ 2 items ]");
        assert!(doc.without("_id").field("_id").is_none());
    }

    #[test]
    fn schema_change_sniff() {
        assert!(changes_schema("DROP TABLE t"));
        assert!(changes_schema("db.logs.insertOne({ a: 1 })"));
        assert!(changes_schema("db.createCollection('x')"));
        assert!(!changes_schema("db.logs.find({ dropped: true })"));
    }
}
