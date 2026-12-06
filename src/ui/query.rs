//! SQL editor tab (Stage 5): a syntax-highlighted code editor on top, the
//! results grid below. One Run per statement — SELECT-like statements go
//! through the fetch path, everything else reports affected rows. The
//! editor autocompletes tables, columns and keywords and shows the
//! predicted next step as ghost text (`ui/completion.rs`, Tab or →
//! accepts); the editor's smart indent handles Enter after `(`, Ctrl+wheel
//! zooms the editor font. Keys come from `ui::keymap` (preset + keymap.json):
//! Run executes the selection, else the statement under the cursor
//! (`model::statement_at`); line commands (comment, duplicate, move…) are
//! `ui::editing`. While a statement runs, Run turns into Stop (`CancelToken`: the server is asked to cancel it where
//! the driver can). A result set or an error opens a results pane below
//! the editor behind a draggable divider (`v_resizable`); until then, and
//! for DDL/DML (the toolbar status reports them), the editor fills the tab.
//! A result set shows as a table or a chart (`core::chart` suggests the
//! axes; kind / X / series / aggregation are switchable in the pane's
//! header, and the choice survives re-runs with the same columns). The AI
//! chat's "Open in tab" seeds a tab that runs at once and opens in chart
//! mode with the requested axes (`run_as_chart`).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Context, DispatchPhase, Div, Entity, IntoElement, KeyBinding, ParentElement, Render,
    ScrollEvent, Styled, Subscription, WeakEntity, Window, actions, canvas, div,
    px, relative, svg,
};

use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Editor, EditorState, Enter, Escape, MoveRight, TabSize};
use gpui_component::resizable::{ResizableState, resizable_panel, v_resizable};
use gpui_component::table::{Column, DataTable, TableDelegate, TableState};
use gpui_component::{Disableable, Icon, IconName, Selectable as _, Sizable, Size, h_flex, v_flex};

use crate::core::chart::ChartRequest;
use crate::core::model::{group_digits, DbConnection, QueryPage, Row};
use crate::core::session::{CancelToken, SessionHandle};
use crate::ui::app::DataBridge;
use crate::ui::chart::ChartPanel;
use crate::ui::completion::{GhostSlot, MenuSlot, SqlCompletions};
use crate::ui::keymap::{
    DeleteLine, DuplicateLine, MoveLineDown, MoveLineUp, NewLineAbove, NewLineBelow, RunQuery,
    SQL_EDITOR, ToggleComment,
};
use crate::ui::{settings, theme};

/// One indentation level in the SQL editor.
const INDENT: &str = "    ";

/// Rows kept in the result grid from one statement (like the web
/// version's `QUERY_LIMIT`).
pub const RESULT_LIMIT: u64 = 500;

actions!(query, [AcceptGhostOrRight]);

/// The SQL editor's bindings outside the customizable table
/// (`keymap::init` registers them after it): → confirms the open
/// completion menu's item, or accepts the grey ghost suggestion at the
/// cursor (else it moves right as usual).
pub fn fixed_bindings(_: &App) -> Vec<KeyBinding> {
    let context = format!("{SQL_EDITOR} > Input");
    vec![KeyBinding::new("right", AcceptGhostOrRight, Some(&context))]
}

/// The line commands of `ui::editing` on an editor pane (shared by the
/// SQL tab and its key tests). `comment` is the line-comment prefix.
pub fn line_commands<T: 'static>(
    el: Div,
    editor: &Entity<EditorState>,
    comment: &'static str,
    cx: &mut Context<T>,
) -> Div {
    use crate::ui::editing as ed;
    type Cmd = fn(&str, std::ops::Range<usize>) -> Option<ed::Edit>;
    let on = |f: Cmd| {
        let editor = editor.clone();
        move |window: &mut Window, cx: &mut Context<T>| ed::run(&editor, f, window, cx)
    };
    let (dup, del, up, down, below, above) = (
        on(ed::duplicate),
        on(ed::delete_lines),
        on(|t, s| ed::move_lines(t, s, true)),
        on(|t, s| ed::move_lines(t, s, false)),
        on(ed::line_below),
        on(ed::line_above),
    );
    let comment_editor = editor.clone();
    el.on_action(cx.listener(move |_, _: &ToggleComment, window, cx| {
        ed::run(&comment_editor, |t, s| ed::toggle_comment(t, s, comment), window, cx)
    }))
    .on_action(cx.listener(move |_, _: &DuplicateLine, window, cx| dup(window, cx)))
    .on_action(cx.listener(move |_, _: &DeleteLine, window, cx| del(window, cx)))
    .on_action(cx.listener(move |_, _: &MoveLineUp, window, cx| up(window, cx)))
    .on_action(cx.listener(move |_, _: &MoveLineDown, window, cx| down(window, cx)))
    .on_action(cx.listener(move |_, _: &NewLineBelow, window, cx| below(window, cx)))
    .on_action(cx.listener(move |_, _: &NewLineAbove, window, cx| above(window, cx)))
}

/// Statements that change the schema tree (SQL DDL, mongosh collection
/// calls).
fn is_ddl(sql: &str) -> bool {
    crate::core::model::changes_schema(sql)
}

// ---------------- Delegate: dynamic result columns ----------------

struct QueryDelegate {
    cols: Vec<Column>,
    /// Column labels for `render_th` (`Column` keeps its id private).
    names: Vec<String>,
    rows: Vec<Row>,
}

impl QueryDelegate {
    fn new(page: &QueryPage) -> Self {
        let mut cols = vec![Column::new("#", "#").width(px(44.)).fixed_left()];
        let mut names = vec!["#".into()];
        for c in &page.columns {
            cols.push(Column::new(c.name.clone(), c.name.clone()).width(px(150.)));
            names.push(c.name.clone());
        }
        Self {
            cols,
            names,
            rows: page.rows.clone(),
        }
    }
}

impl TableDelegate for QueryDelegate {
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
        false
    }


    fn render_th(
        &mut self,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let p = theme::palette(cx);
        if col_ix == 0 {
            return div().text_size(theme::scaled(theme::TEXT_XS)).text_color(p.muted_fg).child("#");
        }
        let c_name = self.names[col_ix].clone();
        div()
            .w_full()
            .min_w_0()
            .truncate()
            .text_size(theme::scaled(theme::TEXT_XS))
            .font_family(theme::MONO_FONT)
            .text_color(p.muted_fg)
            .child(c_name)
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let p = theme::palette(cx);
        if col_ix == 0 {
            return div()
                .font_family(theme::MONO_FONT)
                .text_size(theme::scaled(theme::TEXT_XS))
                .text_color(p.muted_fg)
                .child((row_ix + 1).to_string())
                .into_any_element();
        }
        let v = self
            .rows
            .get(row_ix)
            .and_then(|r| r.get(col_ix - 1))
            .map(|v| v.display())
            .unwrap_or_else(|| "null".into());
        div()
            .font_family(theme::MONO_FONT)
            .text_size(theme::scaled(theme::TEXT_MD))
            .text_color(p.muted_fg)
            .min_w_0()
            .truncate()
            .child(v)
            .into_any_element()
    }
}

// ---------------- QueryView ----------------

/// What the last run produced — drives the status line.
struct RunSummary {
    /// The statement returned a result set (SELECT-like), even if empty.
    has_columns: bool,
    rows: usize,
    affected: u64,
    truncated: bool,
    elapsed_ms: u32,
}

pub struct QueryView {
    conn: DbConnection,
    session: SessionHandle,
    /// The root entity — successful DDL reloads its schema tree.
    app: WeakEntity<DataBridge>,
    editor: Entity<EditorState>,
    /// The ghost suggestion the completion provider last offered.
    ghost: GhostSlot,
    /// Where the completion menu last opened (→ confirms its item).
    menu: MenuSlot,
    /// Editor / results split (sizes survive re-renders).
    split: Entity<ResizableState>,
    /// Rebuilt after every run; `None` until the first statement.
    table: Option<Entity<TableState<QueryDelegate>>>,
    running: bool,
    run_id: u64,
    /// Stops the running statement (Stop button); `None` when idle.
    cancel: Option<CancelToken>,
    /// Stop was pressed: the run's outcome reads "cancelled", not an error.
    cancelling: bool,
    /// The last run ended by Stop.
    cancelled: bool,
    error: Option<String>,
    last: Option<RunSummary>,
    _obs: Option<Subscription>,
    /// Results pane shows the chart instead of the table.
    show_chart: bool,
    /// The chart of the last result set.
    chart: Entity<ChartPanel>,
    /// A chart asked for before the run (AI chat "Open in tab"): applied
    /// to the next result set, which then opens in chart mode.
    pending_chart: Option<ChartRequest>,
}

impl QueryView {
    pub fn new(
        conn: DbConnection,
        session: SessionHandle,
        seed: Option<String>,
        app: WeakEntity<DataBridge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ghost: GhostSlot = Rc::new(RefCell::new(None));
        let menu: MenuSlot = Rc::new(RefCell::new(None));
        let editor = cx.new(|cx| {
            // Smart indent (structural brackets) and bracket auto-closing
            // come with the editor: Enter after `(` indents one level.
            let mut s = EditorState::new(window, cx)
                .language("sql")
                .tab_size(TabSize {
                    tab_size: INDENT.len(),
                    hard_tabs: false,
                })
                .placeholder("SELECT * FROM table_name LIMIT 50;");
            if let Some(seed) = seed {
                s.set_value(seed, window, cx);
            }
            // Attached after the seed: `set_value` fires the completion
            // trigger, and the provider reads `DataBridge`, which is being
            // updated while this view is created.
            s.lsp_mut().completion_provider = Some(Rc::new(SqlCompletions {
                app: app.clone(),
                dialect: conn.db_type,
                ghost: ghost.clone(),
                menu: menu.clone(),
            }));
            s
        });
        Self {
            conn,
            session,
            app,
            editor,
            ghost,
            menu,
            split: cx.new(|_| ResizableState::default()),
            table: None,
            running: false,
            run_id: 0,
            cancel: None,
            cancelling: false,
            cancelled: false,
            error: None,
            last: None,
            _obs: None,
            show_chart: false,
            chart: cx.new(|_| ChartPanel::new()),
            pending_chart: None,
        }
    }

    /// Put the keyboard focus into the editor (a new tab is ready to type).
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |s, cx| s.focus(window, cx));
    }

    /// Run the seeded statement and show its result as `req`'s chart.
    pub fn run_as_chart(&mut self, req: ChartRequest, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_chart = Some(req);
        self.run(window, cx);
    }

    /// The editor's line-comment prefix: mongosh is JavaScript, Redis
    /// scripts are redis-cli lines.
    fn comment_prefix(&self) -> &'static str {
        match self.conn.db_type.engine() {
            crate::core::model::Engine::Mongo => "//",
            crate::core::model::Engine::Redis => "#",
            _ => "--",
        }
    }

    /// Run the selection, else the statement under the cursor
    /// (stale-guarded: only the latest Run applies, mirroring
    /// `RecordsDelegate::load`).
    pub fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sql = {
            let s = self.editor.read(cx);
            let text = s.value();
            crate::core::model::statement_at(text.as_ref(), s.selected_range())
                .map(|r| text[r].to_string())
                .unwrap_or_default()
        };
        if sql.trim().is_empty() {
            self.error = Some(tr!("query.empty").into());
            cx.notify();
            return;
        }
        if self.running {
            return;
        }
        self.running = true;
        self.cancelling = false;
        self.cancelled = false;
        self.error = None;
        self.run_id += 1;
        let id = self.run_id;
        let ddl = is_ddl(&sql);
        let writes = ddl || !crate::core::model::is_select_like(&sql);
        cx.notify();
        let cancel = CancelToken::new();
        self.cancel = Some(cancel.clone());
        let rx = self.session.execute(sql, RESULT_LIMIT, cancel);
        cx.spawn_in(window, async move |this, cx| {
            let result = rx.await;
            cx.update(|window, cx| {
                this.update(cx, |q, cx| {
                    if q.run_id != id {
                        return; // a newer run superseded this one
                    }
                    q.running = false;
                    q.cancel = None;
                    let cancelled = std::mem::take(&mut q.cancelling);
                    match result {
                        // Stopped by the user: whatever came back (usually
                        // the server's "canceling statement" error) is moot.
                        _ if cancelled => {
                            q.cancelled = true;
                            // A write may have committed anyway.
                            if writes {
                                q.app.update(cx, |app, cx| app.data_changed(ddl, cx)).ok();
                            }
                        }
                        Ok(Ok(page)) => {
                            q.apply_result(page, window, cx);
                            // Changed rows / objects: refresh the open grids
                            // and the tree.
                            if writes {
                                q.app.update(cx, |app, cx| app.data_changed(ddl, cx)).ok();
                            }
                        }
                        Ok(Err(e)) => {
                            q.pending_chart = None;
                            q.error = Some(e.message().to_string())
                        }
                        Err(_) => {}
                    }
                    cx.notify();
                })
                .ok();
            })
            .ok();
        })
        .detach();
    }

    /// →: confirm the completion menu's selected item if the menu is open
    /// (as Enter does), else insert the ghost suggestion if it was computed
    /// for exactly this text and cursor, else move right.
    fn accept_ghost_or_right(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, cursor) = {
            let s = self.editor.read(cx);
            (s.value(), s.cursor())
        };
        let menu_open = self
            .menu
            .borrow_mut()
            .take_if(|m| m.offset == cursor && m.text.as_str() == text.as_ref())
            .is_some();
        if menu_open {
            // The editor routes Enter to its open completion menu first.
            window.dispatch_action(Box::new(Enter { secondary: false, shift: false }), cx);
            return;
        }
        let ghost = self
            .ghost
            .borrow_mut()
            .take_if(|g| g.offset == cursor && g.text.as_str() == text.as_ref());
        match ghost {
            Some(g) => self.editor.update(cx, |s, cx| s.insert(g.insert, window, cx)),
            None => window.dispatch_action(Box::new(MoveRight), cx),
        }
    }

    /// Stop the running statement. The run ends once the driver reports
    /// back (at most `CANCEL_GRACE` after the server was asked to stop).
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
            self.cancelling = true;
            cx.notify();
        }
    }

    fn apply_result(&mut self, page: QueryPage, window: &mut Window, cx: &mut Context<Self>) {
        self.last = Some(RunSummary {
            has_columns: !page.columns.is_empty(),
            rows: page.rows.len(),
            affected: page.rows_affected,
            truncated: page.truncated,
            elapsed_ms: page.elapsed_ms,
        });
        self.error = None;
        if page.columns.is_empty() {
            // DDL / DML without RETURNING: the results pane shows the
            // outcome instead of a grid.
            self.table = None;
            self._obs = None;
            return;
        }
        // The chart keeps its settings when the columns did not change.
        let pending = self.pending_chart.take();
        let shown = self.chart.update(cx, |c, cx| {
            c.set_result(page.columns.clone(), Rc::new(page.rows.clone()), cx);
            pending.is_some_and(|req| c.request(&req, cx))
        });
        if shown {
            self.show_chart = true;
        }
        let delegate = QueryDelegate::new(&page);
        let state = cx.new(|cx| {
            TableState::new(delegate, window, cx)
                .row_selectable(false)
                .col_selectable(false)
                .col_resizable(true)
        });
        self._obs = Some(cx.observe(&state, |_, _, cx| cx.notify()));
        settle_stripes(&state, window, cx);
        self.table = Some(state);
    }
}

impl QueryView {
    /// Table / chart switch plus, in chart mode, the chart's controls.
    fn render_results_header(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = theme::palette(cx);
        let icon = |path: &'static str, active: bool| {
            svg().path(path).size_4().flex_none().text_color(if active { p.primary } else { p.muted_fg })
        };
        let has_chart = self.chart.read(cx).has_chart();
        let controls = self
            .show_chart
            .then(|| self.chart.update(cx, |c, cx| c.controls(cx)));
        h_flex()
            .h(theme::scaled(theme::TOOLBAR_H))
            .flex_none()
            .items_center()
            .gap_1()
            .px_2()
            .border_b_1()
            .border_color(p.toolbar_border)
            .bg(p.toolbar)
            .child(
                Button::new("res-table")
                    .ghost()
                    .selected(!self.show_chart)
                    .child(icon("icons/table.svg", !self.show_chart))
                    .label(tr!("chart.table"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_chart = false;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("res-chart")
                    .ghost()
                    .selected(self.show_chart)
                    .disabled(!has_chart)
                    .tooltip(if has_chart { tr!("chart.title") } else { tr!("chart.nothing") })
                    .child(icon("icons/chart-column.svg", self.show_chart))
                    .label(tr!("chart.title"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_chart = true;
                        this.chart.update(cx, |c, cx| c.replay(cx));
                        cx.notify();
                    })),
            )
            .when_some(controls, |bar, c| {
                bar.child(div().mx_1().h(theme::scaled(20.)).w(px(1.)).flex_none().bg(p.toolbar_border))
                    .child(c)
            })
            .into_any_element()
    }
}

impl Render for QueryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);

        let status: String = match (&self.last, self.running) {
            (_, true) if self.cancelling => tr!("query.cancelling").into(),
            (_, true) => tr!("query.running_status").into(),
            _ if self.cancelled => tr!("query.cancelled").into(),
            (Some(RunSummary { affected, elapsed_ms, .. }), _) if *affected > 0 => tr!("query.affected", n = affected, ms = elapsed_ms).to_string(),
            (Some(RunSummary { has_columns: false, elapsed_ms, .. }), _) => {
                tr!("query.executed", ms = elapsed_ms).to_string()
            }
            (Some(RunSummary { rows, truncated, elapsed_ms, .. }), _) => tr!(
                "query.rows",
                n = group_digits(*rows as u64),
                more = if *truncated { tr!("query.truncated").to_string() } else { String::new() },
                ms = elapsed_ms
            )
            .to_string(),
            (None, _) => tr!("query.idle").into(),
        };

        let toolbar = h_flex()
            .h(theme::scaled(theme::TOOLBAR_H))
            .flex_none()
            .items_center()
            .gap_2()
            .px_2()
            .border_b_1()
            .border_color(p.toolbar_border)
            .bg(p.toolbar)
            .child(if self.running {
                Button::new("stop")
                    .danger()
                    .icon(Icon::empty().path("icons/stop.svg"))
                    .label(tr!("query.stop"))
                    .tooltip(tr!("query.stop_hint"))
                    .disabled(self.cancelling)
                    .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
            } else {
                Button::new("run")
                    .primary()
                    .icon(Icon::empty().path("icons/play.svg"))
                    .label(tr!("common.run"))
                    .tooltip(crate::ui::keymap::with_shortcut(tr!("query.run_hint"), "sql.run", cx))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.run(window, cx);
                    }))
            })
            .child(
                div()
                    .text_size(theme::scaled(theme::TEXT_SM))
                    .text_color(if self.error.is_some() {
                        p.conn_err
                    } else {
                        p.muted_fg
                    })
                    .child(if let Some(e) = &self.error {
                        e.clone()
                    } else {
                        status.clone()
                    }),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_size(theme::scaled(theme::TEXT_XS))
                    .text_color(p.muted_fg)
                    .child(tr!("query.limit", n = RESULT_LIMIT)),
            );

        // The editor pane; the code editor scrolls internally.
        let editor_pane = line_commands(v_flex(), &self.editor, self.comment_prefix(), cx)
            .key_context(SQL_EDITOR)
            .on_action(cx.listener(|this, _: &RunQuery, window, cx| {
                // Run while running stops (one key for both, like the button).
                if this.running { this.stop(cx) } else { this.run(window, cx) }
            }))
            .on_action(cx.listener(|this, _: &AcceptGhostOrRight, window, cx| {
                this.accept_ghost_or_right(window, cx)
            }))
            // Escape hides the menu and the ghost: forget them too (capture: the editor
            // still handles the key).
            .capture_action(cx.listener(|this, _: &Escape, _, _| {
                this.ghost.borrow_mut().take();
                this.menu.borrow_mut().take();
            }))
            .size_full()
            .bg(p.card)
            .p_2()
            .relative()
            .child(
                Editor::new(&self.editor)
                    .h(relative(1.))
                    .text_size(theme::scaled(settings::editor_font_size(cx))),
            )
            // Ctrl+wheel zoom: captured before the editor scrolls itself.
            // Pinned, last child (see AGENTS.md gotchas); no hitbox, so the
            // editor keeps every other mouse event.
            .child(
                canvas(
                    |_, _, _| {},
                    |bounds, _, window, _| {
                        window.on_mouse_event(move |e: &ScrollEvent, phase, window, cx| {
                            if phase != DispatchPhase::Capture
                                || !e.modifiers.secondary(cx)
                                || !bounds.contains(&e.position)
                            {
                                return;
                            }
                            let dy = e.delta.pixel_delta(px(16.)).y;
                            if dy != px(0.) {
                                let step = if dy > px(0.) { 1. } else { -1. };
                                settings::bump_editor_font_size(step, cx);
                                window.refresh();
                            }
                            cx.stop_propagation();
                        });
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );

        // The results pane — only for a result set or an error; otherwise
        // (nothing run yet, DDL/DML: the toolbar status says it) the
        // editor keeps the whole tab.
        let results: Option<Div> = if let Some(e) = self.error.clone() {
            Some(div().size_full().p_2().child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(theme::scaled(theme::SPACE_MD))
                    .rounded(px(theme::RADIUS_XS))
                    .border_1()
                    .border_color(p.conn_err.opacity(0.4))
                    .bg(p.conn_err.opacity(0.1))
                    .text_color(p.conn_err)
                    .text_size(theme::scaled(theme::TEXT_MD))
                    .child(Icon::new(IconName::TriangleAlert).size(theme::scaled(theme::ICON_LG)))
                    .child(e),
            ))
        } else {
            self.table.clone().map(|state| {
                let body = if self.show_chart {
                    self.chart.clone().into_any_element()
                } else {
                    DataTable::new(&state)
                        .stripe(true)
                        .bordered(false)
                        .with_size(Size::Large)
                        .into_any_element()
                };
                v_flex()
                    .size_full()
                    .child(self.render_results_header(cx))
                    .child(div().flex_1().min_h_0().relative().child(body))
            })
        };

        let body = match results {
            Some(results) => v_resizable("query-split")
                .with_state(&self.split)
                .child(
                    resizable_panel()
                        .size_range(theme::scaled(80.).to_pixels(window.rem_size())..px(f32::MAX))
                        .child(editor_pane),
                )
                .child(
                    resizable_panel()
                        .size(theme::scaled(260.).to_pixels(window.rem_size()))
                        .size_range(theme::scaled(60.).to_pixels(window.rem_size())..px(f32::MAX))
                        .child(results),
                )
                .into_any_element(),
            None => editor_pane.into_any_element(),
        };

        v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(toolbar)
            .child(div().flex_1().min_h_0().child(body))
    }
}

/// gpui-component sizes the stripe filler rows from the table's bounds of
/// the *previous* frame, so a freshly created table paints without them
/// until something else repaints it. Repaint once more two frames later —
/// the first of them may still be the table's very first paint.
pub fn settle_stripes<D: TableDelegate>(
    state: &Entity<TableState<D>>,
    window: &mut Window,
    _: &mut App,
) {
    let state = state.downgrade();
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |_, cx| {
            state.update(cx, |_, cx| cx.notify()).ok();
        });
    });
}

#[cfg(test)]
mod key_tests {
    //! Keys → actions → edits, through gpui's real keymap (both presets).
    use super::*;
    use crate::ui::keymap::{self, Preset};
    use gpui::{TestAppContext, VisualTestContext};
    use std::cell::Cell;

    struct Probe {
        editor: Entity<EditorState>,
        runs: Rc<Cell<u32>>,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let runs = self.runs.clone();
            line_commands(v_flex(), &self.editor, "--", cx)
                .key_context(SQL_EDITOR)
                .on_action(cx.listener(move |_, _: &RunQuery, _, _| runs.set(runs.get() + 1)))
                .size_full()
                .child(Editor::new(&self.editor).h(px(200.)))
        }
    }

    /// An editor holding `text` with the cursor at its end, under `preset`.
    fn setup<'a>(
        preset: Preset,
        text: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<EditorState>, Rc<Cell<u32>>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            keymap::init(preset, vec![fixed_bindings], cx);
        });
        let runs = Rc::new(Cell::new(0));
        let mut state = None;
        let r = runs.clone();
        let (_, cx) = cx.add_window_view(|window, cx| {
            let editor = cx.new(|cx| EditorState::new(window, cx).language("sql"));
            state = Some(editor.clone());
            Probe { editor, runs: r }
        });
        let state = state.unwrap();
        let text = text.to_string();
        VisualTestContext::update(cx, |window, cx| {
            state.update(cx, |s, cx| {
                s.set_value(text.clone(), window, cx);
                s.set_selected_range(text.len()..text.len(), cx);
                s.focus(window, cx);
            });
        });
        VisualTestContext::update(cx, |window, cx| window.draw(cx).clear(cx));
        (state, runs, cx)
    }

    fn text(state: &Entity<EditorState>, cx: &mut VisualTestContext) -> String {
        cx.read(|cx| state.read(cx).text().to_string())
    }

    /// Keystrokes as the keymap binds them here: `secondary-` is Cmd on
    /// macOS, Ctrl elsewhere.
    fn k(keys: &str) -> String {
        keys.replace("ctrl-", if cfg!(target_os = "macos") { "cmd-" } else { "ctrl-" })
    }

    #[gpui::test]
    fn jetbrains_keys(cx: &mut TestAppContext) {
        let (state, runs, cx) = setup(Preset::JetBrains, "select 1", cx);
        cx.simulate_keystrokes(&k("ctrl-enter"));
        assert_eq!((text(&state, cx), runs.get()), ("select 1".into(), 1));
        cx.simulate_keystrokes("f5");
        assert_eq!(runs.get(), 2);
        cx.simulate_keystrokes(&k("ctrl-/"));
        assert_eq!(text(&state, cx), "-- select 1");
        cx.simulate_keystrokes(&k("ctrl-d"));
        assert_eq!(text(&state, cx), "-- select 1
-- select 1");
        cx.simulate_keystrokes(&k("ctrl-y"));
        assert_eq!(text(&state, cx), "-- select 1");
        // Undo / redo stay usable (redo moved to Ctrl+Shift+Z).
        cx.simulate_keystrokes(&k("ctrl-z"));
        assert_eq!(text(&state, cx), "-- select 1
-- select 1");
        cx.simulate_keystrokes(&k("ctrl-shift-z"));
        assert_eq!(text(&state, cx), "-- select 1");
    }

    #[gpui::test]
    fn vscode_keys(cx: &mut TestAppContext) {
        let (state, runs, cx) = setup(Preset::VsCode, "select 1", cx);
        // Ctrl+Enter starts a new line below, F5 runs.
        cx.simulate_keystrokes(&k("ctrl-enter"));
        assert_eq!((text(&state, cx), runs.get()), ("select 1
".into(), 0));
        cx.simulate_keystrokes("f5");
        assert_eq!(runs.get(), 1);
        cx.simulate_keystrokes("x alt-up");
        assert_eq!(text(&state, cx), "x
select 1");
    }
}
