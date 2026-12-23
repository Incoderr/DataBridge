# AGENTS.md — DataBridge

Rules for AI agents changing this repo. Module-level behavior is documented
in each file's `//!` header — read the header of every file you touch
before editing it; this file holds only what you must not get wrong.

## Project

Desktop database explorer in Rust (edition 2024) on **GPUI** + **GPUI Kit**
(`gpui-component` 1.0) on official standalone GPUI 0.3. Package `databridge-gpui`, binary `databridge`.
Windows is the primary target (installer + self-update); macOS/Linux compile.

```
src/core/      driver-agnostic domain: model, DbSession, registry, runtime, mock,
               storage, completion, chart, ai, update  (no GPUI views, no driver crates)
src/drivers/   one DbSession impl per engine: postgres, mysql, sqlite (sqlx),
               mongo/, redis/ and cassandra/ (own clients on net: TCP + rustls),
               clickhouse (HTTP), ssh (tunnel wrapper), util
src/ui/        GPUI views; root entity DataBridge in app.rs
assets/        fonts (include_bytes!) and SVG icons
locales/       UI strings, one file per language (<locale>.yml)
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
cargo run -- --ai <conn> [--conv last] "message"   # headless AI chat (ai_cli.rs)
```

`--ai` runs the chat panel's round (`ai::wire`, `ai::plan_auto`) on a
remembered connection and prints it; keep the panel and `ai_cli.rs` on
those shared helpers rather than re-implementing the loop in either.

Before finishing any Rust change, run `cargo test` and
`cargo check --no-default-features`. CI (`.github/workflows/windows.yml`,
despite the name: every platform) runs both on Windows x64, the unit tests
on macOS and Linux, and builds the release packages: Windows x64/arm64
(installer + portable zip), macOS universal `.dmg`, Linux x86_64/aarch64
AppImage/deb/rpm/tar.gz (`installer/package-*.sh`). Only Windows x64 is
tested by hand.

Tests that need a live server are `#[ignore]`d (e.g.
`CLICKHOUSE_URL=… cargo test clickhouse_live -- --ignored`,
`REDIS_URL=redis://localhost:6379/15 cargo test redis_live -- --ignored`,
`CASSANDRA_URL=cassandra://localhost:9042 cargo test cassandra_live -- --ignored`,
plus `CASSANDRA_DC=<dc>` on clusters that refuse SimpleStrategy). Code under
`#[cfg(not(windows))]` (Mongo's UDP/TCP DNS client) is compiled only by
the macOS / Linux CI jobs: push to a `ci/**` branch to check it.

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
  `export_id`, `update_id`, `fk_gen`, `chart_gen`, `sub_id`, `publish_id`)
  must survive refactors.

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

**New UI string:** `tr!("key")` with the key in every `locales/<locale>.yml`
(`every_ui_key_is_translated`, `every_locale_has_every_key` and the
`%{placeholder}` names must match `en.yml`). Not translated: driver/server
errors, SQL, brand names, `PK`/`FK`/`NULL`.

**New UI language:** `locales/<locale>.yml` with every key of `en.yml`, a
`settings::Language` variant (`ALL`, `key`, native `label`) and its OS tag in
`Language::from_os_tag`. Default (`settings.json` `"language": ""`) follows
the OS via `sys-locale`; kit strings fall back to `en` for locales
gpui-component does not ship.

**New shortcut:** a row in `ui/keymap.rs` `COMMANDS`, a `keys.<id>` label in
every language, a handler in its key context
(`command_table_is_consistent`).

**New palette color:** `palette_tokens!` entry in `ui/theme.rs` with a value
in every palette (dark, light), a place in `colors::GROUPS`,
`color.<token>` labels in every language.

**New icon:** every `"icons/….svg"` the UI names must load
(`every_icon_path_in_the_ui_loads`). Glyphs outside the kit's set go into
`assets/icons` + `EXTRA_ICONS`. Our own family in `assets/icons/v2`
(drawn by its `icongen.py`) replaces kit/Lucide glyphs by path through
`V2_ICONS`; a new glyph the UI shows should get a v2 drawing too.

**Pub/Sub** (`DbSession::subscribe` / `publish`, Redis only): the stream is
a tokio `mpsc` the UI awaits; every `DbSession` wrapper (`ssh.rs`) must
forward both methods. `ui/pubsub.rs` guards with `sub_id` / `publish_id`.

**Writes from the UI** (query tab, AI chat) call `DataBridge::data_changed`
so grids, tree and diagrams refresh.

## UI conventions

- One root entity (`DataBridge`); feature renders are `impl DataBridge`
  blocks in their own files; heavy interactive views are their own entities.
- Prefer `gpui-component` widgets over raw gpui elements.
- Colors only from `theme::palette(cx)`. Exceptions: `DbType::brand_color()`
  and grid type colors (`kind_color`). Semantic tokens exist for states
  (`conn_ok` = success, `conn_err` = error, `warning`, `info` = running,
  `pending` = waiting for the user, `sent`), modal backdrops
  (`overlay`) and loading placeholders (`skeleton`, also the kit's
  `Skeleton`) — use them instead of ad-hoc `black().opacity(..)` or
  `muted_fg.opacity(..)`.
- States are shown with `ui::badge`: `badge(Status, label)` for a tinted
  pill (query status, AI steps, Pub/Sub), `notice(Status, message)` for
  error / success banners — not ad-hoc tinted divs.
- The rem is 16 px (`settings::BASE_FONT_SIZE`, the web's), so the kit's
  widgets get their intended sizes; our own text goes through
  `theme::scaled` and is unaffected by it.
- Sizes from `ui/tokens.rs` (re-exported by `theme`): spacing
  `theme::scaled(SPACE_*)`, radii `px(RADIUS_*)`, text
  `theme::scaled(TEXT_*)`, never raw `text_size(px(..))`. Controls stay
  gpui-component's default `Size::Medium`; `.small()` only for chips;
  never `.xsmall()`; row and tab actions use `ROW_ACTION`. Icons
  `size_4()`, never `Size::Size(px(<literal>))`. Literal `px` stays only
  for hairlines (0/1), negative centering offsets and layout dimensions
  (widths, `max_h`). The schema diagram is the one exception: its canvas
  zooms itself (`px(TOKEN * z)`, its own `TEXT_*` constants).
  `ui_uses_tokens` (`ui/tokens.rs`) greps for these.
- Theme edits go through `Theme::update`, never `Theme::global_mut`.
- Themes: Light and Dark. Dark is "Graphite", the v2 design concept's
  neutral palette (`theme::dark_palette`); the result grid's pager floats
  over the grid and slides down out of the way.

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
- **Dev profile optimizes dependencies** (`[profile.dev.package."*"]
  opt-level = 2` in `Cargo.toml`). Keep it: gpui repaints the whole window
  on every step of a window drag, and unoptimized gpui/taffy/wgpu made that
  ~10x more expensive (the window froze while moving).
- **App icon:** `assets/app.ico` (PNG images 16–256, drawn from
  `assets/logo.svg`) becomes icon resource **1** via `build.rs` (MSVC only)
  — GPUI loads exactly that id for the window. The installer uses the same
  file. The one-color mark for the UI is `icons/databridge.svg`.
- **Fonts:** `include_bytes!` paths are relative to the source file; family
  names must match the TTF metadata (`SANS_FONT`, `MONO_FONT`).
- **Version pins:** `gpui` and `gpui_platform` (official GPUI, pinned `=`
  to what the kit pins), `gpui-component`, `gpui-kit-assets` move together;
  `rust-i18n` and `lsp-types` must match the kit's. Upgrades are separate,
  deliberate changes; since 1.0 the kit moves GPUI only in minor releases
  (their notes have a "GPUI upgrade" section). GPUI follows recent stable
  Rust: a build error in `gpui-macros` usually means `rustup update stable`.
- **Colors:** `Colorize::mix(other, f)` weights `other` by `f` (inverted
  before GPUI Kit 1.0). It interpolates the hue (orange into a dark blue
  background turns red); `mix_oklab` keeps it, but weights `self` by `f`.
- **Schema diagram:** `ui/diagram_layout.rs` places the cards,
  `ui/diagram_route.rs` routes the lines; both are pure. Lines of different
  target columns must never overlap (`laid_out_schemas_have_no_overlaps`).
- **Secrets:** passwords, full URLs, SSH and AI keys live only in the OS
  keyring (service "DataBridge"). Never write them to JSON on disk; URLs on
  screen go through `model::mask_url_secrets`.
- **Installer:** never change the Inno Setup `AppId`. `Cargo.toml`
  `version` must match the release tag. Asset names in `core/update.rs`
  (`SETUP_ASSET`, `SETUP_ASSET_ARM64`, `LEGACY_ASSET`) must match what
  CI publishes.

## Dependencies

No new crates without a reason stated in the PR. Already sanctioned:
`async_trait`, `serde`, `keyring`, `rfd`, `uuid` (v4), `lsp-types`,
`reqwest` (rustls-no-provider), `rustls` + `ring` (no aws-lc-rs), `bson`
and the RustCrypto / rustls crates the Mongo client uses, `russh`
(ring + rsa), `rust-i18n` 4, `windows-sys` features already enabled,
`gpui` `test-support` (dev only), `sys-locale` (OS language; already
pulled in by cosmic-text). Prefer a small own client over a
crate that drags in a large tree (as done for MongoDB and ClickHouse).

## Code style

- Every module starts with a `//!` doc comment; comments in English.
  Keep "port of the web app's X" notes — they explain design choices.
- When a change alters a rule here, update this file in the same change.

## Roadmap (open items)

- Redis: a `--mock` tree, reads from replicas, sharded Pub/Sub.
- Cassandra / ScyllaDB: a `--mock` tree, token-aware routing, protocol v5,
  compression.
- HTTP-protocol stores on `reqwest`: Turso / libSQL, Trino, Elasticsearch.
- Query editor: result tabs; a connection pinned to the tab/chat so `BEGIN`
  in one run and `COMMIT` in a later one share a transaction (a single
  block already runs statement by statement on one connection —
  `util::run_script!`, Postgres and MySQL; SQLite still sends it whole).
- AI: "Fix with AI" on errors, explain selection, inline completions.
- Lazy per-schema tree loading if eager `list_schemas` proves slow.
- SSH: jump hosts / `~/.ssh/config`.
