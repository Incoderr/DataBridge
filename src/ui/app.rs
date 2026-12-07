//! Root application view: connection state, tab management, layout.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    canvas, div, px, rgb, svg, App, Context, DispatchPhase, DragMoveEvent, Entity,
    ExternalPaths, FileDropEvent, FontWeight, IntoElement, MouseButton, MouseMoveEvent,
    MouseUpEvent, ParentElement, SharedString, Styled, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{h_flex, v_flex};
use gpui_component::dock::{
    DockArea, DockPlacement, DockSkin, InsertTarget, PanelId, PanelStyle, panel_handle,
};
use gpui_component::{
    ActiveTheme, Icon, IconName, ThemeMode, VirtualListScrollHandle,
    button::{Button, ButtonVariants},
};

use rust_i18n::t;

use crate::core::ai::{self, OpenTarget};
use crate::core::chart::ChartRequest;
use crate::core::mock;
use crate::core::model::{
    ConnectionStatus, DbConnection, DbType, Engine, NodeKind, SchemaMeta, SshAuth, TableMeta, TableRef,
};
use crate::core::registry;
use crate::core::session::SessionHandle;
use crate::core::storage;
use crate::ui::ai_chat::AiChatView;
use crate::ui::diagram::SchemaDiagram;
use crate::ui::keymap;
use crate::ui::nav_tree::{SelectedPath, TreeRow};
use crate::ui::panes::WorkspacePanel;
use crate::ui::pubsub::PubSubView;
use crate::ui::query::QueryView;
use crate::ui::theme;
use crate::ui::update::UpdateState;
use crate::ui::workspace::{OpenTab, RecordsView, TabKind};

/// Wizard phase: pick type/existing → fill form → connecting.
#[derive(PartialEq)]
pub enum Phase {
    Choose,
    Form,
    Testing,
}

/// Connection draft backed by input entities (the form fields).
pub struct Draft {
    pub id: String,
    pub db_type: DbType,
    /// Structured-fields mode vs URL mode (the form toggle).
    pub url_mode: bool,
    pub name: Entity<InputState>,
    pub url: Entity<InputState>,
    /// Secrets taken out of `url` (it shows `model::SECRET_MASK` instead).
    pub url_secrets: crate::core::model::UrlSecrets,
    pub host: Entity<InputState>,
    pub port: Entity<InputState>,
    pub database: Entity<InputState>,
    pub user: Entity<InputState>,
    pub password: Entity<InputState>,
    /// SSH tunnel section (not offered for SQLite).
    pub ssh_on: bool,
    pub ssh_auth: SshAuth,
    pub ssh_host: Entity<InputState>,
    pub ssh_port: Entity<InputState>,
    pub ssh_user: Entity<InputState>,
    /// SSH password or key passphrase (masked; keyring-backed).
    pub ssh_secret: Entity<InputState>,
    pub ssh_key: Entity<InputState>,
}

pub struct WizardState {
    pub phase: Phase,
    pub draft: Draft,
    pub error: Option<String>,
    /// The last Test connection succeeded (green notice; `error` wins).
    pub test_ok: bool,
    pub testing: bool,
    /// Generation of the connect / test probe in flight: Cancel bumps it,
    /// so a ping that answers afterwards is ignored (stale guard).
    pub connect_id: u64,
    pub chosen_existing: Option<String>,
    /// The type grid lists every product, not just `DbType::MAIN`.
    pub all_types: bool,
}

/// A drop confirmation: the object, whether the DROP is in flight, and
/// the driver's error if it failed (shown in the dialog).
pub struct PendingDrop {
    pub schema: String,
    pub meta: Arc<TableMeta>,
    pub running: bool,
    pub error: Option<String>,
}

/// The view behind one workspace tab (shown in its dock panel).
#[derive(Clone)]
pub enum WorkspaceView {
    Records(Entity<RecordsView>),
    Diagram(Entity<SchemaDiagram>),
    Query(Entity<QueryView>),
    PubSub(Entity<PubSubView>),
}

pub struct DataBridge {
    /// `--mock` demo mode: seeded connections on the mock driver, nothing
    /// read from or written to the connection store.
    pub mock: bool,
    pub connections: Vec<DbConnection>,
    pub active_conn: Option<DbConnection>,
    /// Data-plane handle for the active connection — all DB access.
    pub session: Option<SessionHandle>,
    /// Schema tree of the active connection (loaded via `list_schemas`).
    pub schemas: Vec<SchemaMeta>,
    pub tabs: Vec<OpenTab>,
    /// The tab whose panel was activated last (tree highlight, AI
    /// context, Refresh, where new tabs open).
    pub active_tab: Option<usize>,
    /// Views by tab id, kept while the tab is open: switching back shows
    /// the loaded page / typed statement without a refetch. (The web app
    /// remounted; on a remote database that meant a round trip per click.)
    pub views: HashMap<String, WorkspaceView>,
    /// Dock panels by tab id.
    pub panels: HashMap<String, Entity<WorkspacePanel>>,
    /// Tab id of the panel activated last; new tabs join its group.
    pub last_active: Option<String>,
    /// The workspace dock (tabs can be dragged into splits); created on
    /// first use while connected, dropped with the connection.
    pub dock: Option<Entity<DockArea>>,
    // nav tree state
    pub search: Entity<InputState>,
    pub query: String,
    pub expanded: HashSet<String>,
    /// Tree leaves (`t:schema:name`) whose columns were fetched on expand
    /// (`probe_columns`): schemaless collections list no columns until
    /// read. Cleared whenever the schema tree reloads.
    pub probed: HashSet<String>,
    /// The first `list_schemas` of a connection is in flight: the tree
    /// shows skeleton rows instead of an empty state.
    pub schemas_loading: bool,
    pub filter_only_tables: bool,
    pub nav_width: f32,
    pub resizing_nav: bool,
    /// The explorer island is shown (toggled from the rail).
    pub show_nav: bool,
    /// AI chat panel width (logical px), dragged by the `ai-splitter`.
    pub ai_width: f32,
    pub resizing_ai: bool,
    /// Flat visible-row model of the explorer tree — rebuilt on every
    /// render by `render_nav_tree`; the virtual list turns only the
    /// on-screen range into elements.
    pub nav_rows: Vec<TreeRow>,
    /// Scroll state of the virtualized tree body. Held on the entity so
    /// the position survives repaints; reset when a connection opens.
    pub tree_scroll: VirtualListScrollHandle,
    /// Settings dialog visibility.
    pub show_settings: bool,
    /// Settings dialog tab.
    pub settings_tab: SettingsTab,
    /// Settings → Colors: one picker per palette token, built for the theme
    /// mode in `color_pickers_dark` (rebuilt when the mode changed).
    pub color_pickers: Vec<(&'static str, Entity<gpui_component::color_picker::ColorPickerState>)>,
    pub color_pickers_dark: Option<bool>,
    pub color_subs: Vec<gpui::Subscription>,
    /// The window root's focus: app-wide shortcuts (`keymap::Scope::App`)
    /// need a focused element under the root's key context.
    pub focus: gpui::FocusHandle,
    /// Counter for query tab ids (multiple SQL tabs per connection).
    pub query_seq: u32,
    /// Stale guard of the schema-tree loads (connect + DDL reloads).
    pub schemas_id: u64,
    /// The tree context menu's "Drop table…" awaiting confirmation.
    pub pending_drop: Option<PendingDrop>,
    /// Stale guard of drop requests (a new request / cancel supersedes).
    pub drop_id: u64,
    // visual state
    /// External files are dragged over the window right now — the
    /// "drop it here" hint overlay is up.
    pub drag_over: bool,
    // connection wizard
    pub wizard: WizardState,
    /// Right-hand AI chat (Stage 6); created on first open, survives
    /// reconnects (it reads the active schema on every send).
    pub ai_chat: Option<Entity<AiChatView>>,
    pub show_ai: bool,
    /// Self-update (`ui/update.rs`): state, stale guard, card dismissed.
    pub update: UpdateState,
    pub update_id: u64,
    pub update_hidden: bool,
}

impl DataBridge {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("tree.search")));
        cx.subscribe(&search, |this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = this.search.read(cx).value().to_string();
                if !this.query.trim().is_empty() {
                    this.expand_all_for_query();
                }
                cx.notify();
            }
        })
        .detach();

        let wizard = WizardState {
            phase: Phase::Choose,
            draft: Draft::new(DbType::PostgreSql, window, cx),
            error: None,
            test_ok: false,
            testing: false,
            connect_id: 0,
            chosen_existing: None,
            all_types: false,
        };

        // `--mock` demo mode: seeded connections served by the mock
        // driver, nothing persisted. Otherwise the Stage-3 store supplies
        // the real recent connections (most recently used first).
        let demo = registry::is_mock();

        let mut this = Self {
            mock: demo,
            connections: if demo {
                mock::seed_connections()
            } else {
                storage::load_connections()
            },
            active_conn: None,
            session: None,
            schemas: Vec::new(),
            tabs: Vec::new(),
            active_tab: None,
            views: HashMap::new(),
            panels: HashMap::new(),
            last_active: None,
            dock: None,
            search,
            query: String::new(),
            expanded: HashSet::new(),
            probed: HashSet::new(),
            schemas_loading: false,
            filter_only_tables: false,
            nav_width: 288.0,
            resizing_nav: false,
            show_nav: true,
            ai_width: 380.0,
            resizing_ai: false,
            nav_rows: Vec::new(),
            tree_scroll: VirtualListScrollHandle::new(),
            show_settings: false,
            settings_tab: SettingsTab::Interface,
            color_pickers: Vec::new(),
            color_pickers_dark: None,
            color_subs: Vec::new(),
            focus: cx.focus_handle(),
            query_seq: 0,
            schemas_id: 0,
            pending_drop: None,
            drop_id: 0,
            drag_over: false,
            wizard,
            ai_chat: None,
            show_ai: false,
            update: UpdateState::default(),
            update_id: 0,
            update_hidden: false,
        };
        this.startup_update_check(cx);
        this
    }

    pub fn toggle_ai(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_ai = !self.show_ai;
        if self.show_ai && self.ai_chat.is_none() {
            let app = cx.entity().downgrade();
            self.ai_chat = Some(cx.new(|cx| AiChatView::new(app, window, cx)));
        }
        cx.notify();
    }

    /// Open a new SQL tab prefilled with `sql` (AI chat "Open in SQL tab").
    pub fn open_query_tab_seeded(&mut self, sql: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_query_tab_with(Some(sql), window, cx);
    }

    /// An AI chat ```` ```open ```` line: the table's records or a schema's
    /// diagram. `false` when the target does not exist in the tree.
    pub fn open_ai_target(&mut self, t: &OpenTarget, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match t {
            OpenTarget::Table { schema, name } => {
                let Some(meta) = ai::find_table(&self.schemas, schema.as_deref(), name) else {
                    return false;
                };
                let schema = meta.schema.clone();
                self.open_tab(&schema, meta, window, cx);
                true
            }
            OpenTarget::Diagram { schema } => {
                let found = match schema {
                    Some(w) => self.schemas.iter().find(|s| s.name.eq_ignore_ascii_case(w)).map(|s| s.name.clone()),
                    None => self.default_schema(),
                };
                let Some(schema) = found else { return false };
                self.open_diagram(&schema, window, cx);
                true
            }
        }
    }

    /// AI chat "Open in tab" on a chart: a SQL tab with the query that
    /// runs it at once and shows the result as that chart.
    pub fn open_chart_tab(&mut self, sql: String, req: ChartRequest, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.tabs.len();
        self.open_query_tab_with(Some(sql), window, cx);
        let Some(tab) = self.tabs.get(before) else { return };
        if let Some(WorkspaceView::Query(q)) = self.views.get(&tab.id).cloned() {
            q.update(cx, |q, cx| q.run_as_chart(req, window, cx));
        }
    }

    // ---------------- actions ----------------

    pub fn open_tab(
        &mut self,
        schema: &str,
        meta: Arc<TableMeta>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(conn) = self.active_conn.clone() else {
            return;
        };
        let id = format!("{}:{schema}:{}", conn.id, meta.name);
        if let Some(ix) = self.tabs.iter().position(|t| t.id == id) {
            self.set_active(ix, window, cx);
        } else {
            self.tabs.push(OpenTab {
                id,
                schema: schema.into(),
                kind: TabKind::Records(meta),
            });
            let ix = self.tabs.len() - 1;
            self.set_active(ix, window, cx);
        }
    }

    /// Open the Supabase-style relationships diagram of one schema.
    pub fn open_diagram(&mut self, schema: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conn) = self.active_conn.clone() else {
            return;
        };
        let id = format!("{}:{schema}:__diagram__", conn.id);
        if let Some(ix) = self.tabs.iter().position(|t| t.id == id) {
            self.set_active(ix, window, cx);
        } else {
            self.tabs.push(OpenTab {
                id,
                schema: schema.into(),
                kind: TabKind::Diagram,
            });
            let ix = self.tabs.len() - 1;
            self.set_active(ix, window, cx);
        }
    }

    /// Open the connection's Pub/Sub tab (Redis; one per connection).
    pub fn open_pubsub(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conn) = self.active_conn.clone() else {
            return;
        };
        let id = format!("{}:__pubsub__", conn.id);
        if let Some(ix) = self.tabs.iter().position(|t| t.id == id) {
            self.set_active(ix, window, cx);
        } else {
            self.tabs.push(OpenTab {
                id,
                schema: String::new(),
                kind: TabKind::PubSub,
            });
            let ix = self.tabs.len() - 1;
            self.set_active(ix, window, cx);
        }
    }

    /// Whether the active connection has Pub/Sub (Redis and its kin).
    pub fn has_pubsub(&self) -> bool {
        self.active_conn.as_ref().is_some_and(|c| c.db_type.engine() == Engine::Redis)
    }

    /// Open a new SQL editor tab (Stage 5). Multiple tabs are allowed —
    /// each gets its own editor state, like DataGrip consoles.
    pub fn open_query_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_query_tab_with(None, window, cx);
    }

    /// "New table": a SQL tab seeded with a dialect-specific `CREATE TABLE`
    /// template for `schema`. Running it reloads the tree (see `QueryView`).
    pub fn open_create_table(&mut self, schema: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.active_conn.as_ref().map(|c| c.db_type) else {
            return;
        };
        if let Some(sql) = create_table_template(t, schema) {
            self.open_query_tab_with(Some(sql), window, cx);
        }
    }

    /// "Query in SQL editor": a tab seeded with a `SELECT` of the table.
    pub fn open_select(&mut self, schema: &str, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(t) = self.active_conn.as_ref().map(|c| c.db_type) {
            self.open_query_tab_with(Some(select_template(t, schema, name)), window, cx);
        }
    }

    /// Whether the active connection speaks SQL DDL (offers "New table").
    pub fn can_create_tables(&self) -> bool {
        self.active_conn
            .as_ref()
            .is_some_and(|c| create_table_template(c.db_type, "").is_some())
    }

    /// The schema a "New table" without an explicit target goes to: the
    /// connection's database (MySQL), `public` (PostgreSQL), else the first.
    pub fn default_schema(&self) -> Option<String> {
        let db = self.active_conn.as_ref().map(|c| c.database.as_str()).unwrap_or("");
        self.schemas
            .iter()
            .find(|s| s.name == db)
            .or_else(|| self.schemas.iter().find(|s| s.name == "public"))
            .or_else(|| self.schemas.first())
            .map(|s| s.name.clone())
    }

    fn open_query_tab_with(
        &mut self,
        seed: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.query_seq += 1;
        let Some(conn) = self.active_conn.clone() else {
            return;
        };
        let id = format!("{}:__query__{}", conn.id, self.query_seq);
        self.tabs.push(OpenTab {
            id,
            schema: conn.database.clone(),
            kind: TabKind::Sql(seed),
        });
        let ix = self.tabs.len() - 1;
        self.set_active(ix, window, cx);
    }

    /// Show tab `ix`: build its view and dock panel on first use, else
    /// select its existing panel. A new panel joins the tab group of the
    /// active tab (the dock's first group when there is none).
    pub fn set_active(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active_tab = Some(ix);
        let tab = self.tabs[ix].clone();
        let dock = self.ensure_dock(window, cx);
        if let Some(panel) = self.panels.get(&tab.id) {
            let id = PanelId::from(panel.entity_id());
            dock.update(cx, |d, cx| d.select_panel(id, window, cx));
            cx.notify();
            return;
        }
        let conn = self.active_conn.clone().expect("active connection");
        let session = self.session.clone().expect("active session");
        let app = cx.entity().downgrade();
        let view = match tab.kind {
            TabKind::Records(ref table) => WorkspaceView::Records(cx.new(|cx| {
                RecordsView::new(
                    conn.clone(),
                    session.clone(),
                    tab.schema.clone(),
                    table.clone(),
                    app.clone(),
                    window,
                    cx,
                )
            })),
            TabKind::Diagram => {
                // The canvas shows tables and views of the schema.
                let tables = self
                    .schemas
                    .iter()
                    .find(|s| s.name == tab.schema)
                    .map(|s| {
                        s.tables
                            .iter()
                            .chain(s.views.iter())
                            .cloned()
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                WorkspaceView::Diagram(cx.new(|cx| {
                    SchemaDiagram::new(conn, session, tab.schema.clone(), tables, cx)
                }))
            }
            TabKind::Sql(ref seed) => WorkspaceView::Query(cx.new(|cx| {
                QueryView::new(conn, session, seed.clone(), app.clone(), window, cx)
            })),
            TabKind::PubSub => WorkspaceView::PubSub(cx.new(|cx| PubSubView::new(session, window, cx))),
        };
        let title: SharedString = match &tab.kind {
            TabKind::Records(meta) => meta.name.clone().into(),
            TabKind::Diagram => format!("{} · {}", tab.schema, tr!("app.tab_diagram")).into(),
            TabKind::PubSub => tr!("pubsub.tab"),
            TabKind::Sql(_) => {
                let n = tab.id.rsplit("__query__").next().unwrap_or("1").to_string();
                tr!("app.tab_query", n = n)
            }
        };
        let content = match &view {
            WorkspaceView::Records(v) => v.clone().into(),
            WorkspaceView::Diagram(v) => v.clone().into(),
            WorkspaceView::Query(v) => v.clone().into(),
            WorkspaceView::PubSub(v) => v.clone().into(),
        };
        let panel = cx.new(|cx| WorkspacePanel::new(tab.id.clone(), title, content, app, cx));
        // The group of the tab that was active before this one.
        let beside = self
            .panels
            .values()
            .find(|p| self.last_active.as_deref() == Some(p.read(cx).tab_id.as_str()))
            .map(|p| PanelId::from(p.entity_id()));
        self.views.insert(tab.id.clone(), view);
        self.panels.insert(tab.id.clone(), panel.clone());
        let new_id = PanelId::from(panel.entity_id());
        dock.update(cx, |d, cx| {
            d.add_panel_view(panel_handle(panel), DockPlacement::Center, None, window, cx);
            let group = |d: &DockArea, id| d.layout(DockPlacement::Center)?.find_panel_node(id);
            if let Some(target) = beside.and_then(|b| group(d, b))
                && group(d, new_id) != Some(target)
            {
                d.move_panel(
                    new_id,
                    InsertTarget::Tabs { node: target, ix: None, activate: true },
                    window,
                    cx,
                );
            }
        });
        // A new SQL tab is ready to type into (after the dock settled
        // focus on the new panel).
        if let Some(WorkspaceView::Query(q)) = self.views.get(&tab.id).cloned() {
            window.defer(cx, move |window, cx| q.update(cx, |q, cx| q.focus(window, cx)));
        }
        self.last_active = Some(tab.id);
        self.sync_lone_tab(cx);
        cx.notify();
    }

    /// Tell every panel whether it is the only one left: that tab draws
    /// its own × (`WorkspacePanel::title`), since the dock refuses to
    /// close the last panel and so shows no close button for it.
    fn sync_lone_tab(&mut self, cx: &mut Context<Self>) {
        let lone = self.panels.len() <= 1;
        for panel in self.panels.values() {
            panel.update(cx, |p, cx| p.set_lone(lone, cx));
        }
        if let Some(dock) = &self.dock {
            dock.update(cx, |_, cx| cx.notify());
        }
    }

    /// The workspace dock, created on first use.
    fn ensure_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<DockArea> {
        if let Some(dock) = &self.dock {
            return dock.clone();
        }
        let (dock, skin) = DockSkin::dock_area("workspace", None, window, cx);
        // Close buttons on the tabs (hidden by default in the skin).
        skin.set_close_button_visible(true, cx);
        // A real tab bar even for one tab: the default plain title has no
        // tab to drag back and puts Close into its "…" menu.
        skin.set_panel_style(PanelStyle::TabBar, cx);
        self.dock = Some(dock.clone());
        dock
    }

    /// A panel was activated in the dock (tab click, drag, close of a
    /// neighbour).
    pub fn tab_activated(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(ix) = self.tabs.iter().position(|t| t.id == id) {
            self.active_tab = Some(ix);
            self.last_active = Some(id.to_string());
            cx.notify();
        }
    }

    /// A panel left the dock (its close button, or our own removal).
    pub fn tab_closed(&mut self, id: &str, cx: &mut Context<Self>) {
        let active_id = self.active_tab.and_then(|i| self.tabs.get(i)).map(|t| t.id.clone());
        self.tabs.retain(|t| t.id != id);
        self.views.remove(id);
        self.panels.remove(id);
        if self.last_active.as_deref() == Some(id) {
            self.last_active = None;
        }
        // The dock activates a neighbour itself (and reports it); until
        // then keep pointing at the same tab, or at none.
        self.active_tab = active_id
            .filter(|a| a != id)
            .and_then(|a| self.tabs.iter().position(|t| t.id == a));
        self.sync_lone_tab(cx);
        cx.notify();
    }

    /// Drop every tab, view and the dock (disconnect / new connection).
    fn clear_tabs(&mut self) {
        self.tabs.clear();
        self.views.clear();
        self.panels.clear();
        self.dock = None;
        self.active_tab = None;
        self.last_active = None;
    }

    pub fn toggle_node(&mut self, id: &str, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.expanded.insert(id.to_string()) {
            self.expanded.remove(id);
        }
        cx.notify();
    }

    /// Drop a remembered connection from the wizard's list; outside demo
    /// mode also from the connection store and the OS keyring.
    pub fn forget_connection(&mut self, id: &str, cx: &mut Context<Self>) {
        self.connections.retain(|c| c.id != id);
        if !self.mock {
            storage::forget_connection(id);
        }
        cx.notify();
    }

    /// Back to the connection wizard (disconnect / new connection).
    pub fn terminate(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.active_conn.as_ref().map(|c| c.id.clone()) {
            if let Some(c) = self.connections.iter_mut().find(|c| c.id == id) {
                c.status = ConnectionStatus::Disconnected;
            }
        }
        self.active_conn = None;
        self.session = None;
        self.schemas_id += 1;
        self.schemas.clear();
        self.schemas_loading = false;
        self.clear_tabs();
        cx.notify();
    }

    /// A records grid learned its table's columns from a page (MongoDB):
    /// swap the new meta into the schema tree and the open tabs, so the
    /// tree, AI context and completion see the columns too.
    pub fn patch_table_meta(&mut self, meta: Arc<TableMeta>, cx: &mut Context<Self>) {
        if let Some(schema) = self.schemas.iter_mut().find(|s| s.name == meta.schema) {
            for t in schema.tables.iter_mut().chain(schema.views.iter_mut()) {
                if t.name == meta.name {
                    *t = meta.clone();
                }
            }
        }
        for tab in &mut self.tabs {
            if let TabKind::Records(m) = &mut tab.kind
                && m.schema == meta.schema
                && m.name == meta.name
            {
                *m = meta.clone();
            }
        }
        cx.notify();
    }

    /// A tree leaf without known columns (a MongoDB collection not opened
    /// yet) was expanded: read one small page — the driver infers the
    /// columns from it — and patch them in. Once per leaf per tree load;
    /// a leaf that still has none afterwards loses its chevron.
    pub fn probe_columns(&mut self, meta: Arc<TableMeta>, cx: &mut Context<Self>) {
        let id = crate::ui::nav_tree::leaf_id(&meta.schema, &meta.name);
        if !meta.columns.is_empty() || !self.probed.insert(id) {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let load = self.schemas_id;
        let rx = session.fetch_rows(TableRef::of(&meta), Default::default(), 0, 20);
        cx.spawn(async move |this, cx| {
            let columns = match rx.await {
                Ok(Ok(page)) => page.columns.unwrap_or_default(),
                _ => Vec::new(),
            };
            this.update(cx, |this, cx| {
                if this.schemas_id != load {
                    return; // the tree reloaded / disconnected meanwhile
                }
                if columns.is_empty() {
                    cx.notify(); // drop the chevron
                    return;
                }
                let mut patched = (*meta).clone();
                patched.columns = columns;
                this.patch_table_meta(Arc::new(patched), cx);
            })
            .ok();
        })
        .detach();
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let active = self.active_tab.and_then(|i| self.tabs.get(i)).map(|t| t.id.clone());
        match active.and_then(|id| self.views.get(&id).cloned()) {
            Some(WorkspaceView::Records(rec)) => {
                rec.update(cx, |v, cx| v.reload(cx));
            }
            Some(WorkspaceView::Diagram(d)) => {
                d.update(cx, |v, cx| v.reload(cx));
            }
            // The query tab re-runs via its own Run button; Pub/Sub is live.
            Some(WorkspaceView::Query(_) | WorkspaceView::PubSub(_)) => {}
            None => {}
        }
    }

    /// The session broke after entering the explorer (introspection failed
    /// on connect): back to the wizard with the driver's message.
    pub fn connection_failed(&mut self, message: String, cx: &mut Context<Self>) {
        self.terminate(cx);
        self.wizard.error = Some(message);
        cx.notify();
    }

    /// A connection was established: enter the explorer. The schema tree
    /// loads asynchronously through the session; the tree area shows
    /// skeleton rows until it arrives.
    pub fn on_connected(&mut self, conn: DbConnection, cx: &mut Context<Self>) {
        // Open the data-plane session first; a failure keeps us in the wizard.
        let session = match registry::open(&conn) {
            Ok(s) => s,
            Err(e) => {
                self.wizard.error = Some(e.message().to_string());
                cx.notify();
                return;
            }
        };
        // Recents first: the just-used connection moves to the top of the
        // wizard's list, replacing older entries of the same target; outside
        // demo mode it is persisted (JSON + keyring).
        let key = conn.target_key();
        self.connections
            .retain(|c| c.id != conn.id && c.target_key() != key);
        self.connections.insert(0, conn.clone());
        if !self.mock {
            storage::remember_connection(&conn);
        }
        self.active_conn = Some(conn);
        self.session = Some(session.clone());
        self.schemas.clear();
        self.clear_tabs();
        self.query.clear();
        self.expanded = HashSet::new();
        // Fresh tree for the new connection — also resets the tree scroll.
        self.nav_rows.clear();
        self.tree_scroll = VirtualListScrollHandle::new();
        self.wizard.phase = Phase::Choose;
        self.wizard.error = None;

        self.schemas_id += 1;
        self.schemas_loading = true;
        let load = self.schemas_id;
        let rx = session.list_schemas();
        cx.spawn(async move |this, cx| {
            match rx.await {
                Ok(Ok(schemas)) => {
                    this.update(cx, |this, cx| {
                        if this.schemas_id != load {
                            return; // disconnected / superseded meanwhile
                        }
                        this.schemas = schemas;
                        this.schemas_loading = false;
                        this.expanded = Self::initial_expanded(&this.schemas);
                        this.probed.clear();
                        cx.notify();
                    })
                    .ok();
                }
                Ok(Err(e)) => {
                    // Introspection failed after a successful ping (e.g.
                    // permissions): back to the wizard with the message.
                    this.update(cx, |this, cx| {
                        this.connection_failed(e.message().to_string(), cx);
                    })
                    .ok();
                }
                Err(_) => {
                    this.update(cx, |this, cx| {
                        if this.schemas_id == load {
                            this.schemas_loading = false;
                            cx.notify();
                        }
                    })
                    .ok();
                }
            }
        })
        .detach();

        cx.notify();
    }

    /// A statement changed the database (a query tab, the AI chat): show it
    /// everywhere without a manual refresh — every open records grid
    /// reloads its page (stale-guarded by its own `load_id`), the tree its
    /// objects and row counts, and after DDL the diagrams their relations.
    pub fn data_changed(&mut self, ddl: bool, cx: &mut Context<Self>) {
        for view in self.views.values() {
            match view {
                WorkspaceView::Records(v) => v.update(cx, |v, cx| v.reload(cx)),
                WorkspaceView::Diagram(d) if ddl => d.update(cx, |d, cx| d.reload(cx)),
                _ => {}
            }
        }
        self.reload_schemas(cx);
    }

    /// Re-introspect the active connection after DDL ran in a query tab
    /// (new / dropped / altered tables). Keeps the user's expansion state;
    /// schemas that appear for the first time open like on connect.
    /// Errors keep the current tree — the query tab already reported them.
    pub fn reload_schemas(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        self.schemas_id += 1;
        let load = self.schemas_id;
        let rx = session.list_schemas();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(schemas)) = rx.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.schemas_id != load {
                    return; // superseded / disconnected
                }
                let fresh: Vec<SchemaMeta> = schemas
                    .iter()
                    .filter(|s| !this.schemas.iter().any(|o| o.name == s.name))
                    .cloned()
                    .collect();
                this.expanded.extend(Self::initial_expanded(&fresh));
                this.schemas = schemas;
                this.probed.clear();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Tree context menu → confirmation dialog for dropping `meta`.
    pub fn ask_drop(&mut self, schema: &str, meta: Arc<TableMeta>, cx: &mut Context<Self>) {
        self.drop_id += 1;
        self.pending_drop = Some(PendingDrop {
            schema: schema.to_string(),
            meta,
            running: false,
            error: None,
        });
        cx.notify();
    }

    pub fn cancel_drop(&mut self, cx: &mut Context<Self>) {
        self.drop_id += 1; // a DROP still in flight no longer touches the UI
        self.pending_drop = None;
        cx.notify();
    }

    /// Run the confirmed DROP through the session (stale-guarded by
    /// `drop_id`). Success closes the object's tabs and reloads the tree;
    /// failure keeps the dialog open with the driver's message.
    pub fn confirm_drop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let Some(pending) = self.pending_drop.as_mut() else {
            return;
        };
        if pending.running {
            return;
        }
        pending.running = true;
        pending.error = None;
        let table = TableRef::of(&pending.meta);
        self.drop_id += 1;
        let id = self.drop_id;
        cx.notify();
        let rx = session.drop_table(table.clone());
        cx.spawn_in(window, async move |this, cx| {
            let result = rx.await;
            cx.update(|window, cx| {
                this.update(cx, |this, cx| {
                    if this.drop_id != id {
                        return; // cancelled / superseded
                    }
                    match result {
                        Ok(Ok(())) => {
                            this.pending_drop = None;
                            this.close_tabs_of(&table, window, cx);
                            this.reload_schemas(cx);
                        }
                        Ok(Err(e)) => {
                            if let Some(p) = this.pending_drop.as_mut() {
                                p.running = false;
                                p.error = Some(e.message().to_string());
                            }
                        }
                        Err(_) => this.pending_drop = None,
                    }
                    cx.notify();
                })
                .ok();
            })
            .ok();
        })
        .detach();
    }

    /// Close every records tab showing `table` (it was just dropped).
    fn close_tabs_of(&mut self, table: &TableRef, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| {
                matches!(&t.kind, TabKind::Records(m) if m.schema == table.schema && m.name == table.name)
            })
            .map(|t| t.id.clone())
            .collect();
        for id in ids {
            self.close_tab_id(&id, window, cx);
        }
    }

    /// Close one tab: its panel leaves the dock (`DockArea::remove_panel`
    /// may empty it, which the dock's own tab close never does).
    pub fn close_tab_id(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(dock), Some(panel)) = (self.dock.clone(), self.panels.get(id).cloned()) {
            dock.update(cx, |d, cx| d.remove_panel(panel, window, cx));
        }
        self.tab_closed(id, cx);
    }

    fn initial_expanded(schemas: &[SchemaMeta]) -> HashSet<String> {
        let mut s = HashSet::new();
        for sch in schemas {
            s.insert(format!("s:{}", sch.name));
            s.insert(format!("ss:{}:tables", sch.name));
            s.insert(format!("ss:{}:views", sch.name));
            s.insert(format!("ss:{}:routines", sch.name));
        }
        s
    }

    /// Auto-expand every group when a search query is active.
    fn expand_all_for_query(&mut self) {
        for sch in &self.schemas {
            self.expanded.insert(format!("s:{}", sch.name));
            self.expanded.insert(format!("ss:{}:tables", sch.name));
            self.expanded.insert(format!("ss:{}:views", sch.name));
            self.expanded.insert(format!("ss:{}:routines", sch.name));
        }
    }

    /// (schema, table) of the active tab — drives tree highlight. Diagram
    /// tabs highlight nothing.
    pub fn selected_path(&self) -> SelectedPath {
        self.active_tab
            .and_then(|ix| self.tabs.get(ix))
            .and_then(|t| match &t.kind {
                TabKind::Records(meta) => Some((t.schema.clone(), meta.name.clone())),
                // Diagram and query tabs highlight nothing.
                TabKind::Diagram | TabKind::Sql(_) | TabKind::PubSub => None,
            })
    }

    // ---------------- layout ----------------
}

impl Render for DataBridge {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let resizing = self.resizing_nav || self.resizing_ai;
        let show_settings = self.show_settings;
        // Self-heal the hint flag on every frame — but only downwards: no
        // active drag means no hint. Raising it is left to the typed
        // `on_drag_move::<ExternalPaths>` below, because the app now has
        // internal drags too (table column moves) and gpui does not expose
        // the active drag's type.
        if self.drag_over && !cx.has_active_drag() {
            self.drag_over = false;
        }
        let drag_over = self.drag_over;
        let view = cx.entity();
        let content = if self.active_conn.is_none() {
            self.render_wizard(window, cx).into_any_element()
        } else {
            self.render_explorer(cx).into_any_element()
        };

        // The shared full-window shell: one drop zone for both the wizard
        // and the explorer, the drag-over hint on top of everything, and
        // the FileDrop watcher that hides the hint when the drag leaves.
        //
        // Child order matters: an absolutely positioned `canvas` (a
        // layout leaf) corrupts the geometry of absolute siblings laid
        // out after it (observed empirically with gpui 0.2 / taffy 0.9),
        // so it must stay LAST — behind the settings overlay and the
        // drop hint.
        // Nothing focused (startup, after a dialog closed): the root takes
        // focus so app-wide shortcuts still have a key context to match.
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        div()
            .id("window-root")
            .key_context(keymap::APP)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &keymap::NewQuery, window, cx| {
                if this.active_conn.is_some() {
                    this.open_query_tab(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &keymap::CloseTab, window, cx| {
                let id = this.active_tab.and_then(|i| this.tabs.get(i)).map(|t| t.id.clone());
                if let Some(id) = id {
                    this.close_tab_id(&id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &keymap::RefreshData, _, cx| this.refresh(cx)))
            .on_action(cx.listener(|this, _: &keymap::ToggleAiChat, window, cx| {
                if this.active_conn.is_some() {
                    this.toggle_ai(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &keymap::OpenSettings, _, cx| {
                this.show_settings = !this.show_settings;
                cx.notify();
            }))
            .relative()
            .size_full()
            .when(resizing, |this| this.cursor_col_resize())
            // Files dragged over the window → raise the drop hint.
            .on_drag_move::<ExternalPaths>(cx.listener(
                |this, _: &DragMoveEvent<ExternalPaths>, _, cx| {
                    if !this.drag_over {
                        this.drag_over = true;
                        cx.notify();
                    }
                },
            ))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.drag_over = false;
                this.open_dropped_paths(paths, window, cx);
            }))
            .child(content)
            .when(show_settings, |this| {
                this.child(self.render_settings_dialog(window, cx))
            })
            .when(self.pending_drop.is_some(), |this| {
                this.child(self.render_drop_dialog(cx))
            })
            .when(drag_over, |this| this.child(self.render_drop_hint(cx)))
            .children(self.render_update_notice(cx))
            .child(
                canvas(
                    |_, _, _| {},
                    {
                        let view = view.clone();
                        move |_, _, window, _cx| {
                            let view = view.clone();
                            window.on_mouse_event(
                                move |e: &FileDropEvent, phase, _, cx: &mut App| {
                                    if phase == DispatchPhase::Bubble
                                        && matches!(e, FileDropEvent::Exited)
                                    {
                                        view.update(cx, |this, cx| {
                                            if this.drag_over {
                                                this.drag_over = false;
                                                cx.notify();
                                            }
                                        });
                                    }
                                },
                            );
                        }
                    },
                )
                // Pinned insets: without them the absolute children land at
                // their *static* position (right below the in-flow content)
                // in drag frames — outside the visible window.
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }
}

impl DataBridge {
    /// The explorer: rail + tree + splitter + workspace. Extracted from
    /// `render` so the shared shell (drop zone, drag-over hint, settings
    /// overlay) can wrap both it and the wizard.
    fn render_explorer(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let view = cx.entity();
        div()
            .id("app")
            .size_full()
            .bg(p.background)
            .text_color(p.foreground)
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| {
                if this.resizing_ai {
                    if !e.dragging() {
                        this.resizing_ai = false;
                    } else {
                        // Panel hugs the right edge: width = distance from the
                        // cursor to the window edge minus the outer padding.
                        let x: f32 = e.position.x.into();
                        let vw: f32 = window.viewport_size().width.into();
                        let max = (vw - this.nav_width - 360.0).max(300.0);
                        this.ai_width = (vw - x - 10.0).clamp(300.0, max);
                    }
                    cx.notify();
                } else if this.resizing_nav && !e.dragging() {
                    // Button was released outside the window and the OS never
                    // delivered the mouse-up here: drop the drag instead of
                    // sticking to the cursor forever.
                    this.resizing_nav = false;
                    cx.notify();
                } else if this.resizing_nav {
                    let x: f32 = e.position.x.into();
                    // The island starts after the frame padding, the rail
                    // and the gap between them.
                    let left = (theme::RAIL_W + theme::SPACE_SM * 2.) * theme::palette(cx).scale;
                    this.nav_width = (x - left).clamp(180.0, 560.0);
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.resizing_nav || this.resizing_ai {
                    this.resizing_nav = false;
                    this.resizing_ai = false;
                    cx.notify();
                }
            }))
            // Window-level safety net: any left-button release anywhere ends
            // both resizers (covers releases over other apps / title bar).
            .child(
                canvas(
                    |_, _, _| {},
                    {
                        let view = view.clone();
                        // paint phase — `on_mouse_event` is only legal here
                        move |_, _, window, _cx| {
                            let view = view.clone();
                            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx: &mut App| {
                                if phase == DispatchPhase::Bubble {
                                    view.update(cx, |this, cx| {
                                        if this.resizing_nav || this.resizing_ai {
                                            this.resizing_nav = false;
                                            this.resizing_ai = false;
                                            cx.notify();
                                        }
                                    });
                                }
                            });
                        }
                    },
                )
                .absolute()
                // Pinned insets — keep it at the window origin in drag
                // frames too (see the shell comment).
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(
                h_flex()
                    .h_full()
                    .p(theme::scaled(theme::SPACE_SM))
                    .child(self.render_sidebar(cx))
                    // The splitters are the gaps between the islands.
                    .child(div().w(theme::scaled(theme::SPACE_SM)).flex_none())
                    .when(self.show_nav, |this| {
                        this.child(self.render_nav_tree(cx)).child(
                            splitter("nav-splitter", self.resizing_nav, &p).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.resizing_nav = true;
                                    cx.notify();
                                }),
                            ),
                        )
                    })
                    .child(
                        v_flex()
                            .id("workspace")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .relative()
                            .overflow_hidden()
                            .child(match self.dock.clone().filter(|_| !self.tabs.is_empty()) {
                                // Tabs live in the dock: drag one by its
                                // title to split the workspace.
                                Some(dock) => div().flex_1().min_h_0().child(dock).into_any_element(),
                                None => self.render_empty_state(cx).into_any_element(),
                            })
                            .children(island_corners(&p)),
                    )
                    .when_some(
                        self.ai_chat.clone().filter(|_| self.show_ai),
                        |this, chat| {
                            this.child(
                                splitter("ai-splitter", self.resizing_ai, &p)
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                        this.resizing_ai = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .w(px(self.ai_width))
                                    .h_full()
                                    .flex_none()
                                    .relative()
                                    .overflow_hidden()
                                    .child(chat)
                                    .children(island_corners(&p)),
                            )
                        },
                    ),
            )
    }

    /// The full-window hint shown while database files are dragged over
    /// the window: a veil plus a dashed card telling the user the drop is
    /// welcome. Purely visual — no ids, no hitboxes — so the drop itself
    /// keeps flowing to the shell's `on_drop`.
    fn render_drop_hint(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let sqlite = DbType::Sqlite;
        div()
            .absolute()
            // Pinned insets — see the shell comment: auto insets let the
            // element slip to its static position (below the window) in
            // drag frames.
            .top_0()
            .left_0()
            .size_full()
            .bg(p.background.opacity(0.55))
            .flex()
            .items_center()
            .justify_center()
            .child(
                v_flex()
                    .items_center()
                    .gap_2()
                    .px(theme::scaled(theme::SPACE_3XL))
                    .py(theme::scaled(theme::SPACE_2XL))
                    .bg(p.card)
                    .border_2()
                    .border_dashed()
                    .border_color(p.primary.opacity(0.65))
                    .rounded(px(theme::RADIUS_LG))
                    .shadow_lg()
                    .child(
                        svg()
                            .path(sqlite.brand_icon())
                            .size(theme::scaled(36.))
                            .flex_none()
                            .text_color(rgb(sqlite.brand_color())),
                    )
                    .child(
                        div()
                            .text_size(theme::scaled(theme::TEXT_XL))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.foreground)
                            .child(tr!("app.drop_here")),
                    )
                    .child(
                        div()
                            .text_size(theme::scaled(theme::TEXT_MD))
                            .text_color(p.muted_fg)
                            .child("SQLite: .db · .sqlite · .sqlite3 · .db3"),
                    ),
            )
    }
}

/// Settings dialog: interface scale (font / UI size) chooser.
impl DataBridge {
    /// "Drop table?" confirmation — same backdrop + occluding-card pattern
    /// as the settings dialog.
    fn render_drop_dialog(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui::FontWeight;
        use gpui_component::button::{Button, ButtonVariants};
        use gpui_component::Disableable;
        let p = theme::palette(cx);
        let Some(pending) = self.pending_drop.as_ref() else {
            return div();
        };
        let what = if pending.meta.kind == NodeKind::View {
            "view"
        } else {
            "table"
        };
        let name = format!("{}.{}", pending.schema, pending.meta.name);
        let running = pending.running;
        let error = pending.error.clone();

        let backdrop = div()
            .id("drop-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(p.overlay)
            .on_click(cx.listener(|this, _, _, cx| {
                if !this.pending_drop.as_ref().is_some_and(|p| p.running) {
                    this.cancel_drop(cx);
                }
            }));

        let card = v_flex()
            .id("drop-dialog")
            .absolute()
            .left_1_2()
            .top_1_2()
            .mt(px(-90.))
            .ml(px(-210.))
            .w(theme::scaled(420.))
            .occlude()
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .rounded(px(theme::RADIUS_LG))
            .shadow_lg()
            .overflow_hidden()
            .child(
                v_flex()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .text_size(theme::scaled(theme::TEXT_XL))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                Icon::new(IconName::TriangleAlert)
                                    .size(theme::scaled(theme::ICON_LG))
                                    .text_color(p.destructive),
                            )
                            .child(tr!("app.drop_title", what = what)),
                    )
                    .child(
                        div()
                            .text_size(theme::scaled(theme::TEXT_MD))
                            .text_color(p.muted_fg)
                            .child(tr!("app.drop_body", name = name)),
                    )
                    .when_some(error, |this, e| {
                        this.child(
                            div()
                                .px_2()
                                .py(theme::scaled(theme::SPACE_SM))
                                .rounded(px(theme::RADIUS_XS))
                                .bg(p.conn_err.opacity(0.1))
                                .text_size(theme::scaled(theme::TEXT_MD))
                                .text_color(p.conn_err)
                                .child(e),
                        )
                    }),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(p.border)
                    .child(
                        Button::new("drop-cancel")
                            .ghost()
                            .label(tr!("common.cancel"))
                            .disabled(running)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_drop(cx))),
                    )
                    .child(
                        Button::new("drop-confirm")
                            .danger()
                            .label(if running { tr!("app.dropping") } else { tr!("app.drop") })
                            .disabled(running)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.confirm_drop(window, cx)
                            })),
                    ),
            );

        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(backdrop)
            .child(card)
    }

    fn render_settings_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui::FontWeight;
        let p = theme::palette(cx);
        let tab = self.settings_tab;

        let mut tabs = v_flex()
            .flex_none()
            .w(theme::scaled(180.))
            .gap_1()
            .p_2()
            .border_r_1()
            .border_color(p.border)
            .bg(p.toolbar);
        for (t, icon, label) in [
            (SettingsTab::Interface, Icon::new(IconName::Settings), t!("settings.tab_interface")),
            (SettingsTab::Colors, Icon::new(IconName::Palette), t!("settings.tab_colors")),
            (SettingsTab::Keyboard, Icon::empty().path("icons/keyboard.svg"), t!("settings.tab_keyboard")),
            (SettingsTab::Updates, Icon::empty().path("icons/refresh-cw.svg"), t!("update.section")),
        ] {
            let active = t == tab;
            tabs = tabs.child(
                h_flex()
                    .id(SharedString::from(format!("settings-tab-{t:?}")))
                    .h(theme::scaled(theme::CONTROL_H + 4.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .rounded(px(theme::RADIUS_XS))
                    .cursor_pointer()
                    .text_size(theme::scaled(theme::TEXT_MD))
                    .text_color(if active { p.foreground } else { p.muted_fg })
                    .when(active, |d| d.bg(p.accent).font_weight(FontWeight::MEDIUM))
                    .hover(move |st| st.bg(p.accent))
                    .child(icon.size_4().text_color(if active { p.primary } else { p.muted_fg }))
                    .child(label.into_owned())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_tab = t;
                        cx.notify();
                    })),
            );
        }

        let body = match tab {
            SettingsTab::Interface => self.render_settings_interface(cx).into_any_element(),
            SettingsTab::Colors => self.render_settings_colors(window, cx).into_any_element(),
            SettingsTab::Keyboard => self.render_settings_keyboard(cx).into_any_element(),
            SettingsTab::Updates => v_flex()
                .gap_2()
                .child(settings_section(t!("update.section").into_owned(), &p))
                .child(self.render_update_settings(cx))
                .into_any_element(),
        };

        // Click on the backdrop closes the dialog. The backdrop and the
        // card are SIBLINGS under a transparent layer so clicks inside
        // the card never bubble into the backdrop (same pattern as the
        // record editor modal in workspace.rs).
        let backdrop = div()
            .id("settings-backdrop")
            .absolute()
            // Pinned insets — see the shell comment on drag-frame layout.
            .top_0()
            .left_0()
            .size_full()
            .bg(p.overlay)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_settings = false;
                cx.notify();
            }));

        let card = v_flex()
            .id("settings-dialog")
            .w(theme::scaled(720.))
            .h(theme::scaled(560.))
            .max_w(gpui::relative(0.94))
            .max_h(gpui::relative(0.9))
            // BlockMouse: clicks over the card never count as backdrop
            // clicks (see the record editor modal in workspace.rs).
            .occlude()
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .rounded(px(theme::RADIUS_LG))
            .shadow_lg()
            .overflow_hidden()
            .child(
                h_flex()
                    .flex_none()
                    .h(theme::scaled(theme::TOOLBAR_H + 8.))
                    .items_center()
                    .px_4()
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .flex_1()
                            .text_size(theme::scaled(theme::TEXT_XL))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!("settings.title").into_owned()),
                    )
                    .child(
                        Button::new("settings-close")
                            .ghost()
                            .icon(Icon::new(IconName::Close))
                            .tooltip(keymap::with_shortcut(t!("common.close"), "app.settings", cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_settings = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(tabs)
                    .child(
                        div()
                            .id("settings-body")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .p_4()
                            .child(body),
                    ),
            );

        // Transparent event-passing layer: the backdrop handles outside
        // clicks, the card is centered on top as an in-flow sibling.
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(backdrop)
            .child(card)
    }

    /// Settings → Colors: every palette token of the current theme mode with
    /// a picker (swatch + popover with hex / HSL), its hex value and a
    /// reset. A change applies at once (`theme::reapply`) and is saved.
    fn render_settings_colors(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
        let dark = cx.theme().is_dark();
        if self.color_pickers_dark != Some(dark) {
            self.color_pickers_dark = Some(dark);
            self.color_subs.clear();
            let pal = theme::palette(cx);
            let mut pickers = Vec::new();
            for &token in theme::TOKENS {
                let mut probe = pal;
                let value = probe.token_mut(token).map(|c| *c).unwrap_or_default();
                let state = cx.new(|cx| ColorPickerState::new(window, cx).default_value(value));
                self.color_subs.push(cx.subscribe_in(
                    &state,
                    window,
                    move |this, _, ev: &ColorPickerEvent, window, cx| {
                        let ColorPickerEvent::Change(color) = ev;
                        crate::ui::colors::set(token, *color, dark, cx);
                        this.colors_changed(window, cx);
                    },
                ));
                pickers.push((token, state));
            }
            self.color_pickers = pickers;
        }

        let p = theme::palette(cx);
        let mut body = v_flex().gap_3().child(
            h_flex()
                .items_start()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(settings_section(
                            if dark { t!("colors.title_dark") } else { t!("colors.title_light") }.into_owned(),
                            &p,
                        ))
                        .child(
                            div()
                                .text_size(theme::scaled(theme::TEXT_SM))
                                .text_color(p.muted_fg)
                                .child(t!("colors.hint").into_owned()),
                        ),
                )
                .child(
                    Button::new("colors-reset-all")
                        .outline()
                        .icon(Icon::empty().path("icons/undo-2.svg"))
                        .label(t!("colors.reset_all").into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            crate::ui::colors::reset_all(dark, cx);
                            this.color_pickers_dark = None;
                            this.colors_changed(window, cx);
                        })),
                ),
        );
        for (group, tokens) in crate::ui::colors::GROUPS {
            let mut rows = v_flex().gap(theme::scaled(theme::SPACE_2XS));
            for &token in *tokens {
                let Some((_, state)) = self.color_pickers.iter().find(|(t, _)| *t == token) else {
                    continue;
                };
                let custom = crate::ui::colors::get(token, dark, cx).is_some();
                let mut probe = p;
                let hex = probe.token_mut(token).map(|c| crate::ui::colors::to_hex(*c)).unwrap_or_default();
                let reset_state = state.clone();
                let label_key = format!("color.{token}");
                let label = rust_i18n::t!(&label_key).into_owned();
                rows = rows.child(
                    h_flex()
                        .h(theme::scaled(theme::CONTROL_H + 4.))
                        .items_center()
                        .gap_2()
                        .child(ColorPicker::new(state))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(theme::scaled(theme::TEXT_MD))
                                .text_color(p.foreground)
                                .when(custom, |d| d.font_weight(FontWeight::MEDIUM))
                                .child(label),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(theme::scaled(theme::TEXT_XS))
                                .font_family(theme::MONO_FONT)
                                .text_color(p.muted_fg)
                                .child(format!("{token}  {hex}")),
                        )
                        .child(
                            div()
                                .flex_none()
                                .w(theme::scaled(theme::CONTROL_H))
                                .when(custom, |d| {
                                    d.child(
                                        Button::new(SharedString::from(format!("color-reset-{token}")))
                                            .ghost()
                                            .icon(Icon::empty().path("icons/undo-2.svg"))
                                            .tooltip(t!("colors.reset").into_owned())
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                crate::ui::colors::set(token, None, dark, cx);
                                                if let Some(c) = crate::ui::colors::builtin(token, dark) {
                                                    reset_state.update(cx, |s, cx| s.set_value(c, window, cx));
                                                }
                                                this.colors_changed(window, cx);
                                            })),
                                    )
                                }),
                        ),
                );
            }
            body = body
                .child(settings_section(t!(*group).into_owned(), &p))
                .child(rows);
        }
        body
    }

    /// A color was set or reset: repaint everything with it and save.
    fn colors_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        theme::reapply(Some(window), cx);
        crate::ui::settings::persist(cx);
        cx.notify();
    }

    /// Settings → Interface: scale, theme, language.
    fn render_settings_interface(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::ui::settings::{Language, UiScale};
        use gpui::ClickEvent;
        let p = theme::palette(cx);
        let scale = crate::ui::settings::current(cx);
        let dark = cx.theme().is_dark();

        let mut scales = v_flex().gap_2();
        for s in UiScale::ALL {
            scales = scales.child(
                settings_option(format!("scale-{}", s.key()), s.label(), format!("{}%", s.percent()), s == scale, &p)
                    .on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
                        crate::ui::settings::set(s, Some(window), cx);
                        cx.notify();
                    })),
            );
        }

        let mut themes = h_flex().gap_2();
        for (mode, icon, label) in [
            (ThemeMode::Light, IconName::Sun, t!("settings.theme_light")),
            (ThemeMode::Dark, IconName::Moon, t!("settings.theme_dark")),
        ] {
            let active = mode.is_dark() == dark;
            themes = themes.child(
                settings_option(format!("theme-{}", mode.is_dark()), label.into_owned(), String::new(), active, &p)
                    .child(Icon::new(icon).size_4().text_color(p.muted_fg))
                    .on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
                        theme::set(mode, window, cx);
                        cx.notify();
                    })),
            );
        }

        // "System" first, then every language; three per row.
        let choice = crate::ui::settings::language_choice(cx);
        let options: Vec<(Option<Language>, String, String)> = std::iter::once((
            None,
            t!("settings.language_system").into_owned(),
            Language::system().label().to_string(),
        ))
        .chain(Language::ALL.into_iter().map(|l| (Some(l), l.label().to_string(), String::new())))
        .collect();
        let mut langs = v_flex().gap_2();
        for row in options.chunks(3) {
            let mut line = h_flex().gap_2();
            for (l, label, hint) in row.iter().cloned() {
                let id = format!("lang-{}", l.map_or("system", Language::key));
                line = line.child(
                    settings_option(id, label, hint, l == choice, &p).on_click(cx.listener(
                        move |_, _: &ClickEvent, _, cx| {
                            crate::ui::settings::set_language(l, cx);
                            cx.notify();
                        },
                    )),
                );
            }
            for _ in row.len()..3 {
                line = line.child(div().flex_1());
            }
            langs = langs.child(line);
        }

        v_flex()
            .gap_2()
            .child(settings_section(t!("settings.scale").into_owned(), &p))
            .child(scales)
            .child(settings_section(t!("settings.theme").into_owned(), &p))
            .child(themes)
            .child(settings_section(t!("settings.language").into_owned(), &p))
            .child(langs)
    }

    /// Settings → Keyboard: the preset, every command with its keys, and
    /// the way into `keymap.json`.
    fn render_settings_keyboard(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui::ClickEvent;
        let p = theme::palette(cx);
        let preset = keymap::preset(cx);
        let mac = cx.platform_info().is_mac();

        let mut presets = h_flex().gap_2();
        for pr in keymap::Preset::ALL {
            presets = presets.child(
                settings_option(format!("keys-{}", pr.key()), pr.label().into(), String::new(), pr == preset, &p)
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        keymap::set_preset(pr, cx);
                        cx.notify();
                    })),
            );
        }

        let file = keymap::file_path().map(|f| f.display().to_string()).unwrap_or_default();
        let actions = h_flex()
            .gap_2()
            .items_center()
            .child(
                Button::new("keys-open")
                    .outline()
                    .icon(Icon::new(IconName::ExternalLink))
                    .label(t!("keys.open_file").into_owned())
                    .tooltip(file)
                    .on_click(cx.listener(|_, _, _, cx| keymap::open_file(cx))),
            )
            .child(
                Button::new("keys-reload")
                    .ghost()
                    .icon(Icon::new(IconName::Redo2))
                    .label(t!("keys.reload").into_owned())
                    .on_click(cx.listener(|_, _, _, cx| {
                        keymap::reload(cx);
                        cx.notify();
                    })),
            );

        let errors: Vec<String> = cx
            .try_global::<keymap::Keymap>()
            .map(|k| k.errors().cloned().collect())
            .unwrap_or_default();

        let mut list = v_flex().gap_1();
        let mut scope = None;
        for cmd in keymap::COMMANDS {
            if scope != Some(cmd.scope) {
                scope = Some(cmd.scope);
                list = list.child(div().pt_2().child(settings_section(t!(cmd.scope.title_key()).into_owned(), &p)));
            }
            let keys = keymap::keys_for(cmd, cx);
            let custom = keymap::is_overridden(cmd, cx);
            let mut chips = h_flex().flex_none().gap_1().items_center();
            if keys.is_empty() {
                chips = chips.child(div().text_color(p.muted_fg).child("—"));
            }
            for k in &keys {
                chips = chips.child(kbd(keymap::display(k, mac), &p));
            }
            list = list.child(
                h_flex()
                    .min_h(theme::scaled(theme::CONTROL_H + 4.))
                    .px_2()
                    .gap_3()
                    .items_center()
                    .rounded(px(theme::RADIUS_XS))
                    .hover(move |st| st.bg(p.accent))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(theme::scaled(theme::TEXT_MD))
                                    .text_color(p.foreground)
                                    .child(t!(cmd.label_key()).into_owned()),
                            )
                            .child(
                                div()
                                    .text_size(theme::scaled(theme::TEXT_XS))
                                    .font_family(theme::MONO_FONT)
                                    .text_color(p.muted_fg)
                                    .child(cmd.id),
                            ),
                    )
                    .when(custom, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .px_1p5()
                                .rounded(px(theme::RADIUS_XS))
                                .bg(p.accent)
                                .text_size(theme::scaled(theme::TEXT_XS))
                                .text_color(p.primary)
                                .child(t!("keys.custom").into_owned()),
                        )
                    })
                    .child(chips),
            );
        }

        v_flex()
            .gap_2()
            .child(settings_section(t!("keys.preset").into_owned(), &p))
            .child(presets)
            .child(
                div()
                    .text_size(theme::scaled(theme::TEXT_SM))
                    .text_color(p.muted_fg)
                    .child(t!("keys.file_hint").into_owned()),
            )
            .child(actions)
            .when(!errors.is_empty(), |this| {
                let mut block = v_flex()
                    .gap_1()
                    .p_2()
                    .rounded(px(theme::RADIUS_SM))
                    .border_1()
                    .border_color(p.conn_err)
                    .text_size(theme::scaled(theme::TEXT_SM))
                    .text_color(p.conn_err)
                    .child(t!("keys.errors").into_owned());
                for e in errors {
                    block = block.child(div().font_family(theme::MONO_FONT).child(e));
                }
                this.child(block)
            })
            .child(list)
    }
}

/// Which page of the Settings dialog is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Interface,
    Colors,
    Keyboard,
    Updates,
}

/// One selectable option of the Settings dialog; `hint` sits right-aligned
/// in muted text.
fn settings_option(id: String, label: String, hint: String, active: bool, p: &theme::Palette) -> gpui::Stateful<gpui::Div> {
    let p = *p;
    h_flex()
        .id(SharedString::from(id))
        .flex_1()
        .min_w_0()
        .h(theme::scaled(theme::CONTROL_H + 8.))
        .items_center()
        .gap_2()
        .px_3()
        .rounded(px(theme::RADIUS_SM))
        .cursor_pointer()
        .border_1()
        .border_color(if active { p.primary } else { p.border })
        .bg(if active { p.accent } else { gpui::transparent_black() })
        .hover(move |st| st.bg(p.accent))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(theme::scaled(theme::TEXT_MD))
                .text_color(p.foreground)
                .child(label),
        )
        .child(
            div()
                .text_size(theme::scaled(theme::TEXT_SM))
                .text_color(p.muted_fg)
                .child(hint),
        )
        .when(active, |this| {
            this.child(Icon::new(IconName::Check).size_4().text_color(p.primary))
        })
}

fn settings_section(title: String, p: &theme::Palette) -> gpui::Div {
    div()
        .pt_1()
        .text_size(theme::scaled(theme::TEXT_SM))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(p.muted_fg)
        .child(title)
}

/// A key cap: `Ctrl+Enter`.
fn kbd(text: String, p: &theme::Palette) -> gpui::Div {
    div()
        .flex_none()
        .px_1p5()
        .py(px(1.))
        .rounded(px(theme::RADIUS_XS))
        .border_1()
        .border_color(p.border)
        .bg(p.background)
        .text_size(theme::scaled(theme::TEXT_SM))
        .font_family(theme::MONO_FONT)
        .text_color(p.foreground)
        .child(text)
}

/// Round an island whose content paints edge to edge (the dock, the AI
/// chat): gpui clips `overflow_hidden` to a rectangle, so the corners are
/// covered instead — a frame-colored ring whose inner edge is the island's
/// rounded outline (clipped by the island to its corners), then the
/// hairline. Both are last children without ids: no hitbox, the mouse
/// reaches the content under them.
fn island_corners(p: &theme::Palette) -> [gpui::Div; 2] {
    let r = theme::RADIUS_LG;
    [
        div()
            .absolute()
            .top(px(-r))
            .left(px(-r))
            .right(px(-r))
            .bottom(px(-r))
            .border(px(r))
            .border_color(p.background)
            .rounded(px(2. * r)),
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .border_1()
            .border_color(p.toolbar_border)
            .rounded(px(r)),
    ]
}

/// The draggable gap between two islands: empty until hovered or dragged,
/// then a short accent handle.
fn splitter(id: &'static str, active: bool, p: &theme::Palette) -> gpui::Stateful<gpui::Div> {
    let accent = p.primary;
    div()
        .id(id)
        .group(id)
        .w(theme::scaled(theme::SPACE_SM))
        .h_full()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_col_resize()
        .child(
            div()
                .w(px(2.))
                .h(theme::scaled(48.))
                .rounded_full()
                .when(active, |this| this.bg(accent))
                .group_hover(id, move |s| s.bg(accent)),
        )
}

/// The starter query of a table. Names come from introspection and are
/// always quoted (keywords, mixed case), per dialect.
fn select_template(t: DbType, schema: &str, name: &str) -> String {
    if t.engine() == Engine::Redis {
        // redis-cli lines: the table is a SCAN pattern in database `dbN`.
        let db = schema.strip_prefix("db").unwrap_or(schema);
        let bare = !name.is_empty()
            && !name.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'));
        let arg = if bare {
            name.to_string()
        } else {
            format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
        };
        return format!("SELECT {db}\nSCAN 0 MATCH {arg} COUNT 100");
    }
    let quote = |s: &str| match t.engine() {
        Engine::MySql => format!("`{}`", s.replace('`', "``")),
        Engine::ClickHouse => format!("`{}`", s.replace('\\', "\\\\").replace('`', "\\`")),
        _ => format!("\"{}\"", s.replace('"', "\"\"")),
    };
    format!("SELECT *\nFROM {}.{}\nLIMIT 100;", quote(schema), quote(name))
}

/// The "New table" starter statement per SQL dialect; `None` for stores
/// without SQL DDL. The schema name comes from introspection and is quoted
/// per dialect; the user edits the text before running it.
fn create_table_template(t: DbType, schema: &str) -> Option<String> {
    let sql = match t.engine() {
        // OLAP engines on the MySQL protocol need a key model and a
        // distribution; plain MySQL DDL fails there.
        Engine::MySql if matches!(t, DbType::StarRocks | DbType::Doris) => format!(
            "CREATE TABLE `{}`.new_table (\n    \
             id BIGINT NOT NULL,\n    \
             name VARCHAR(255) NOT NULL,\n    \
             created_at DATETIME NOT NULL\n\
             ) {} KEY (id)\n\
             DISTRIBUTED BY HASH(id);",
            schema.replace('`', "``"),
            if t == DbType::StarRocks { "PRIMARY" } else { "UNIQUE" }
        ),
        Engine::Sqlite => "CREATE TABLE new_table (\n    \
             id INTEGER PRIMARY KEY AUTOINCREMENT,\n    \
             name TEXT NOT NULL,\n    \
             created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP\n);"
            .to_string(),
        Engine::Postgres => format!(
            "CREATE TABLE \"{}\".new_table (\n    \
             id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,\n    \
             name TEXT NOT NULL,\n    \
             created_at TIMESTAMPTZ NOT NULL DEFAULT now()\n);",
            schema.replace('"', "\"\"")
        ),
        Engine::MySql => format!(
            "CREATE TABLE `{}`.new_table (\n    \
             id BIGINT AUTO_INCREMENT PRIMARY KEY,\n    \
             name VARCHAR(255) NOT NULL,\n    \
             created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP\n);",
            schema.replace('`', "``")
        ),
        Engine::ClickHouse => format!(
            "CREATE TABLE `{}`.new_table (\n    \
             id UInt64,\n    \
             name String,\n    \
             created_at DateTime DEFAULT now()\n\
             ) ENGINE = MergeTree\n\
             ORDER BY id;",
            schema.replace('\\', "\\\\").replace('`', "\\`")
        ),
        // CQL: the partition key is the primary key's first column.
        Engine::Cassandra => format!(
            "CREATE TABLE \"{}\".new_table (\n    \
             id uuid PRIMARY KEY,\n    \
             name text,\n    \
             created_at timestamp\n);",
            schema.replace('"', "\"\"")
        ),
        Engine::Mongo | Engine::Redis => return None,
    };
    Some(sql)
}

#[cfg(test)]
mod template_tests {
    use super::*;

    #[test]
    fn templates_follow_the_engine() {
        let cockroach = create_table_template(DbType::CockroachDb, "public").unwrap();
        assert!(cockroach.starts_with("CREATE TABLE \"public\".new_table"));
        let tidb = create_table_template(DbType::TiDb, "shop").unwrap();
        assert!(tidb.contains("AUTO_INCREMENT"));
        let starrocks = create_table_template(DbType::StarRocks, "olap").unwrap();
        assert!(starrocks.contains("PRIMARY KEY (id)") && starrocks.contains("DISTRIBUTED BY"));
        let doris = create_table_template(DbType::Doris, "olap").unwrap();
        assert!(doris.contains("UNIQUE KEY (id)"));
        assert!(create_table_template(DbType::FerretDb, "db").is_none());
        assert_eq!(select_template(DbType::SingleStore, "a", "b"), "SELECT *\nFROM `a`.`b`\nLIMIT 100;");
        assert_eq!(
            select_template(DbType::Valkey, "db2", "user:*"),
            "SELECT 2\nSCAN 0 MATCH user:* COUNT 100"
        );
        assert!(create_table_template(DbType::Redis, "db0").is_none());
        assert!(create_table_template(DbType::ScyllaDb, "ks").unwrap().contains("id uuid PRIMARY KEY"));
        assert_eq!(select_template(DbType::Cassandra, "ks", "t"), "SELECT *
FROM \"ks\".\"t\"
LIMIT 100;");
    }
}
