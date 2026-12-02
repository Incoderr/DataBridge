# AGENTS.md — DataBridge

Rules for AI agents changing this repo. Module-level behavior is documented
in each file's `//!` header — read the header of every file you touch
before editing it; this file holds only what you must not get wrong.

## Project

Desktop database explorer in Rust (edition 2024) on **GPUI** + **GPUI Kit**
(`gpui-component` 0.9). Package `databridge-gpui`, binary `databridge`.
Windows is the primary target (installer + self-update); macOS/Linux compile.

```
src/core/      driver-agnostic domain: model, DbSession, registry, runtime, mock,
               storage, completion, chart, ai, update  (no GPUI views, no driver crates)
src/drivers/   one DbSession impl per engine: postgres, mysql, sqlite (sqlx),
               mongo/ (own client), clickhouse (HTTP), ssh (tunnel wrapper), util
src/ui/        GPUI views; root entity DataBridge in app.rs
assets/        fonts (include_bytes!) and SVG icons
locales/app.yml  UI strings, en + ru
installer/     Inno Setup script (built by CI)
site/          Astro landing page — separate pnpm toolchain with its own AGENTS.md
```

Never mix toolchains: Rust changes never touch `site/`, and vice versa.

## Commands

```
cargo check                           # fast type check
cargo check --no-default-features     # must pass: mock-only build
cargo test                            # unit tests (core, drivers, ui key tests)
cargo run -- --mock                   # demo mode, no live database
cargo run                             # real connections
```

Before finishing any Rust change, run `cargo test` and
`cargo check --no-default-features`. CI (`.github/workflows/windows.yml`)
runs both plus `cargo build --release` and the installer.

Tests that need a live server are `#[ignore]`d (e.g.
`CLICKHOUSE_URL=… cargo test clickhouse_live -- --ignored`). Code under
`#[cfg(not(windows))]` (Mongo's UDP/TCP DNS client) is not compiled by CI.

## Architecture rules (ask before deviating)

- **`ui` imports `core` only, never `drivers`.** Drivers are reached through
  `core::registry::open` → `SessionHandle`. Drivers never import `ui`.
- **All DB access goes through `DbSession`** (`core/session.rs`), the mock
  included. The UI never implements the trait.
- **Driver selection is by `Engine`, not `DbType`.** `DbType` is the product
  the user picked (PostgreSQL, CockroachDB, TiDB, FerretDB, …);
  `DbType::engine()` says which driver serves it. Dialect logic (quoting,
  templates, completion, mock trees) matches on `engine()`; a driver reads
  `conn.db_type` only for product quirks (its `flavor` field).
- **Owned data:** `Arc<TableMeta>` in app state; `&'static` only for literal
  assets.
- **sqlx per-dialect pools** (`PgPool` / `MySqlPool` / `SqlitePool`), never
  `sqlx::Any`. Map every row into `core::model::Value`.
- **Never format user input into SQL.** Values are bound parameters;
  identifiers come from introspection and are quoted per dialect.
- `anyhow` only at the binary edge; `core` and drivers return `DbError`.
- Unsupported types fail in `registry::open` with "not supported in this
  build" — never fall back to the mock outside `--mock`.

### Async: tokio sidecar

- `core::runtime` runs a tokio runtime on its own thread. Driver work goes
  through `runtime::spawn` → `oneshot::Receiver`, awaited inside
  `cx.spawn` on the GPUI side, then `this.update(...)`.
- tokio channels are safe to await in GPUI tasks; tokio **timers are not**
  (`sleep`, `timeout`, `interval` run on the tokio side only).
- **Stale guard is mandatory** for every async load: bump a generation
  counter before spawning, re-check it before applying. Reference:
  `RecordsDelegate::load` in `ui/workspace.rs`. Existing counters
  (`load_id`, `run_id`, `send_id`, `save_id`, `drop_id`, `schemas_id`,
  `export_id`, `update_id`, `fk_gen`) must survive refactors.

## Checklists

**New database type on an existing protocol** (no new crate):
1. `DbType` variant + `ALL`, `engine()`, `label()`, `brand_color()`,
   `default_port()`, `url_example()` in `core/model.rs`.
2. Product quirks in the engine's driver behind `flavor` (system schemas to
   hide, catalog differences, cancellation, row estimates). Document them
   in the driver's `//!` header.
3. Brand glyph (simple-icons SVG): `assets/icons/<name>.svg` + `BRAND_ICONS` in
   `ui/assets.rs` + `brand_icon()`; until then it shows the engine's glyph.
4. `cargo test` — the wizard, registry, mock and templates follow `engine()`.

**New engine / driver:** a new `Engine` variant, a module in `drivers/`,
an arm in `registry::{is_supported, driver}`, mock tree in `core/mock.rs`,
and every `match …engine()` the compiler points at. New crates need
justification (see Dependencies).

**New UI string:** `tr!("key")` with the key in `locales/app.yml` in both
`en` and `ru` (`every_ui_key_is_translated` fails otherwise). Not
translated: driver/server errors, SQL, brand names, `PK`/`FK`/`NULL`.

**New shortcut:** a row in `ui/keymap.rs` `COMMANDS`, a `keys.<id>` label in
both languages, a handler in its key context
(`command_table_is_consistent`).

**New palette color:** `palette_tokens!` entry in `ui/theme.rs`, a place in
`colors::GROUPS`, `color.<token>` labels in both languages.

**New icon:** every `"icons/….svg"` the UI names must load
(`every_icon_path_in_the_ui_loads`). Glyphs outside the kit's set go into
`assets/icons` + `EXTRA_ICONS`.

**Writes from the UI** (query tab, AI chat) call `DataBridge::data_changed`
so grids, tree and diagrams refresh.

## UI conventions

- One root entity (`DataBridge`); feature renders are `impl DataBridge`
  blocks in their own files; heavy interactive views are their own entities.
- Prefer `gpui-component` widgets over raw gpui elements.
- Colors only from `theme::palette(cx)`. Exceptions: `DbType::brand_color()`
  and grid type colors (`kind_color`).
- Sizes from `ui/tokens.rs` (re-exported by `theme`). Text sizes via
  `theme::scaled(theme::TEXT_*)`, never raw `text_size(px(..))`. Controls
  stay gpui-component's default `Size::Medium`; `.small()` only for chips;
  never `.xsmall()`. Icons `size_4()`, never `Size::Size(px(..))`.
  Only hairlines/splitters stay in `px`.
- Theme edits go through `Theme::update`, never `Theme::global_mut`.

## Gotchas

- **Absolute overlays:** pin insets (`top_0().left_0()`) and keep absolute
  `canvas` elements as the last child, or taffy may place them below the
  window.
- **Modal cards need `.occlude()`**, or clicks on the card reach the
  backdrop.
- **Striped tables:** call `query::settle_stripes` after creating a
  `TableState`.
- **Completion provider:** attach it after `set_value` on the editor (the
  trigger reads `DataBridge` while it is leased).
- **Main-thread stack is 8 MB** (`build.rs`). Keep it; debug builds overflow
  1 MB.
- **App icon:** `assets/app.ico` (PNG images 16–256, drawn from
  `assets/logo.svg`) becomes icon resource **1** via `build.rs` (MSVC only)
  — GPUI loads exactly that id for the window. The installer uses the same
  file. The one-color mark for the UI is `icons/databridge.svg`.
- **Fonts:** `include_bytes!` paths are relative to the source file; family
  names must match the TTF metadata (`SANS_FONT`, `MONO_FONT`).
- **Version pins:** `gpui` (= `gpui-pre`), `gpui_platform`,
  `gpui-component`, `gpui-kit-assets` move together; `rust-i18n` must match
  the kit's major. Upgrades are separate, deliberate changes.
- **Secrets:** passwords, full URLs, SSH and AI keys live only in the OS
  keyring (service "DataBridge"). Never write them to JSON on disk; URLs on
  screen go through `model::mask_url_secrets`.
- **Installer:** never change the Inno Setup `AppId`. `Cargo.toml`
  `version` must match the release tag. Asset names in `core/update.rs`
  (`SETUP_ASSET`, `LEGACY_ASSET`) must match what CI publishes.

## Dependencies

No new crates without a reason stated in the PR. Already sanctioned:
`async_trait`, `serde`, `keyring`, `rfd`, `uuid` (v4), `lsp-types`,
`reqwest` (rustls-no-provider), `rustls` + `ring` (no aws-lc-rs), `bson`
and the RustCrypto / rustls crates the Mongo client uses, `russh`
(ring + rsa), `rust-i18n` 4, `windows-sys` features already enabled,
`gpui-pre` `test-support` (dev only). Prefer a small own client over a
crate that drags in a large tree (as done for MongoDB and ClickHouse).

## Code style

- Every module starts with a `//!` doc comment; comments in English.
  Keep "port of the web app's X" notes — they explain design choices.
- When a change alters a rule here, update this file in the same change.

## Roadmap (open items)

- Redis (Valkey, KeyDB, Dragonfly) — own RESP client preferred.
- Cassandra / ScyllaDB (CQL native protocol).
- HTTP-protocol stores on `reqwest`: Turso / libSQL, Trino, Elasticsearch.
- Query editor: result tabs, run a whole script statement by statement.
- AI: "Fix with AI" on errors, explain selection, inline completions.
- Lazy per-schema tree loading if eager `list_schemas` proves slow.
- SSH: jump hosts / `~/.ssh/config`.
