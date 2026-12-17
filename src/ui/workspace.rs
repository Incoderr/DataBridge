use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Animation, AnimationExt as _, ease_out_quint};
use gpui::{
    canvas, AnyElement, App, ClickEvent, ClipboardItem, Context, DispatchPhase, Div, Entity,
    FontWeight, Hsla, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Anchor, ParentElement, Render, SharedString, Stateful, Styled, Subscription, Window, div, px,
    svg,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputState};
use gpui_component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_component::table::{Column, ColumnSort, DataTable, TableDelegate, TableState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{Disableable, Icon, IconName, Sizable, Size, h_flex, v_flex};

use crate::core::model::{
    csv_line, group_digits, parse_cell, total_label, CellChange, ColumnKind,
    ColumnMeta, ConnectionStatus, DbConnection, DocNode, Row, RowQuery, TableMeta, TableRef, Value,
};
use crate::core::session::SessionHandle;
use crate::ui::theme;

mod documents;
mod filter;
use documents::{DocEdit, DocEditor};
use filter::FilterRow;

pub const PAGE: u64 = 50;

/// Rows the table tab's Chart view reads (with the grid's filters and
/// sort): enough for a meaningful aggregate, small enough for any driver.
pub const CHART_ROWS: u64 = 5000;

#[derive(Clone)]
pub enum TabKind {
    /// The paged records grid of a table/view.
    Records(Arc<TableMeta>),
    /// The Supabase-style relationships canvas for the whole schema.
    Diagram,
    /// The SQL editor (Stage 5), optionally seeded with starter text
    /// (the tr!("common.new_table") template).
    Sql(Option<String>),
    /// Redis Pub/Sub: listen to channels, publish to them.
    PubSub,
}

#[derive(Clone)]
pub struct OpenTab {
    pub id: String,
    pub schema: String,
    pub kind: TabKind,
}

// ---------------- Delegate: data source of the records grid ----------------

pub struct RecordsDelegate {
    conn: DbConnection,
    session: SessionHandle,
    #[allow(dead_code)]
    pub schema: String,
    table: Arc<TableMeta>,
    cols: Vec<Column>,
    pub rows: Vec<Row>,
    /// Full documents of the page (document stores), parallel to `rows`.
    /// Shared: renders take a cheap handle instead of cloning the page.
    pub docs: Option<Arc<Vec<DocNode>>>,
    pub loading: bool,
    pub error: Option<String>,
    pub page: u64,
    pub total: u64,
    /// `false` while `total` is a statistics estimate (`Page::exact`).
    pub exact: bool,
    pub elapsed_ms: u32,
    pub load_id: u64,
    /// Filters + sort of the grid (filter bar, header sort icons); sent
    /// with every page request.
    pub query: RowQuery,
    /// The selected row, shared with `RecordsView` (which syncs it from
    /// `TableState` on every render). The crate's own selection overlay paints
    /// OVER the cell contents, so we draw the solid background in `render_tr`.
    sel: Rc<Cell<Option<usize>>>,
    /// The owning view — the row context menu dispatches into it.
    view: Option<gpui::WeakEntity<RecordsView>>,
}

/// What a row context-menu entry asks `RecordsView` to do.
#[derive(Clone, Copy)]
enum RowAction {
    Edit,
    Duplicate,
    Insert,
    CopyTsv,
    CopyJson,
    Delete,
}

fn column_min_width(c: &ColumnMeta) -> f32 {
    match c.kind {
        ColumnKind::Json => 240.,
        ColumnKind::Text => 165.,
        ColumnKind::Date => 195.,
        ColumnKind::Uuid => 260.,
        ColumnKind::Binary => 120.,
        ColumnKind::Float => 132.,
        ColumnKind::Int => 100.,
        ColumnKind::Bool => 72.,
    }
}

/// The grid's columns: the fixed row-number column plus one per table
/// column. Ordered kinds get the header sort icon; `sort` marks the
/// active one.
fn grid_columns(table: &TableMeta, sort: &Option<(String, bool)>) -> Vec<Column> {
    let mut cols = vec![Column::new("#", "#").width(px(44.)).fixed_left()];
    for c in &table.columns {
        let col = Column::new(c.name.clone(), c.name.clone()).width(px(column_min_width(c)));
        let col = match sort {
            Some((name, desc)) if *name == c.name => col.sort(if *desc {
                ColumnSort::Descending
            } else {
                ColumnSort::Ascending
            }),
            // json / binary have no ordering in every dialect.
            _ if matches!(c.kind, ColumnKind::Json | ColumnKind::Binary) => col,
            _ => col.sortable(),
        };
        cols.push(col);
    }
    cols
}

impl RecordsDelegate {
    /// The table this grid shows — replaced when a page reports new
    /// columns (schemaless sources); `RecordsView` follows it.
    pub fn table(&self) -> &Arc<TableMeta> {
        &self.table
    }

    /// Adopt driver-reported columns (`Page::columns`); a no-op when they
    /// match what the grid already has.
    fn set_columns(&mut self, columns: Vec<ColumnMeta>) -> bool {
        let same = columns.len() == self.table.columns.len()
            && columns
                .iter()
                .zip(&self.table.columns)
                .all(|(a, b)| a.name == b.name && a.type_ == b.type_);
        if same {
            return false;
        }
        let mut meta = (*self.table).clone();
        meta.columns = columns;
        self.table = Arc::new(meta);
        self.cols = grid_columns(&self.table, &self.query.sort);
        true
    }

    /// More rows after this page: by the total, or — while the total is
    /// only an estimate — whenever the page came back full.
    pub fn has_next(&self) -> bool {
        (self.page + 1) * PAGE < self.total || (!self.exact && self.rows.len() as u64 == PAGE)
    }

    pub fn new(
        conn: DbConnection,
        session: SessionHandle,
        schema: String,
        table: Arc<TableMeta>,
        sel: Rc<Cell<Option<usize>>>,
    ) -> Self {
        let cols = grid_columns(&table, &None);
        let total = table.row_count;
        Self {
            conn,
            session,
            schema,
            table,
            cols,
            rows: Vec::new(),
            docs: None,
            loading: false,
            error: None,
            page: 0,
            total,
            exact: true,
            elapsed_ms: 0,
            view: None,
            load_id: 0,
            query: RowQuery::default(),
            sel,
        }
    }

    /// Stretch the data columns so the grid fills `avail_w` px of width.
    /// Columns never shrink below their minimum; extra space is distributed
    /// proportionally (mirrors a "fill viewport" data grid).
    pub fn relayout(&mut self, avail_w: f32) {
        const ROW_NO_W: f32 = 44.0;
        // render_last_empty_col (12px) + slack for borders/scrollbar.
        const CHROME: f32 = 16.0;
        let usable = avail_w - ROW_NO_W - CHROME;
        let mins: Vec<f32> = self.table.columns.iter().map(column_min_width).collect();
        let sum: f32 = mins.iter().sum();
        if sum <= 0.0 || usable <= sum {
            return;
        }
        let scale = usable / sum;
        let mut used = 0.0;
        let last = self.cols.len() - 1;
        for (i, min) in mins.iter().enumerate() {
            let w = if i == last { usable - used } else { (min * scale).floor() };
            used += w;
            self.cols[i + 1].width = px(w);
        }
    }

    pub fn stop(&mut self) {
        self.loading = false;
        self.load_id += 1;
        self.sel.set(None);
    }

    /// Fetch the current page through the session (stale-guarded by load_id).
    pub fn load(&mut self, cx: &mut Context<TableState<Self>>) {
        if self.conn.status != ConnectionStatus::Connected {
            self.error = Some(tr!("ws.not_active").into());
            cx.notify();
            return;
        }
        self.loading = true;
        self.error = None;
        self.load_id += 1;
        let cur_id = self.load_id;
        cx.notify();
        let table = TableRef::of(&self.table);
        let offset = self.page * PAGE;
        let rx = self.session.fetch_rows(table, self.query.clone(), offset, PAGE);
        cx.spawn(async move |this, cx| {
            let result = rx.await;
            this.update(cx, |state, cx| {
                let d = state.delegate_mut();
                let mut widened = false;
                if d.load_id == cur_id {
                    match result {
                        Ok(Ok(page)) => {
                            widened = page.columns.is_some_and(|c| d.set_columns(c));
                            d.rows = page.rows;
                            d.docs = page.documents.map(Arc::new);
                            d.total = page.total;
                            d.exact = page.exact;
                            d.elapsed_ms = page.elapsed_ms;
                            d.error = None;
                        }
                        Ok(Err(e)) => {
                            d.error = Some(e.message().to_string());
                        }
                        // The session end went away mid-flight (app teardown):
                        // nothing to apply — just stop the spinner.
                        Err(_) => {}
                    }
                    d.loading = false;
                    // New page fetched: drop the stale row selection, like the
                    // web version's `setSelectedRow(null)` on rows change.
                    d.sel.set(None);
                    if widened {
                        // New column set: let the table rebuild its columns.
                        state.refresh(cx);
                    }
                    state.clear_selection(cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn prev_page(&mut self, cx: &mut Context<TableState<Self>>) {
        if self.page > 0 {
            self.page -= 1;
            self.load(cx);
        }
    }

    pub fn next_page(&mut self, cx: &mut Context<TableState<Self>>) {
        if self.has_next() {
            self.page += 1;
            self.load(cx);
        }
    }
}

impl TableDelegate for RecordsDelegate {
    fn columns_count(&self, _: &App) -> usize {
        self.cols.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        self.cols[col_ix].clone()
    }

    fn loading(&self, _: &App) -> bool {
        self.loading
    }

    /// Header sort icon: the database orders the rows (server side, over
    /// the whole table — not just this page); back to page 1.
    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        let Some(c) = col_ix.checked_sub(1).and_then(|i| self.table.columns.get(i)) else {
            return;
        };
        self.query.sort = match sort {
            ColumnSort::Default => None,
            ColumnSort::Ascending => Some((c.name.clone(), false)),
            ColumnSort::Descending => Some((c.name.clone(), true)),
        };
        // Keep our column list in step with the table's own sort state
        // (a later `refresh` rebuilds the header from it).
        for (i, col) in self.cols.iter_mut().enumerate().skip(1) {
            if col.sort.is_some() {
                col.sort = Some(if i == col_ix { sort } else { ColumnSort::Default });
            }
        }
        self.page = 0;
        self.load(cx);
    }


    fn render_tr(
        &mut self,
        row_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        let p = theme::palette(cx);
        div()
            .id(("row", row_ix))
            .when(self.sel.get() == Some(row_ix), |this| this.bg(p.table_selected))
    }

    /// Right-click on a row: edit / duplicate / copy / delete. Writes that
    /// need a stable identity (edit, delete) are disabled without a PK.
    fn context_menu(
        &mut self,
        row_ix: usize,
        menu: PopupMenu,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> PopupMenu {
        let Some(view) = self.view.clone() else {
            return menu;
        };
        if row_ix >= self.rows.len() {
            return menu;
        }
        let has_pk = self.table.columns.iter().any(|c| c.primary_key);
        let item = |label: SharedString, icon: Icon, enabled: bool, action: RowAction| {
            let view = view.clone();
            PopupMenuItem::new(label)
                .icon(icon)
                .disabled(!enabled)
                .on_click(move |_, window, cx| {
                    view.update(cx, |v, cx| v.row_action(row_ix, action, window, cx))
                        .ok();
                })
        };
        menu.item(item(
            tr!("ws.edit_row"),
            Icon::empty().path("icons/pencil.svg"),
            has_pk,
            RowAction::Edit,
        ))
        .item(item(tr!("ws.dup_row"), Icon::new(IconName::Copy), true, RowAction::Duplicate))
        .item(item(tr!("ws.new_row"), Icon::new(IconName::Plus), true, RowAction::Insert))
        .separator()
        .item(item(tr!("ws.copy_row"), Icon::new(IconName::Copy), true, RowAction::CopyTsv))
        .item(item(
            tr!("ws.copy_json"),
            Icon::new(IconName::Copy),
            true,
            RowAction::CopyJson,
        ))
        .separator()
        .item(item(
            tr!("ws.delete_row_menu"),
            Icon::empty().path("icons/trash.svg"),
            has_pk,
            RowAction::Delete,
        ))
    }

    fn render_th(
        &mut self,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let p = theme::palette(cx);
        if col_ix == 0 {
            return div()
                .text_size(theme::scaled(theme::TEXT_XS))
                .text_color(p.muted_fg)
                .child("#")
                .into_any_element();
        }
        let c = &self.table.columns[col_ix - 1];
        let mut name = div().flex_1().min_w_0().truncate().child(c.name.clone());
        if c.primary_key {
            name = name.font_weight(FontWeight::SEMIBOLD);
        }
        h_flex()
            .w_full()
            .gap_1()
            .items_center()
            .overflow_x_hidden()
            .child(name)
            .when(c.primary_key, |this| {
                this.child(
                    div()
                        .px(theme::scaled(theme::SPACE_XS))
                        .rounded(px(theme::RADIUS_2XS))
                        .text_size(theme::scaled(theme::TEXT_XS))
                        .bg(p.primary.opacity(0.2))
                        .text_color(p.primary)
                        .child("PK"),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(theme::MONO_FONT)
                    .text_size(theme::scaled(theme::TEXT_XS))
                    .text_color(theme::kind_color(&c.kind, &p))
                    .child(c.type_.to_string()),
            )
            .into_any_element()
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let p = theme::palette(cx);
        let selected = self.sel.get() == Some(row_ix);
        if col_ix == 0 {
            let n = self.page * PAGE + row_ix as u64 + 1;
            return div()
                .font_family(theme::MONO_FONT)
                .text_size(theme::scaled(theme::TEXT_XS))
                .text_color(if selected { p.primary_fg } else { p.muted_fg })
                .child(n.to_string())
                .into_any_element();
        }
        let c = &self.table.columns[col_ix - 1];
        // Safe row access: a live table may have changed since introspection.
        let v = self.rows.get(row_ix).and_then(|r| r.get(col_ix - 1));
        cell_value(v, c, &p, selected).into_any_element()
    }
}

/// Colored cell content; mirrors `CellValue` of the web version. Selected
/// rows render white-on-blue, so every cell switches to the primary fg.
fn cell_value(v: Option<&Value>, c: &ColumnMeta, p: &theme::Palette, selected: bool) -> AnyElement {
    let fg = if selected { p.primary_fg } else { p.muted_fg };
    let null = |fg: Hsla| {
        div()
            .font_family(theme::MONO_FONT)
            .italic()
            .text_size(theme::scaled(theme::TEXT_MD))
            .text_color(fg.opacity(0.55))
            .child(if c.nullable { "null" } else { "NULL" })
            .into_any_element()
    };
    let Some(v) = v else {
        return null(fg);
    };
    let (color, body): (Hsla, String) = match v {
        Value::Null => return null(fg),
        Value::Int(i) => (p.number, i.to_string()),
        Value::Float(f) => (p.number, format!("{f:.2}")),
        Value::Bool(b) => (p.keyword, b.to_string()),
        Value::Bytes(_) => (p.comment, v.display()),
        Value::Str(s) => match c.kind {
            ColumnKind::Json => (p.json, s.clone()),
            ColumnKind::Date => (p.date, s.clone()),
            ColumnKind::Uuid => (p.uuid, s.clone()),
            ColumnKind::Binary => (p.comment, s.clone()),
            // Numbers can arrive as strings (e.g. DECIMAL): no quotes.
            ColumnKind::Float | ColumnKind::Int => (p.number, s.clone()),
            ColumnKind::Bool => (p.keyword, s.clone()),
            _ => (p.string, format!("\"{s}\"")),
        },
    };
    div()
        .font_family(theme::MONO_FONT)
        .text_size(theme::scaled(theme::TEXT_MD))
        .text_color(if selected { p.primary_fg } else { color })
        .min_w_0()
        .truncate()
        .child(body)
        .into_any_element()
}

// ---------------- Simplified record editor ----------------

/// Which write the modal is performing.
enum EditorMode {
    /// New row: every column editable, empty inputs.
    Insert,
    /// Update the selected row: only changed cells are sent.
    Update { row: Row, row_no: u64 },
    /// Delete confirmation for the selected row.
    Delete { row: Row, row_no: u64 },
}

/// Choices for one foreign-key column of the editor: values of the
/// referenced column, labelled with the target's first text column.
struct FkLookup {
    target: String,
    loading: bool,
    error: Option<String>,
    /// (value to put into the input, menu label).
    options: Arc<Vec<(SharedString, SharedString)>>,
}

/// How many referenced rows the FK picker offers.
const FK_OPTIONS: u64 = 200;

struct EditorState {
    mode: EditorMode,
    /// Per column: the FK picker when the column is a foreign key.
    fk: Vec<Option<FkLookup>>,
    /// One input per table column (prefilled for updates).
    inputs: Vec<Entity<InputState>>,
    /// Which inputs render read-only (PK / binary on update).
    locked: Vec<bool>,
    error: Option<String>,
    saving: bool,
    save_id: u64,
}

// ---------------- RecordsView: chrome around the table ----------------

pub struct RecordsView {
    conn: DbConnection,
    schema: String,
    table: Arc<TableMeta>,
    /// Handle to the root app view — used to open the settings dialog.
    app: gpui::WeakEntity<crate::ui::app::DataBridge>,
    state: Entity<TableState<RecordsDelegate>>,
    show_detail: bool,
    detail_height: f32,
    resizing_detail: bool,
    /// The floating pager is slid down into its tab.
    pager_hidden: bool,
    resize_start_y: f32,
    resize_start_h: f32,
    /// Export to CSV: progress / outcome shown next to the export icon.
    export_status: Option<String>,
    exporting: bool,
    /// Stale guard of the export task (bumped to cancel).
    export_id: u64,
    /// The filter bar (conditions are applied by the driver).
    show_filter: bool,
    filter_rows: Vec<FilterRow>,
    filter_error: Option<String>,
    copied_cell: Option<usize>,
    /// Selected row shared with the delegate; synced from `TableState` on
    /// every render of this view.
    sel: Rc<Cell<Option<usize>>>,
    last_sel: Option<usize>,
    /// Last width reported for the table area (drives column stretching).
    last_table_w: f32,
    /// The simplified record editor modal, when open.
    editor: Option<EditorState>,
    /// Stale guard of the editor's FK lookups (bumped per open / close).
    fk_gen: u64,
    /// Document stores: JSON (cards) instead of the grid.
    doc_view: bool,
    /// Expanded paths of the document trees (`"<row>/<key>/…"`).
    doc_open: std::collections::HashSet<String>,
    /// The JSON view's virtual list (variable-height cards).
    doc_list: gpui::ListState,
    /// The documents page `doc_list` was last reset for.
    doc_list_src: Option<Arc<Vec<DocNode>>>,
    /// The whole-document editor modal, when open.
    doc_editor: Option<DocEditor>,
    /// Chart view: the table's rows (first `CHART_ROWS`, grid filters and
    /// sort applied) as a chart — no SQL needed. Loaded when switched on
    /// and on Reload; `chart_id` is its stale guard.
    chart_view: bool,
    chart: Entity<crate::ui::chart::ChartPanel>,
    chart_id: u64,
    chart_loading: bool,
    chart_error: Option<String>,
    /// Rows the chart was built from and whether the table has more.
    chart_rows: (usize, bool),
    _obs: Subscription,
}

impl RecordsView {
    pub fn new(
        conn: DbConnection,
        session: SessionHandle,
        schema: String,
        table: Arc<TableMeta>,
        app: gpui::WeakEntity<crate::ui::app::DataBridge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let sel: Rc<Cell<Option<usize>>> = Rc::new(Cell::new(None));
        let delegate = RecordsDelegate::new(
            conn.clone(),
            session,
            schema.clone(),
            table.clone(),
            sel.clone(),
        );
        let state = cx.new(|cx| {
            TableState::new(delegate, window, cx)
                .row_selectable(true)
                .col_selectable(false)
                .col_resizable(true)
        });
        let view = cx.entity().downgrade();
        state.update(cx, |s, cx| {
            s.delegate_mut().view = Some(view);
            s.delegate_mut().load(cx);
        });
        crate::ui::query::settle_stripes(&state, window, cx);
        // Follow column changes reported by the driver (schemaless
        // sources): adopt the new meta, re-stretch the columns, and patch
        // the app's schema tree so other views (tabs, AI, completion) see it.
        let obs = cx.observe(&state, |this, state, cx| {
            let table = state.read(cx).delegate().table().clone();
            if !Arc::ptr_eq(&table, &this.table) {
                this.table = table.clone();
                this.last_table_w = 0.0;
                if let Some(app) = this.app.upgrade() {
                    app.update(cx, |app, cx| app.patch_table_meta(table, cx));
                }
            }
            this.sync_doc_list(cx);
            cx.notify()
        });
        Self {
            conn,
            schema,
            table,
            app,
            state,
            show_detail: false,
            detail_height: 190.0,
            resizing_detail: false,
            pager_hidden: false,
            resize_start_y: 0.0,
            resize_start_h: 190.0,
            export_status: None,
            exporting: false,
            export_id: 0,
            show_filter: false,
            filter_rows: Vec::new(),
            filter_error: None,
            copied_cell: None,
            sel,
            last_sel: None,
            last_table_w: 0.0,
            editor: None,
            fk_gen: 0,
            doc_view: true,
            doc_open: Default::default(),
            // Overdraw: a few cards beyond the viewport stay laid out, so
            // fast scrolling does not show blank gaps.
            doc_list: gpui::ListState::new(0, gpui::ListAlignment::Top, px(600.)),
            doc_list_src: None,
            doc_editor: None,
            chart_view: false,
            chart: cx.new(|_| crate::ui::chart::ChartPanel::new()),
            chart_id: 0,
            chart_loading: false,
            chart_error: None,
            chart_rows: (0, false),
            _obs: obs,
        }
    }

    /// Switch the Chart view on (loading its rows) or off.
    fn show_chart_view(&mut self, on: bool, cx: &mut Context<Self>) {
        self.chart_view = on;
        if on {
            self.load_chart(cx);
        }
        cx.notify();
    }

    /// Fetch up to `CHART_ROWS` rows with the grid's current filters and
    /// sort and hand them to the chart (stale-guarded by `chart_id`).
    fn load_chart(&mut self, cx: &mut Context<Self>) {
        self.chart_id += 1;
        let id = self.chart_id;
        self.chart_loading = true;
        self.chart_error = None;
        let (rx, fallback_cols) = {
            let d = self.state.read(cx).delegate();
            let table = TableRef::of(&self.table);
            (d.session.fetch_rows(table, d.query.clone(), 0, CHART_ROWS), self.table.columns.clone())
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = rx.await;
            let _ = this.update(cx, |v, cx| {
                if v.chart_id != id {
                    return;
                }
                v.chart_loading = false;
                match res {
                    Ok(Ok(page)) => {
                        let more = page.total > page.rows.len() as u64;
                        v.chart_rows = (page.rows.len(), more);
                        let cols = page.columns.unwrap_or(fallback_cols);
                        let rows = Rc::new(page.rows);
                        v.chart.update(cx, |c, cx| c.set_result(cols, rows, cx));
                    }
                    Ok(Err(e)) => v.chart_error = Some(e.message().to_string()),
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The Chart view: its controls, then the plot (or why there is none).
    fn render_chart_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::palette(cx);
        let has_chart = self.chart.read(cx).has_chart();
        let controls = self.chart.update(cx, |c, cx| c.controls(cx));
        let (n, more) = self.chart_rows;
        let note = if self.chart_loading {
            Some(tr!("ai.chart_loading"))
        } else if more {
            Some(tr!("chart.sample", n = group_digits(n as u64)))
        } else {
            None
        };
        let message = |text: SharedString, color: Hsla| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(theme::scaled(theme::TEXT_MD))
                .text_color(color)
                .child(text)
                .into_any_element()
        };
        let body = if let Some(e) = self.chart_error.clone() {
            message(e.into(), p.conn_err)
        } else if self.chart_loading && n == 0 {
            message(tr!("ai.chart_loading"), p.muted_fg)
        } else if n == 0 {
            message(tr!("chart.nothing"), p.muted_fg)
        } else if !has_chart {
            message(tr!("chart.no_numbers"), p.muted_fg)
        } else {
            self.chart.clone().into_any_element()
        };
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .h(theme::scaled(theme::TOOLBAR_H))
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .border_b_1()
                    .border_color(p.toolbar_border)
                    .child(controls)
                    .when_some(note, |t, note| {
                        t.child(
                            div()
                                .flex_none()
                                .text_size(theme::scaled(theme::TEXT_XS))
                                .text_color(p.muted_fg)
                                .child(note),
                        )
                    }),
            )
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    /// Paint-time callback: the table area reports its laid-out width and the
    /// columns are stretched to fill it (never below their minimum widths).
    fn sync_table_width(&mut self, w: f32, cx: &mut Context<Self>) {
        if (w - self.last_table_w).abs() < 1.0 {
            return;
        }
        self.last_table_w = w;
        self.state.update(cx, |s, cx| {
            s.delegate_mut().relayout(w);
            s.refresh(cx);
            cx.notify();
        });
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| s.delegate_mut().load(cx));
        if self.chart_view {
            self.load_chart(cx);
        }
    }

    /// The selected row's full data (from the current page).
    fn selected_row(&self, cx: &App) -> Option<(usize, Row)> {
        let ix = self.state.read(cx).selected_row()?;
        let row = self.state.read(cx).delegate().rows.get(ix)?.clone();
        Some((ix, row))
    }

    /// True when the table has at least one primary-key column — update
    /// and delete need a stable row identity.
    fn has_pk(&self) -> bool {
        self.table.columns.iter().any(|c| c.primary_key)
    }

    /// The pk cells of a row, in column order — the row's identity for
    /// UPDATE/DELETE.
    fn pk_cells(&self, row: &Row) -> Vec<CellChange> {
        self.table
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| c.primary_key)
            .filter_map(|(i, c)| {
                row.get(i).map(|v| CellChange::new(c.name.clone(), c.kind, v.clone()))
            })
            .collect()
    }

    /// A row context-menu entry (see `RecordsDelegate::context_menu`).
    /// Edit / delete first select the clicked row — the editor works on
    /// the selection, like the toolbar buttons.
    fn row_action(
        &mut self,
        row_ix: usize,
        action: RowAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.state.read(cx).delegate().rows.get(row_ix).cloned() else {
            return;
        };
        let editing = self.editor.is_some() || self.doc_editor.is_some();
        if self.has_docs(cx) && !editing {
            match action {
                RowAction::Edit => {
                    self.state.update(cx, |s, cx| s.set_selected_row(row_ix, cx));
                    return self.open_doc_editor(DocEdit::Edit(row_ix), window, cx);
                }
                RowAction::Duplicate => return self.open_doc_editor(DocEdit::Duplicate(row_ix), window, cx),
                RowAction::Insert => return self.open_doc_editor(DocEdit::New, window, cx),
                _ => {}
            }
        }
        match action {
            RowAction::Edit | RowAction::Delete if !editing => {
                self.state.update(cx, |s, cx| s.set_selected_row(row_ix, cx));
                if matches!(action, RowAction::Edit) {
                    self.open_update(window, cx);
                } else {
                    self.open_delete(cx);
                }
            }
            RowAction::Insert if !editing => self.open_insert(window, cx),
            RowAction::Duplicate if !editing => {
                self.open_insert(window, cx);
                // Prefill everything but the identity: generated / key
                // columns must get fresh values, binary is not editable.
                if let Some(editor) = self.editor.as_ref() {
                    for (i, c) in self.table.columns.iter().enumerate() {
                        if c.auto_increment || c.primary_key || c.kind == ColumnKind::Binary {
                            continue;
                        }
                        let raw = row.get(i).map(|v| v.edit_string()).unwrap_or_default();
                        editor.inputs[i].update(cx, |s, cx| s.set_value(raw, window, cx));
                    }
                }
            }
            RowAction::CopyTsv => {
                let line = row.iter().map(|v| v.edit_string()).collect::<Vec<_>>().join("\t");
                cx.write_to_clipboard(ClipboardItem::new_string(line));
            }
            RowAction::CopyJson => {
                let json = row_to_json(&self.table.columns, &row);
                cx.write_to_clipboard(ClipboardItem::new_string(json));
            }
            _ => {} // a modal is already open
        }
    }

    /// Open the simplified editor for a new row.
    fn open_insert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_docs(cx) {
            return self.open_doc_editor(DocEdit::New, window, cx);
        }
        let inputs = self
            .table
            .columns
            .iter()
            .map(|c| {
                let col = c.clone();
                cx.new(|cx| {
                    let mut s = InputState::new(window, cx);
                    let hint = if col.auto_increment {
                        "auto"
                    } else if col.has_default {
                        "default"
                    } else if !col.nullable {
                        "required"
                    } else {
                        "null"
                    };
                    if hint != "null" {
                        s.set_placeholder(hint, window, cx);
                    }
                    s
                })
            })
            .collect();
        // Identity columns are database-generated on insert.
        let locked = self
            .table
            .columns
            .iter()
            .map(|c| c.auto_increment || c.kind == ColumnKind::Binary)
            .collect();
        self.editor = Some(EditorState {
            mode: EditorMode::Insert,
            inputs,
            locked,
            error: None,
            saving: false,
            save_id: 0,
            fk: Vec::new(),
        });
        self.load_fk_options(cx);
        cx.notify();
    }

    /// Open the simplified editor on the selected row.
    fn open_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ix, row)) = self.selected_row(cx) else {
            return;
        };
        if self.has_docs(cx) {
            return self.open_doc_editor(DocEdit::Edit(ix), window, cx);
        }
        let row_no = self.state.read(cx).delegate().page * PAGE + ix as u64 + 1;
        let inputs = self
            .table
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let raw = row.get(i).map(|v| v.edit_string()).unwrap_or_default();
                let hint = if c.nullable { "" } else { "required" };
                cx.new(|cx| {
                    let mut s = InputState::new(window, cx);
                    if !hint.is_empty() {
                        s.set_placeholder("required", window, cx);
                    }
                    s.set_value(raw, window, cx);
                    s
                })
            })
            .collect();
        // Identity is fixed on update; binary columns are not editable.
        let locked = self
            .table
            .columns
            .iter()
            .map(|c| c.primary_key || c.kind == ColumnKind::Binary)
            .collect();
        self.editor = Some(EditorState {
            mode: EditorMode::Update { row, row_no },
            inputs,
            locked,
            error: None,
            saving: false,
            save_id: 0,
            fk: Vec::new(),
        });
        self.load_fk_options(cx);
        cx.notify();
    }

    /// Open the delete confirmation for the selected row.
    fn open_delete(&mut self, cx: &mut Context<Self>) {
        let Some((ix, row)) = self.selected_row(cx) else {
            return;
        };
        let row_no = self.state.read(cx).delegate().page * PAGE + ix as u64 + 1;
        self.editor = Some(EditorState {
            mode: EditorMode::Delete { row, row_no },
            inputs: Vec::new(),
            locked: Vec::new(),
            error: None,
            saving: false,
            save_id: 0,
            fk: Vec::new(),
        });
        cx.notify();
    }

    fn close_editor(&mut self, cx: &mut Context<Self>) {
        self.editor = None;
        self.fk_gen += 1;
        cx.notify();
    }

    /// FK picker data for the open editor: this table's FK edges
    /// (`list_relations`), then up to [`FK_OPTIONS`] rows of each referenced
    /// table. Targets resolve through the app's schema tree; every step is
    /// stale-guarded by `fk_gen`.
    fn load_fk_options(&mut self, cx: &mut Context<Self>) {
        self.fk_gen += 1;
        let fk_load = self.fk_gen;
        let session = self.state.read(cx).delegate().session.clone();
        let rx = session.list_relations(&self.schema);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(relations)) = rx.await else {
                return; // no picker — the plain inputs still work
            };
            this.update(cx, |v, cx| v.start_fk_lookups(fk_load, relations, session, cx))
                .ok();
        })
        .detach();
    }

    fn start_fk_lookups(
        &mut self,
        fk_load: u64,
        relations: Vec<crate::core::model::Relation>,
        session: SessionHandle,
        cx: &mut Context<Self>,
    ) {
        if fk_load != self.fk_gen {
            return;
        }
        let schema = self.schema.clone();
        let schemas = match self.app.upgrade() {
            Some(app) => app.read(cx).schemas.clone(),
            None => return,
        };
        let Some(sch) = schemas.iter().find(|s| s.name == schema) else {
            return;
        };
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        editor.fk = (0..self.table.columns.len()).map(|_| None).collect();
        for rel in relations.iter().filter(|r| r.from_table == self.table.name) {
            let Some(col_ix) = self.table.columns.iter().position(|c| c.name == rel.from_column)
            else {
                continue;
            };
            if editor.fk[col_ix].is_some() {
                continue; // first edge wins for multi-FK columns
            }
            let Some(target) = sch.tables.iter().find(|t| t.name == rel.to_table).cloned() else {
                continue;
            };
            let Some(to_ix) = target.columns.iter().position(|c| c.name == rel.to_column) else {
                continue;
            };
            // Label: the target's first text column other than the key.
            let label_ix = target
                .columns
                .iter()
                .enumerate()
                .position(|(i, c)| i != to_ix && c.kind == ColumnKind::Text);
            editor.fk[col_ix] = Some(FkLookup {
                target: target.name.clone(),
                loading: true,
                error: None,
                options: Arc::new(Vec::new()),
            });
            let rx = session.fetch_rows(TableRef::of(&target), RowQuery::default(), 0, FK_OPTIONS);
            cx.spawn(async move |this, cx| {
                let result = rx.await;
                this.update(cx, |v, cx| {
                    if fk_load != v.fk_gen {
                        return;
                    }
                    let Some(fk) = v
                        .editor
                        .as_mut()
                        .and_then(|e| e.fk.get_mut(col_ix))
                        .and_then(|f| f.as_mut())
                    else {
                        return;
                    };
                    fk.loading = false;
                    match result {
                        Ok(Ok(page)) => {
                            let options = page
                                .rows
                                .iter()
                                .filter_map(|row| {
                                    let value = row.get(to_ix)?.edit_string();
                                    let label = match label_ix.and_then(|i| row.get(i)) {
                                        Some(l) => format!("{value} — {}", l.display()),
                                        None => value.clone(),
                                    };
                                    Some((value.into(), label.into()))
                                })
                                .collect();
                            fk.options = Arc::new(options);
                        }
                        Ok(Err(e)) => fk.error = Some(e.message().to_string()),
                        Err(_) => {}
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    /// Collect + validate the modal's inputs into typed cells. For
    /// updates only the changed columns come back; for inserts the
    /// provided ones (empty-and-nullable columns fall back to defaults).
    fn collect_changes(&self, editor: &EditorState, cx: &App) -> Result<Vec<CellChange>, String> {
        let original: Option<&Row> = match &editor.mode {
            EditorMode::Update { row, .. } => Some(row),
            _ => None,
        };
        let mut changes = Vec::new();
        for (i, c) in self.table.columns.iter().enumerate() {
            if c.primary_key && original.is_some() {
                continue; // pk is fixed on update
            }
            if c.kind == ColumnKind::Binary {
                continue; // not editable
            }
            let raw = editor.inputs[i].read(cx).value().to_string();
            // Insert: empty inputs fall back to what the database would do
            // itself — identity (auto_increment), DEFAULT values, or NULL.
            // Only genuinely required columns must be filled.
            if original.is_none()
                && raw.trim().is_empty()
                && (c.nullable || c.auto_increment || c.has_default)
            {
                continue;
            }
            let value = parse_cell(c, &raw)?;
            let unchanged = original.is_some_and(|row| {
                row.get(i).is_some_and(|old| *old == value)
            });
            if !unchanged {
                changes.push(CellChange::new(c.name.clone(), c.kind, value));
            }
        }
        Ok(changes)
    }

    /// Save the modal: INSERT or UPDATE through the session, then reload
    /// the page (stale-guarded by `save_id`). Immutable reads happen
    /// first, the mutation of the editor state last — keeps the borrow
    /// checker happy.
    fn save_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // ---- immutable phase: validate + collect ----
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let changes = match self.collect_changes(editor, cx) {
            Ok(c) => c,
            Err(e) => {
                self.editor.as_mut().map(|ed| ed.error = Some(e));
                cx.notify();
                return;
            }
        };
        let (table, pk, is_update) = match &editor.mode {
            EditorMode::Insert => {
                if changes.is_empty() {
                    self.editor.as_mut().map(|ed| ed.error = Some(tr!("ws.fill_one").into()));
                    cx.notify();
                    return;
                }
                (TableRef::of(&self.table), Vec::new(), false)
            }
            EditorMode::Update { row, .. } => {
                if changes.is_empty() {
                    self.close_editor(cx);
                    return; // nothing changed
                }
                (TableRef::of(&self.table), self.pk_cells(row), true)
            }
            EditorMode::Delete { .. } => return,
        };
        let session = self.state.read(cx).delegate().session.clone();

        // ---- mutation phase: flag the in-flight save ----
        let id = self
            .editor
            .as_mut()
            .map(|ed| {
                ed.saving = true;
                ed.save_id += 1;
                ed.error = None;
                ed.save_id
            })
            .unwrap_or(0);
        cx.notify();

        let rx = if is_update {
            session.update_row(table, pk, changes)
        } else {
            session.insert_row(table, changes)
        };
        let view = cx.entity();
        cx.spawn_in(window, async move |_, cx| {
            let result = rx.await;
            cx.update(|_window, cx| {
                view.update(cx, |v, cx| {
                    let Some(editor) = v.editor.as_mut() else {
                        return;
                    };
                    if editor.save_id != id {
                        return; // a newer save superseded this one
                    }
                    editor.saving = false;
                    match result {
                        Ok(Ok(_)) => {
                            v.editor = None;
                            v.reload(cx);
                        }
                        Ok(Err(e)) => editor.error = Some(e.message().to_string()),
                        Err(_) => editor.error = Some(tr!("common.save_cancelled").into()),
                    }
                    cx.notify();
                })
            })
            .ok();
        })
        .detach();
    }

    /// Delete the confirmed row through the session, then reload.
    fn confirm_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // ---- immutable phase ----
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let EditorMode::Delete { ref row, .. } = editor.mode else {
            return;
        };
        let pk = self.pk_cells(row);
        if pk.is_empty() {
            self.editor.as_mut().map(|ed| ed.error = Some(tr!("ws.no_pk").into()));
            cx.notify();
            return;
        }
        let table = TableRef::of(&self.table);
        let session = self.state.read(cx).delegate().session.clone();

        // ---- mutation phase ----
        let id = self
            .editor
            .as_mut()
            .map(|ed| {
                ed.saving = true;
                ed.save_id += 1;
                ed.error = None;
                ed.save_id
            })
            .unwrap_or(0);
        cx.notify();

        let rx = session.delete_row(table, pk);
        let view = cx.entity();
        cx.spawn_in(window, async move |_, cx| {
            let result = rx.await;
            cx.update(|_window, cx| {
                view.update(cx, |v, cx| {
                    let Some(editor) = v.editor.as_mut() else {
                        return;
                    };
                    if editor.save_id != id {
                        return;
                    }
                    editor.saving = false;
                    match result {
                        Ok(Ok(_)) => {
                            v.editor = None;
                            v.reload(cx);
                        }
                        Ok(Err(e)) => editor.error = Some(e.message().to_string()),
                        Err(_) => editor.error = Some(tr!("ws.delete_cancelled").into()),
                    }
                    cx.notify();
                })
            })
            .ok();
        })
        .detach();
    }

    /// The simplified record editor modal (insert / update / delete).
    /// Rendered as an overlay on top of the grid — pinned insets per the
    /// absolute-overlay gotcha in AGENTS.md.
    fn render_editor(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::palette(cx);
        let Some(editor) = self.editor.as_ref() else {
            return div().into_any_element();
        };
        let saving = editor.saving;
        let (title, sub): (String, String) = match &editor.mode {
            EditorMode::Insert => (
                format!("{} · {}", tr!("ws.new_row_title"), self.table.name),
                tr!("ws.insert_hint").into(),
            ),
            EditorMode::Update { row_no, .. } => (
                format!("{} · {}", tr!("ws.edit_row_title", n = row_no), self.table.name),
                tr!("ws.update_hint").into(),
            ),
            EditorMode::Delete { row_no, .. } => (
                format!("{} · {}", tr!("ws.delete_row_title", n = row_no), self.table.name),
                tr!("ws.delete_hint").into(),
            ),
        };
        let is_delete = matches!(editor.mode, EditorMode::Delete { .. });
        let is_update = matches!(editor.mode, EditorMode::Update { .. });

        // The fields form (not rendered for the delete confirmation).
        let fields = if is_delete {
            v_flex().into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .px_4()
                .py_2()
                .gap(theme::scaled(theme::SPACE_LG))
                .children(
                    self.table
                        .columns
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            let locked = editor.locked.get(i).copied().unwrap_or(false);
                            let fk = editor.fk.get(i).and_then(|f| f.as_ref());
                            let fk_hint = fk.map(|f| {
                                if f.error.is_some() {
                                    tr!("ws.fk_unavailable", target = f.target).to_string()
                                } else {
                                    format!("→ {}", f.target)
                                }
                            });
                            // A key whose type *says* AUTO_INCREMENT but that the
                            // database does not generate (SQLite keeps MySQL's
                            // keyword as part of the type name): explain why
                            // the field is still required.
                            let fake_auto = c.primary_key && !c.auto_increment && {
                                let t = c.type_.to_ascii_lowercase();
                                t.contains("auto_increment") || t.contains("autoincrement")
                            };
                            let picker = fk.filter(|_| !locked).map(|f| {
                                let options = f.options.clone();
                                let input = editor.inputs[i].clone();
                                Button::new(("fk-pick", i))
                                    .ghost()
                                    .icon(IconName::ChevronDown)
                                    .loading(f.loading)
                                    .disabled(f.loading || options.is_empty())
                                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                                        let mut menu = menu.scrollable(true).max_h(px(320.));
                                        for (value, label) in options.iter() {
                                            let input = input.clone();
                                            let value = value.clone();
                                            menu = menu.item(PopupMenuItem::new(label.clone()).on_click(
                                                move |_, window, cx| {
                                                    input.update(cx, |s, cx| {
                                                        s.set_value(value.clone(), window, cx)
                                                    });
                                                },
                                            ));
                                        }
                                        menu
                                    })
                            });
                            h_flex()
                                .id(("f", i))
                                .items_center()
                                .gap(theme::scaled(theme::SPACE_LG))
                                .child(
                                    v_flex()
                                        .w(theme::scaled(170.))
                                        .flex_none()
                                        .gap(theme::scaled(theme::SPACE_2XS))
                                        .child(
                                            h_flex()
                                                .gap(theme::scaled(theme::SPACE_XS))
                                                .items_center()
                                                .child(
                                                    div()
                                                        .text_size(theme::scaled(theme::TEXT_MD))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(p.foreground)
                                                        .min_w_0()
                                                        .truncate()
                                                        .child(c.name.clone()),
                                                )
                                                .when(c.primary_key, |t| t.child(
                                                    div()
                                                        .px(theme::scaled(theme::SPACE_XS))
                                                        .rounded(px(theme::RADIUS_2XS))
                                                        .text_size(theme::scaled(theme::TEXT_XS))
                                                        .bg(p.primary.opacity(0.2))
                                                        .text_color(p.primary)
                                                        .child("PK"),
                                                ))
                                                .when(c.nullable, |t| t.child(
                                                    div()
                                                        .text_size(theme::scaled(theme::TEXT_XS))
                                                        .text_color(p.muted_fg)
                                                        .child("null?"),
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(theme::scaled(theme::TEXT_XS))
                                                .font_family(theme::MONO_FONT)
                                                .text_color(theme::kind_color(&c.kind, &p))
                                                .min_w_0()
                                                .truncate()
                                                .child(c.type_.clone()),
                                        )
                                        .when(fake_auto, |t| {
                                            t.child(
                                                div()
                                                    .text_size(theme::scaled(theme::TEXT_XS))
                                                    .text_color(p.conn_err)
                                                    .child(
                                                        tr!("ws.sqlite_autoinc"),
                                                    ),
                                            )
                                        })
                                        .when_some(fk_hint, |t, hint| {
                                            t.child(
                                                div()
                                                    .text_size(theme::scaled(theme::TEXT_XS))
                                                    .text_color(p.primary)
                                                    .min_w_0()
                                                    .truncate()
                                                    .child(hint),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            Input::new(&editor.inputs[i])
                                                .large()
                                                .h(theme::scaled(38.))
                                                .disabled(locked),
                                        ),
                                )
                                .when_some(picker, |t, picker| t.child(picker))
                        })
                        .collect::<Vec<_>>(),
                )
                .into_any_element()
        };

        // Backdrop click cancels (never while a save is in flight). The
        // backdrop and the card are SIBLINGS under a transparent layer:
        // clicks inside the card must never bubble into the backdrop.
        let backdrop = div()
            .id("editor-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(p.overlay)
            .cursor_pointer()
            .when(!saving, |t| {
                t.on_click(cx.listener(|this, _, _, cx| this.close_editor(cx)))
            });

        let card = v_flex()
            .id("record-editor")
            .absolute()
            .top_1_2()
            .left_1_2()
            // Rough optical centering: pull the card back by half its size.
            .mt(px(-300.))
            .ml(px(-320.))
            .w(theme::scaled(640.))
            // BlockMouse: clicks over the card never count as backdrop
            // clicks — the card's hitbox cuts the backdrop out of the
            // hover set (see `Hitbox::is_hovered` / `hit_test`).
            .occlude()
            .max_h(px(640.))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .rounded(px(theme::RADIUS_LG))
            .shadow_lg()
            .overflow_hidden()
            // header
            .child(
                v_flex()
                    .flex_none()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .text_size(theme::scaled(theme::TEXT_XL))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.foreground)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(theme::scaled(theme::TEXT_SM))
                            .text_color(p.muted_fg)
                            .child(sub),
                    ),
            )
            .child(fields)
            // footer
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(theme::scaled(theme::TEXT_MD))
                            .text_color(p.conn_err)
                            .truncate()
                            .when_some(editor.error.clone(), |t, e| t.child(e)),
                    )
                    .child(
                        Button::new("editor-cancel")
                            .ghost()
                            .label(tr!("common.cancel"))
                            .disabled(saving)
                            .on_click(cx.listener(|this, _, _, cx| this.close_editor(cx))),
                    )
                    .child(if is_delete {
                        Button::new("editor-confirm")
                            .danger()
                            .label(if saving { tr!("ws.deleting") } else { tr!("ws.delete_row") })
                            .disabled(saving)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.confirm_delete(window, cx);
                            }))
                            .into_any_element()
                    } else {
                        Button::new("editor-save")
                            .primary()
                            .label(if saving {
                                tr!("common.saving").to_string()
                            } else if is_update {
                                tr!("ws.save_changes").to_string()
                            } else {
                                tr!("ws.insert_row").to_string()
                            })
                            .disabled(saving)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_editor(window, cx);
                            }))
                            .into_any_element()
                    }),
            );

        // Transparent event-passing layer (no id → no hitbox of its own):
        // the backdrop handles outside clicks, the card sits on top.
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(backdrop)
            .child(card)
            .into_any_element()
    }

    /// Export every row matching the grid's filter/sort to a CSV file:
    /// the save dialog, then pages of `EXPORT_PAGE` through the session
    /// until a short page ends it. Clicking again while it runs cancels
    /// (stale-guarded by `export_id`). UTF-8 with a BOM (Excel).
    pub fn export_csv(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const EXPORT_PAGE: u64 = 1000;
        self.export_id += 1;
        let id = self.export_id;
        if self.exporting {
            self.exporting = false;
            self.export_status = Some(tr!("ws.export_cancelled").into());
            cx.notify();
            return;
        }
        let (session, query) = {
            let d = self.state.read(cx).delegate();
            (d.session.clone(), d.query.clone())
        };
        let table = TableRef::of(&self.table);
        let header: Vec<String> = self.table.columns.iter().map(|c| c.name.clone()).collect();
        let file_name = format!("{}.csv", self.table.name);
        cx.spawn_in(window, async move |this, cx| {
            let file = rfd::AsyncFileDialog::new()
                .add_filter("CSV", &["csv"])
                .set_title(tr!("ws.export_title"))
                .set_file_name(file_name)
                .save_file()
                .await;
            let Some(file) = file else { return };
            let path = file.path().to_path_buf();
            // Apply progress unless the export was cancelled / restarted.
            let report = |cx: &mut gpui::AsyncWindowContext, status: String, done: bool| {
                this.update(cx, |v, cx| {
                    if v.export_id != id {
                        return false;
                    }
                    v.exporting = !done;
                    v.export_status = Some(status);
                    cx.notify();
                    true
                })
                .unwrap_or(false)
            };
            if !report(cx, tr!("ws.exporting").into(), false) {
                return;
            }
            let mut out = String::from("\u{FEFF}");
            let head: Vec<Value> = header.iter().map(|h| Value::Str(h.clone())).collect();
            out.push_str(&csv_line(head.iter().map(Some)));
            out.push_str("\r\n");
            let mut offset = 0u64;
            loop {
                let rx = session.fetch_rows(table.clone(), query.clone(), offset, EXPORT_PAGE);
                let page = match rx.await {
                    Ok(Ok(page)) => page,
                    Ok(Err(e)) => {
                        report(cx, tr!("ws.export_failed", e = e.message()).to_string(), true);
                        return;
                    }
                    Err(_) => return,
                };
                // Schemaless pages project onto their own (widened) column
                // list: map each onto the header by name.
                let map: Vec<Option<usize>> = match &page.columns {
                    Some(cols) => header.iter().map(|h| cols.iter().position(|c| &c.name == h)).collect(),
                    None => (0..header.len()).map(Some).collect(),
                };
                let n = page.rows.len() as u64;
                for row in &page.rows {
                    out.push_str(&csv_line(map.iter().map(|ix| ix.and_then(|i| row.get(i)))));
                    out.push_str("\r\n");
                }
                offset += n;
                if n < EXPORT_PAGE {
                    break;
                }
                if !report(cx, format!("{} {}", tr!("ws.exporting"), group_digits(offset)), false) {
                    return;
                }
            }
            let status = match std::fs::write(&path, out) {
                Ok(()) => tr!(
                    "ws.exported",
                    n = group_digits(offset),
                    file = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()
                )
                .to_string(),
                Err(e) => tr!("ws.write_failed", path = path.display(), e = e).to_string(),
            };
            report(cx, status, true);
        })
        .detach();
        cx.notify();
    }
}

/// A small square icon button; `on_click` is normally a `cx.listener` closure.
fn icon_btn(
    id: impl Into<gpui::ElementId>,
    size: f32,
    body: impl IntoElement,
    enabled: bool,
    hover_bg: Hsla,
    active_bg: Option<Hsla>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    div()
        .id(id.into())
        .size(theme::scaled(size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_XS))
        .when(active_bg.is_some(), |this| this.bg(active_bg.unwrap()))
        .when(enabled, |this| {
            this.cursor_pointer().hover(move |s| s.bg(hover_bg))
        })
        .when(!enabled, |this| this.opacity(0.4))
        .on_click(on_click)
        .child(body)
}

impl Render for RecordsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let hover = p.tree_hover;
        let st = self.state.read(cx);
        let d = st.delegate();
        // Sync the crate's selection into our shared cell so `render_tr` can
        // paint the solid background; opening a row also reveals the detail
        // panel (web parity: `onClick={() => { setSelectedRow(ix);
        // setShowDetail(true) }}`).
        let sel_now = st.selected_row();
        let sel_changed = sel_now != self.last_sel;
        if sel_changed {
            self.last_sel = sel_now;
            self.sel.set(sel_now);
            self.copied_cell = None;
            // (Not in the JSON view: the cards already show the document.)
            let cards = self.doc_view && d.docs.is_some();
            if sel_now.is_some() && !self.show_detail && !cards {
                self.show_detail = true;
            }
        }
        let page = d.page;
        let total = d.total;
        let exact = d.exact;
        let has_next = d.has_next();
        let rows_on_page = d.rows.len();
        let loading = d.loading;
        let elapsed = d.elapsed_ms;
        let page_count = if total == 0 { 1 } else { total.div_ceil(PAGE) };
        let page_count = if exact {
            group_digits(page_count)
        } else {
            format!("~{}", group_digits(page_count.max(page + 2)))
        };
        let error = d.error.clone();
        let has_pk = self.has_pk();
        let sel_some = self.state.read(cx).selected_row().is_some();
        let editor_open = self.editor.is_some() || self.doc_editor.is_some();
        let has_docs = d.docs.is_some();
        let cards = has_docs && self.doc_view;
        let filters = d.query.filters.len();
        let exporting = self.exporting;
        // The table painted this frame's rows before the cell above
        // changed (the click happened inside it): repaint it, or the row
        // keeps the previous selection's look until the mouse moves.
        if sel_changed {
            self.state.update(cx, |_, cx| cx.notify());
        }

        let toolbar = h_flex()
            .h(theme::scaled(theme::TOOLBAR_H))
            .flex_none()
            .items_center()
            .gap_1()
            .px_2()
            .border_b_1()
            .border_color(p.toolbar_border)
            .bg(p.toolbar)
            .child(icon_btn(
                "stop",
                theme::CONTROL_H,
                svg().path("icons/stop.svg").size_4().text_color(if loading { p.conn_err } else { p.muted_fg }),
                loading,
                hover,
                None,
                cx.listener(|this, _, _, cx| {
                    this.state.update(cx, |s, cx| {
                        s.delegate_mut().stop();
                        cx.notify();
                    });
                    cx.notify();
                }),
            ))
            .child(icon_btn(
                "reload",
                theme::CONTROL_H,
                svg().path("icons/redo-2.svg").size_4().text_color(p.muted_fg),
                !loading,
                hover,
                None,
                cx.listener(|this, _, _, cx| {
                    this.export_status = None;
                    this.reload(cx);
                }),
            ))
            .child(sep(&p))
            // Simplified editor: insert / edit / delete the selected row.
            .child(icon_btn(
                "row-insert",
                theme::CONTROL_H,
                svg().path("icons/plus.svg").size_4().text_color(p.foreground),
                !editor_open,
                hover,
                None,
                cx.listener(|this, _, window, cx| this.open_insert(window, cx)),
            ))
            .child(icon_btn(
                "row-edit",
                theme::CONTROL_H,
                svg().path("icons/pencil.svg").size_4().text_color(if sel_some { p.primary } else { p.muted_fg }),
                sel_some && has_pk && !editor_open,
                hover,
                None,
                cx.listener(|this, _, window, cx| this.open_update(window, cx)),
            ))
            .child(icon_btn(
                "row-delete",
                theme::CONTROL_H,
                svg().path("icons/trash.svg").size_4().text_color(if sel_some { p.conn_err } else { p.muted_fg }),
                sel_some && has_pk && !editor_open,
                hover,
                None,
                cx.listener(|this, _, _, cx| this.open_delete(cx)),
            ))
            .child(sep(&p))
            .child(icon_btn(
                "view-data",
                theme::CONTROL_H,
                svg().path("icons/table.svg").size_4().text_color(p.foreground),
                true,
                hover,
                (!cards && !self.chart_view).then_some(p.accent),
                cx.listener(|this, _, _, cx| {
                    this.doc_view = false;
                    this.show_chart_view(false, cx);
                }),
            ))
            // Document stores: the JSON (cards) view.
            .when(has_docs, |t| {
                t.child(icon_btn(
                    "view-json",
                    theme::CONTROL_H,
                    svg().path("icons/braces.svg").size_4().text_color(p.foreground),
                    true,
                    hover,
                    (cards && !self.chart_view).then_some(p.accent),
                    cx.listener(|this, _, _, cx| {
                        this.doc_view = true;
                        this.show_chart_view(false, cx);
                    }),
                ))
            })
            // The rows as a chart (no SQL needed).
            .child(
                icon_btn(
                    "view-chart",
                    theme::CONTROL_H,
                    svg()
                        .path("icons/chart-column.svg")
                        .size_4()
                        .text_color(if self.chart_view { p.primary } else { p.foreground }),
                    true,
                    hover,
                    self.chart_view.then_some(p.accent),
                    cx.listener(|this, _, _, cx| this.show_chart_view(true, cx)),
                )
                .tooltip(|_, cx| cx.new(|_| gpui_component::tooltip::Tooltip::new(tr!("chart.title"))).into()),
            )
            .child(icon_btn(
                "sql",
                theme::CONTROL_H,
                Icon::new(IconName::SquareTerminal).size_4(),
                true,
                hover,
                None,
                cx.listener(|this, _, window, cx| {
                    // Open a SQL editor tab for this connection (the
                    // placeholder button used to be a no-op).
                    if let Some(app) = this.app.upgrade() {
                        app.update(cx, |app, cx| {
                            app.open_query_tab(window, cx);
                        });
                    }
                }),
            ))
            .child(sep(&p))
            .child(
                icon_btn(
                    "filter",
                    theme::CONTROL_H,
                    svg()
                        .path("icons/filter.svg")
                        .size_4()
                        .text_color(if filters > 0 || self.show_filter { p.primary } else { p.muted_fg }),
                    true,
                    hover,
                    self.show_filter.then_some(p.accent),
                    cx.listener(|this, _, window, cx| this.toggle_filter(window, cx)),
                )
                .tooltip(move |_, cx| {
                    let tip = if filters > 0 {
                        tr!("ws.filter_active", n = filters).to_string()
                    } else {
                        tr!("ws.filter_rows").to_string()
                    };
                    cx.new(|_| gpui_component::tooltip::Tooltip::new(tip)).into()
                }),
            )
            .child(
                icon_btn(
                    "export",
                    theme::CONTROL_H,
                    svg().path("icons/download.svg").size_4().text_color(if self.exporting { p.primary } else { p.muted_fg }),
                    true,
                    hover,
                    self.exporting.then_some(p.accent),
                    cx.listener(|this, _, window, cx| this.export_csv(window, cx)),
                )
                .tooltip(move |_, cx| {
                    let tip = if exporting { tr!("ws.cancel_export") } else { tr!("ws.export_tip") };
                    cx.new(|_| gpui_component::tooltip::Tooltip::new(tip)).into()
                }),
            )
            .when_some(self.export_status.clone(), |t, s| {
                t.child(
                    div()
                        .ml_1()
                        .max_w(theme::scaled(320.))
                        .truncate()
                        .text_size(theme::scaled(theme::TEXT_XS))
                        .text_color(p.muted_fg)
                        .child(s),
                )
            })
            .child(div().flex_1())
            .child(icon_btn(
                "detail",
                theme::CONTROL_H,
                Icon::new(IconName::Info)
                    .size_4()
                    .text_color(if self.show_detail { p.primary } else { p.muted_fg }),
                true,
                hover,
                if self.show_detail { Some(p.accent) } else { None },
                cx.listener(|this, _, _, cx| {
                    this.show_detail = !this.show_detail;
                    // Closing the row's details lets the row go too.
                    if !this.show_detail {
                        this.state.update(cx, |s, cx| s.clear_selection(cx));
                    }
                    cx.notify();
                }),
            ));

        let path_strip = h_flex()
            .h(theme::scaled(28.))
            .flex_none()
            .items_center()
            .gap(theme::scaled(theme::SPACE_SM))
            .px_3()
            .border_b_1()
            .border_color(p.toolbar_border)
            .bg(p.table_header)
            .text_size(theme::scaled(theme::TEXT_SM))
            .text_color(p.muted_fg)
            .child(self.conn.database.clone())
            .child("·")
            .child(div().text_color(p.foreground.opacity(0.8)).child(self.schema.clone()))
            .child("·")
            .child(div().text_color(p.primary).child(self.table.name.clone()))
            .child(
                div()
                    .ml_2()
                    .text_size(theme::scaled(theme::TEXT_XS))
                    .child(tr!(
                        "ws.table_summary",
                        cols = self.table.columns.len(),
                        total = group_digits(self.table.row_count)
                    )),
            );

        // Detail panel splitter (vertical resizer)
        let detail_splitter = div()
            .id("detail-splitter")
            .h(px(6.))
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_row_resize()
            .hover(move |s| s.bg(p.primary.opacity(0.35)))
            .when(self.resizing_detail, move |s| s.bg(p.primary))
            .child(div().h(px(1.)).w_full().bg(p.toolbar_border))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                this.resizing_detail = true;
                let y: f32 = e.position.y.into();
                this.resize_start_y = y;
                this.resize_start_h = this.detail_height;
                cx.notify();
            }));

        // Detail panel (selected row inspector)
        let detail: gpui::Div = if self.show_detail {
            let st = self.state.read(cx);
            let d = st.delegate();
            let sel = st.selected_row();
            let copied_cell = self.copied_cell;
            let doc_detail = match (sel, d.docs.is_some()) {
                (Some(ix), true) => Some(ix),
                _ => None,
            };
            let inner: AnyElement = match sel.and_then(|ix| d.rows.get(ix)) {
                // Document stores: the full document as a field tree.
                Some(_) if doc_detail.is_some() => {
                    let ix = doc_detail.unwrap_or_default();
                    self.render_doc_detail(ix, cx).unwrap_or_else(|| div().into_any_element())
                }
                Some(row) => div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(div().flex().flex_col().children(
                        self.table.columns.iter().enumerate().map(|(i, c)| {
                            let raw = row[i].display();
                            let is_copied = copied_cell == Some(i);
                            h_flex()
                                .id(("drow", i))
                                .h(theme::scaled(28.))
                                .flex_none()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .border_b_1()
                                .border_color(p.table_border.opacity(0.5))
                                .hover(move |s| s.bg(hover))
                                .child(
                                    h_flex()
                                        .w(theme::scaled(260.))
                                        .flex_none()
                                        .items_center()
                                        .gap(theme::scaled(theme::SPACE_SM))
                                        .border_r_1()
                                        .border_color(p.table_border.opacity(0.5))
                                        .pr_2()
                                        .when(c.primary_key, |this| {
                                            this.child(
                                                div()
                                                    .px(theme::scaled(theme::SPACE_XS))
                                                    .rounded(px(theme::RADIUS_2XS))
                                                    .text_size(theme::scaled(theme::TEXT_XS))
                                                    .bg(p.primary.opacity(0.2))
                                                    .text_color(p.primary)
                                                    .child("PK"),
                                            )
                                        })
                                        // The name wins the space: it keeps its
                                        // width (up to a cap), the type label
                                        // shrinks and truncates instead.
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .max_w(theme::scaled(150.))
                                                .text_size(theme::scaled(theme::TEXT_MD))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(p.foreground)
                                                .truncate()
                                                .child(c.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .justify_end()
                                                .text_size(theme::scaled(theme::TEXT_XS))
                                                .text_color(p.muted_fg)
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .truncate()
                                                        .child(c.type_.to_string()),
                                                ),
                                        )
                                        .when(c.nullable, |this| {
                                            this.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_size(theme::scaled(theme::TEXT_XS))
                                                    .text_color(p.muted_fg)
                                                    .child("null?"),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(cell_value(row.get(i), c, &p, false)),
                                )
                                .child(
                                    div()
                                        .id(("copy", i))
                                        .size(theme::scaled(24.))
                                        .flex()
                                        .flex_none()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(hover))
                                        .child(
                                            if is_copied {
                                                Icon::new(IconName::Check)
                                                    .size_4()
                                                    .text_color(p.conn_ok)
                                            } else {
                                                Icon::new(IconName::Copy)
                                                    .size_4()
                                                    .text_color(p.muted_fg)
                                            },
                                        )
                                        .on_click({
                                            let value = raw.clone();
                                            cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    value.clone(),
                                                ));
                                                this.copied_cell = Some(i);
                                                cx.notify();
                                                // Flash feedback like the web
                                                // version: reset after 800ms.
                                                let reset = cx
                                                    .background_executor()
                                                    .timer(std::time::Duration::from_millis(800));
                                                cx.spawn(async move |this, cx| {
                                                    reset.await;
                                                    this.update(cx, |v, cx| {
                                                        if v.copied_cell == Some(i) {
                                                            v.copied_cell = None;
                                                            cx.notify();
                                                        }
                                                    })
                                                    .ok();
                                                })
                                                .detach();
                                            })
                                        })
                                )
                        }),
                    ))
                    .into_any_element(),
                None => div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(theme::scaled(theme::TEXT_SM))
                    .text_color(p.muted_fg)
                    .child(tr!("ws.click_row"))
                    .into_any_element(),
            };
            let sel_no = sel.map(|ix| (page * PAGE) as usize + ix + 1);
            v_flex()
                .h(px(self.detail_height))
                .flex_none()
                .bg(p.card)
                .border_t_1()
                .border_color(p.toolbar_border)
                .child(
                    div()
                        .flex_none()
                        .h(theme::scaled(24.))
                        .flex()
                        .items_center()
                        .px_3()
                        .text_size(theme::scaled(theme::TEXT_XS))
                        .text_color(p.muted_fg)
                        .bg(p.table_header)
                        .border_b_1()
                        .border_color(p.table_border)
                        .child(tr!(
                            "ws.row_fields",
                            n = sel_no.unwrap_or(0),
                            fields = self.table.columns.len()
                        )),
                )
                .child(inner)
        } else {
            v_flex()
        };

        let lower = if rows_on_page > 0 { page * PAGE + 1 } else { 0 };
        let upper = page * PAGE + rows_on_page as u64;
        // The pager floats over the grid as a pill (v2 concept) and slides
        // down into a small tab, so it never hides the last rows for good.
        let range = if loading {
            tr!("ws.fetching").to_string()
        } else {
            tr!("ws.range", from = lower, to = upper, total = total_label(total, exact)).to_string()
        };
        let timing = if loading { "—".to_string() } else { tr!("ws.elapsed", ms = elapsed).to_string() };
        let hidden = self.pager_hidden;
        let slide = Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint());
        let pager_body = if hidden {
            h_flex()
                .id("pager-tab")
                .occlude()
                .cursor_pointer()
                .h(theme::scaled(18.))
                .px(theme::scaled(theme::SPACE_LG))
                .items_center()
                .justify_center()
                .rounded_t(px(theme::RADIUS_MD))
                .bg(p.accent)
                .border_1()
                .border_b_0()
                .border_color(p.toolbar_border)
                .text_color(p.muted_fg)
                .hover(|s| s.text_color(p.foreground))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.pager_hidden = false;
                    cx.notify();
                }))
                .child(Icon::new(IconName::ChevronUp).size_4())
        } else {
            h_flex()
                .id("floating-pager")
                .occlude()
                .h(theme::scaled(36.))
                .pl(theme::scaled(theme::SPACE_LG))
                .pr(theme::scaled(theme::SPACE_XS))
                .gap(theme::scaled(theme::SPACE_MD))
                .items_center()
                .rounded(px(theme::RADIUS_LG))
                .bg(p.accent)
                .border_1()
                .border_color(p.toolbar_border)
                .shadow_lg()
                .text_size(theme::scaled(theme::TEXT_SM))
                .text_color(p.foreground)
                .child(div().font_weight(gpui::FontWeight::MEDIUM).child(range))
                .child(div().w(px(1.)).h(theme::scaled(18.)).bg(p.toolbar_border))
                .child(
                    h_flex()
                        .gap(theme::scaled(theme::SPACE_XS))
                        .items_center()
                        .child(icon_btn(
                            "prev",
                            24.,
                            Icon::new(IconName::ChevronLeft).size_4(),
                            page > 0,
                            p.tree_hover,
                            None,
                            cx.listener(|this, _, _, cx| {
                                this.state.update(cx, |s, cx| s.delegate_mut().prev_page(cx))
                            }),
                        ))
                        .child(div().text_color(p.muted_fg).child(tr!("ws.page", n = page + 1, count = page_count)))
                        .child(icon_btn(
                            "next",
                            24.,
                            Icon::new(IconName::ChevronRight).size_4(),
                            has_next,
                            p.tree_hover,
                            None,
                            cx.listener(|this, _, _, cx| {
                                this.state.update(cx, |s, cx| s.delegate_mut().next_page(cx))
                            }),
                        )),
                )
                .child(div().w(px(1.)).h(theme::scaled(18.)).bg(p.toolbar_border))
                .child(div().text_color(p.muted_fg).child(timing))
                .child(icon_btn(
                    "pager-hide",
                    24.,
                    Icon::new(IconName::ChevronDown).size_4(),
                    true,
                    p.tree_hover,
                    None,
                    cx.listener(|this, _, _, cx| {
                        this.pager_hidden = true;
                        cx.notify();
                    }),
                ))
        };
        let rest = if hidden { 0. } else { theme::SPACE_LG };
        let floating_pager = h_flex()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .justify_center()
            .child(pager_body)
            .with_animation(
                gpui::ElementId::Name(if hidden { "pager-down".into() } else { "pager-up".into() }),
                slide,
                move |el, delta| el.bottom(theme::scaled(rest - 40. * (1. - delta))),
            );

        let error_banner = error.map(|e| crate::ui::badge::notice(crate::ui::badge::Status::Failed, e, cx).m_2());

        let view = cx.entity();
        v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .relative()
            .when(self.resizing_detail, |this| this.cursor_row_resize())
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if this.resizing_detail && !e.dragging() {
                    // Button released outside the window: drop the drag
                    // instead of sticking to the cursor.
                    this.resizing_detail = false;
                    cx.notify();
                } else if this.resizing_detail {
                    let y: f32 = e.position.y.into();
                    let dy = this.resize_start_y - y;
                    this.detail_height = (this.resize_start_h + dy).clamp(60.0, 480.0);
                    cx.notify();
                }
            }))
            // Window-level safety net: any left-button release anywhere ends
            // the detail resize (covers releases over other apps / title bar).
            // Pinned insets — see the absolute-overlay gotcha in AGENTS.md.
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
                                        if this.resizing_detail {
                                            this.resizing_detail = false;
                                            cx.notify();
                                        }
                                    });
                                }
                            });
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.resizing_detail {
                    this.resizing_detail = false;
                    cx.notify();
                }
            }))
            .child(toolbar)
            .child(path_strip)
            .when(self.show_filter, |this| this.child(self.render_filter_bar(cx)))
            .when_some(error_banner, |this, b| this.child(b))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .when(self.chart_view, |t| t.child(self.render_chart_view(cx)))
                    .when(!self.chart_view && !cards, |t| {
                        t.child(DataTable::new(&self.state).stripe(true).bordered(false).with_size(Size::Large))
                    })
                    .when(!self.chart_view && cards, |t| t.child(self.render_doc_cards(cx)))
                    .child(floating_pager)
                    .child(
                        canvas(
                            {
                                let view = cx.entity().clone();
                                move |bounds, _, cx| {
                                    let w: f32 = bounds.size.width.into();
                                    view.update(cx, |v, cx| v.sync_table_width(w, cx));
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    ),
            )
            .when(self.show_detail, |this| this.child(detail_splitter))
            .child(detail)
            // The record editor modal, on top of everything.
            .when(self.editor.is_some(), |this| this.child(self.render_editor(cx)))
            .when(self.doc_editor.is_some(), |this| this.child(self.render_doc_editor(cx)))
    }
}

fn sep(p: &theme::Palette) -> gpui::Div {
    div()
        .mx(theme::scaled(theme::SPACE_2XS))
        .h(theme::scaled(20.))
        .w(px(1.))
        .flex_none()
        .bg(p.toolbar_border)
}

impl crate::ui::app::DataBridge {
    /// The "no open data view" placeholder shown when all tabs are closed.
    /// Also the way into an empty database: tr!("ws.new_query") and, for SQL
    /// stores, tr!("common.new_table") (a seeded `CREATE TABLE` tab).
    pub fn render_empty_state(
        &mut self,
        cx: &mut Context<crate::ui::app::DataBridge>,
    ) -> impl IntoElement {
        let p = theme::palette(cx);
        let new_table_schema = self
            .can_create_tables()
            .then(|| self.default_schema())
            .flatten();
        let pubsub = self.has_pubsub();
        div()
            .id("empty")
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .child(
                v_flex()
                    .items_center()
                    .gap(theme::scaled(theme::SPACE_LG))
                    .child(
                        svg()
                            .path("icons/empty-tables.svg")
                            .size(theme::scaled(64.))
                            .text_color(p.muted_fg),
                    )
                    .child(
                        div()
                            .text_size(theme::scaled(theme::TEXT_XL))
                            .text_color(p.foreground)
                            .child(tr!("ws.empty_title")),
                    )
                    .child(
                        div()
                            .text_size(theme::scaled(theme::TEXT_MD))
                            .text_color(p.muted_fg)
                            .child(tr!("ws.empty_hint")),
                    )
                    .child(
                        h_flex()
                            .mt_2()
                            .gap_2()
                            .when_some(new_table_schema, |this, schema| {
                                this.child(
                                    Button::new("empty-new-table")
                                        .primary()
                                        .icon(IconName::Plus)
                                        .label(tr!("common.new_table"))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.open_create_table(&schema, window, cx);
                                        })),
                                )
                            })
                            .child(
                                Button::new("empty-new-query")
                                    .ghost()
                                    .icon(IconName::SquareTerminal)
                                    .label(tr!("ws.new_query"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_query_tab(window, cx);
                                    })),
                            )
                            .when(pubsub, |this| {
                                this.child(
                                    Button::new("empty-pubsub")
                                        .ghost()
                                        .icon(Icon::empty().path("icons/radio.svg"))
                                        .label(tr!("pubsub.tab"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_pubsub(window, cx);
                                        })),
                                )
                            }),
                    ),
            )
    }
}

/// One row as a pretty JSON object keyed by column name: numbers and
/// booleans stay typed, JSON columns are embedded when they parse, binary
/// becomes its edit string (hex).
fn row_to_json(columns: &[ColumnMeta], row: &Row) -> String {
    let mut obj = serde_json::Map::new();
    for (c, v) in columns.iter().zip(row.iter()) {
        let j = match v {
            Value::Null => serde_json::Value::Null,
            Value::Int(n) => serde_json::Value::from(*n),
            Value::Float(f) => serde_json::Value::from(*f),
            Value::Bool(b) => serde_json::Value::Bool(*b),
            Value::Str(text) if c.kind == ColumnKind::Json => serde_json::from_str(text)
                .unwrap_or_else(|_| serde_json::Value::String(text.clone())),
            other => serde_json::Value::String(other.edit_string()),
        };
        obj.insert(c.name.clone(), j);
    }
    serde_json::to_string_pretty(&serde_json::Value::Object(obj)).unwrap_or_default()
}
