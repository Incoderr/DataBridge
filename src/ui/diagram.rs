//! Schema diagram: a Supabase-style relationships view (React Flow-ish).
//!
//! Table cards are draggable nodes, foreign keys are right-angled lines
//! painted on a canvas layer below them, from the FK column's row (a dot)
//! to the referenced column's row (an arrowhead). Where the cards go is
//! `diagram_layout`'s job (layered: referenced tables left of the tables
//! pointing at them, unrelated ones in a grid below; the toolbar's layout
//! button re-runs it), where the lines go is `diagram_route`'s: around the
//! cards, never on top of each other. Keys to the same column share a color
//! and may join into one trunk. Routes are cached in `lines` and only
//! recomputed when a card moves. Hovering or clicking a card highlights its
//! edges and related tables and dims the rest; hovering a column row
//! highlights that column's edge. Pan by dragging the background,
//! zoom with the wheel or the toolbar buttons, `fit` re-frames everything.
//! Relations load asynchronously through the session (stale-guarded by
//! `load_id`); node positions live in diagram space and are scaled by
//! `zoom` + offset by `pan` at render time (there are no CSS transforms
//! in GPUI — everything is multiplied manually).

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, DispatchPhase, ElementId, FontWeight, Hsla,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder,
    Pixels, Render, ScrollDelta, ScrollEvent, SharedString, Styled, Window, canvas, div,
    point, px, svg,
};

use crate::core::model::{DbConnection, NodeKind, Relation, TableMeta};
use crate::core::session::SessionHandle;
use crate::ui::diagram_layout::{Link, layout};
use crate::ui::diagram_route::{Edge, Rect, route};
use crate::ui::theme;
use gpui_component::{Colorize, h_flex, v_flex};

// Node metrics, in diagram space (multiplied by `zoom` when painted).
const NODE_W: f32 = 224.0;
const HEADER_H: f32 = 30.0;
const ROW_H: f32 = 22.0;
/// Card typography at zoom 1. The canvas zooms on its own (`px(.. * z)`),
/// so these are the one place text bypasses `theme::scaled(TEXT_*)`.
const TEXT_TITLE: f32 = 11.0;
const TEXT_COLUMN: f32 = 10.0;
const TEXT_TYPE: f32 = 8.5;
const TEXT_BADGE: f32 = 8.0;

enum Drag {
    None,
    Pan {
        start: gpui::Point<Pixels>,
        last: gpui::Point<Pixels>,
    },
    Node {
        table: String,
        start: gpui::Point<Pixels>,
        last: gpui::Point<Pixels>,
    },
}

/// A press that moved less than this is a click (select), not a drag.
const CLICK_SLOP: f32 = 4.0;

/// One foreign key, ready to paint: its corners in diagram space.
struct EdgeLine {
    /// Index into `SchemaDiagram::relations`.
    relation: usize,
    /// The referenced column; keys to the same one share it (and a color).
    net: usize,
    points: Vec<(f32, f32)>,
}

/// Corner radius, arrowhead length and half width, at zoom 1.
const EDGE_RADIUS: f32 = 8.0;
const ARROW_L: f32 = 8.0;
const ARROW_W: f32 = 4.5;
/// A dragged card re-routes every line on each mouse move while that takes
/// less than this; beyond it only its own lines follow until it is dropped.
const LIVE_ROUTING: Duration = Duration::from_millis(8);
const MIN_ZOOM: f32 = 0.1;

pub struct SchemaDiagram {
    conn: DbConnection,
    session: SessionHandle,
    schema: String,
    tables: Vec<Arc<TableMeta>>,
    relations: Vec<Relation>,
    loading: bool,
    error: Option<String>,
    load_id: u64,
    /// Auto-frame the canvas once the first relations (and paint bounds)
    /// are in.
    pending_fit: bool,
    /// table name -> node origin (top-left, diagram space)
    pos: HashMap<String, (f32, f32)>,
    /// Routed foreign keys for the current `pos`; `None` = route again.
    lines: Option<Rc<Vec<EdgeLine>>>,
    /// How long the last full routing took (see `LIVE_ROUTING`).
    route_time: Duration,
    drag: Drag,
    pan: (f32, f32),
    zoom: f32,
    /// Canvas bounds of the last frame — feeds the wheel-zoom anchor math.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Card under the mouse / clicked card: its relations are highlighted.
    hovered: Option<String>,
    selected: Option<String>,
    /// Column row under the mouse (table, column): its edge is highlighted.
    hovered_col: Option<(String, String)>,
    /// A card was dragged: reloads keep the user's arrangement.
    arranged: bool,
}

fn node_height(t: &TableMeta) -> f32 {
    HEADER_H + ROW_H * t.columns.len() as f32
}

impl SchemaDiagram {
    pub fn new(
        conn: DbConnection,
        session: SessionHandle,
        schema: String,
        tables: Vec<Arc<TableMeta>>,
        cx: &mut Context<Self>,
    ) -> Self {
        // A grid until the relations arrive (`load` lays out again).
        let pos = layout_of(&tables, &[]);
        let mut this = Self {
            conn,
            session,
            schema,
            tables,
            relations: Vec::new(),
            loading: false,
            error: None,
            load_id: 0,
            pending_fit: true,
            pos,
            lines: None,
            route_time: Duration::ZERO,
            drag: Drag::None,
            pan: (0., 0.),
            zoom: 1.,
            bounds: Rc::new(Cell::new(Bounds::default())),
            hovered: None,
            selected: None,
            hovered_col: None,
            arranged: false,
        };
        this.load(cx);
        this
    }

    /// Fetch the schema's foreign keys (stale-guarded by load_id).
    fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        self.load_id += 1;
        let cur = self.load_id;
        let rx = self.session.list_relations(&self.schema);
        cx.spawn(async move |this, cx| {
            let result = rx.await;
            this.update(cx, |this, cx| {
                if this.load_id != cur {
                    return;
                }
                this.loading = false;
                match result {
                    Ok(Ok(relations)) => {
                        // Only auto-frame the very first load; a manual
                        // refresh keeps the user's layout.
                        if this.relations.is_empty() {
                            this.pending_fit = true;
                        }
                        // Lay out by the relations unless the user has
                        // arranged the cards already.
                        if !this.arranged {
                            this.pos = layout_of(&this.tables, &relations);
                            this.pending_fit = true;
                        }
                        this.relations = relations;
                        this.lines = None;
                    }
                    Ok(Err(e)) => this.error = Some(e.message().to_string()),
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.load(cx);
    }

    /// Re-run the automatic layout and frame it (toolbar button).
    fn relayout(&mut self) {
        self.pos = layout_of(&self.tables, &self.relations);
        self.lines = None;
        self.arranged = false;
        self.fit();
    }

    /// The table whose relations are highlighted: hovered, else selected.
    fn focus_table(&self) -> Option<&str> {
        self.hovered.as_deref().or(self.selected.as_deref())
    }

    /// Whether a relation is highlighted: a hovered column picks its own
    /// edges, otherwise the focused table's edges.
    fn is_hot(&self, r: &Relation) -> bool {
        if let Some((t, c)) = &self.hovered_col {
            return (r.from_table == *t && r.from_column == *c) || (r.to_table == *t && r.to_column == *c);
        }
        self.focus_table().is_some_and(|t| r.from_table == t || r.to_table == t)
    }

    /// Frame every card and line inside the canvas (uses the last known
    /// bounds).
    pub fn fit(&mut self) {
        let bounds = self.bounds.get();
        let (cw, ch) = (
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        );
        if cw <= 0. || ch <= 0. || self.tables.is_empty() {
            return;
        }
        let mut min = (f32::MAX, f32::MAX);
        let mut max = (f32::MIN, f32::MIN);
        for t in &self.tables {
            let (x, y) = self.pos.get(&t.name).copied().unwrap_or((0., 0.));
            min.0 = min.0.min(x);
            min.1 = min.1.min(y);
            max.0 = max.0.max(x + NODE_W);
            max.1 = max.1.max(y + node_height(t));
        }
        for &(x, y) in self.lines().iter().flat_map(|l| &l.points) {
            min = (min.0.min(x), min.1.min(y));
            max = (max.0.max(x), max.1.max(y));
        }
        let bw = (max.0 - min.0).max(1.);
        let bh = (max.1 - min.1).max(1.);
        let z = (((cw - 64.) / bw).min((ch - 64.) / bh)).clamp(MIN_ZOOM, 1.25);
        self.zoom = z;
        self.pan.0 = (cw - (min.0 + max.0) * z) / 2.;
        self.pan.1 = (ch - (min.1 + max.1) * z) / 2.;
    }

    /// Route the foreign keys around the cards: all of them, or only those
    /// of one table.
    fn route_lines(&self, only: Option<&str>) -> Vec<EdgeLine> {
        let cards: Vec<Rect> = self
            .tables
            .iter()
            .map(|t| {
                let (x, y) = self.pos.get(&t.name).copied().unwrap_or((0., 0.));
                (x, y, x + NODE_W, y + node_height(t))
            })
            .collect();
        let (mut relations, mut edges) = (Vec::new(), Vec::new());
        for (i, l) in links_of(&self.tables, &self.relations) {
            let r = &self.relations[i];
            if only.is_some_and(|t| r.from_table != t && r.to_table != t) {
                continue;
            }
            relations.push(i);
            edges.push(Edge {
                from: l.from,
                to: l.to,
                from_y: cards[l.from].1 + l.from_off,
                to_y: cards[l.to].1 + l.to_off,
                net: l.net,
            });
        }
        let routes = route(&cards, &edges);
        relations
            .into_iter()
            .zip(edges)
            .zip(routes)
            .map(|((relation, e), points)| EdgeLine { relation, net: e.net, points })
            .collect()
    }

    /// The lines to paint, routed again if a card has moved.
    fn lines(&mut self) -> Rc<Vec<EdgeLine>> {
        if let Some(lines) = &self.lines {
            return lines.clone();
        }
        let start = Instant::now();
        let lines = Rc::new(self.route_lines(None));
        self.route_time = start.elapsed();
        self.lines = Some(lines.clone());
        lines
    }

    /// A card is being dragged: bring its lines (or all) along.
    fn card_moved(&mut self, table: &str) {
        if self.route_time < LIVE_ROUTING {
            self.lines = None;
            return;
        }
        let moved = self.route_lines(Some(table));
        let Some(old) = self.lines.take() else { return };
        let mut lines: Vec<EdgeLine> = Rc::try_unwrap(old).unwrap_or_else(|old| {
            old.iter()
                .map(|l| EdgeLine { relation: l.relation, net: l.net, points: l.points.clone() })
                .collect()
        });
        lines.retain(|l| !moved.iter().any(|m| m.relation == l.relation));
        lines.extend(moved);
        self.lines = Some(Rc::new(lines));
    }

    /// One table card: header + column rows, colored kinds, PK/FK badges.
    fn node_card(
        &mut self,
        t: &Arc<TableMeta>,
        p: &theme::Palette,
        related: Option<&[String]>,
        hot_cols: &[(String, String)],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Something is highlighted and this card is not part of it.
        let dimmed = related.is_some_and(|r| !r.contains(&t.name));
        let focused = self.focus_table() == Some(t.name.as_str());
        let z = self.zoom;
        let (x, y) = self.pos.get(&t.name).copied().unwrap_or((0., 0.));
        let name = t.name.clone();
        let is_view = t.kind == NodeKind::View;
        let fk_cols: Vec<&str> = self
            .relations
            .iter()
            .filter(|r| r.from_table == t.name)
            .map(|r| r.from_column.as_str())
            .collect();

        let rows: Vec<AnyElement> = t
            .columns
            .iter()
            .map(|c| {
                let type_color = theme::kind_color(&c.kind, p);
                let key = (t.name.clone(), c.name.clone());
                let hot = hot_cols.contains(&key);
                h_flex()
                    .id(ElementId::Name(SharedString::from(format!(
                        "diagram-col:{}:{}",
                        t.name, c.name
                    ))))
                    .when(hot, |this| this.bg(p.primary.opacity(0.14)))
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        if *over {
                            this.hovered_col = Some(key.clone());
                        } else if this.hovered_col.as_ref() == Some(&key) {
                            this.hovered_col = None;
                        }
                        cx.notify();
                    }))
                    .items_center()
                    .gap(px(theme::SPACE_XS * z))
                    .px(px(theme::SPACE_MD * z))
                    .h(px(ROW_H * z))
                    .flex_none()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(TEXT_COLUMN * z))
                            .text_color(p.foreground.opacity(0.85))
                            .child(c.name.clone()),
                    )
                    .when(c.primary_key, |this| this.child(badge("PK", p.primary, z)))
                    .when(fk_cols.contains(&c.name.as_str()), |this| {
                        this.child(badge("FK", p.conn_ok, z))
                    })
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_TYPE * z))
                            .font_family(theme::MONO_FONT)
                            .text_color(type_color)
                            .child(c.type_.clone()),
                    )
                    .into_any_element()
            })
            .collect();

        div()
            .id(ElementId::Name(SharedString::from(format!(
                "diagram-node:{}",
                t.name
            ))))
            .absolute()
            .left(px(x * z + self.pan.0))
            .top(px(y * z + self.pan.1))
            .w(px(NODE_W * z))
            .rounded(px(theme::RADIUS_MD * z))
            .border_1()
            .border_color(if focused { p.primary } else { p.border })
            .bg(p.card)
            .shadow_md()
            .overflow_hidden()
            .when(dimmed, |this| this.opacity(0.35))
            .on_hover({
                let name = name.clone();
                cx.listener(move |this, over: &bool, _, cx| {
                    if *over {
                        this.hovered = Some(name.clone());
                    } else if this.hovered.as_ref() == Some(&name) {
                        this.hovered = None;
                    }
                    cx.notify();
                })
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.drag = Drag::Node {
                        table: name.clone(),
                        start: e.position,
                        last: e.position,
                    };
                    cx.notify();
                }),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(theme::SPACE_XS * z))
                    .px(px(theme::SPACE_MD * z))
                    .h(px(HEADER_H * z))
                    .flex_none()
                    .bg(p.toolbar)
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        svg()
                            .path(if is_view {
                                "icons/cube.svg"
                            } else {
                                "icons/table.svg"
                            })
                            .size(px(11. * z))
                            .flex_none()
                            .text_color(p.primary),
                    )
                    .child(
                        div()
                            .text_size(px(TEXT_TITLE * z))
                            .font_weight(FontWeight::SEMIBOLD)
                            .min_w_0()
                            .truncate()
                            .child(t.name.clone()),
                    ),
            )
            .child(v_flex().children(rows))
            .into_any_element()
    }
}

fn badge(label: &str, color: Hsla, z: f32) -> gpui::Div {
    div()
        .px(px(theme::SPACE_2XS * z))
        .rounded(px(theme::RADIUS_2XS * z))
        .text_size(px(TEXT_BADGE * z))
        .flex_none()
        .bg(color.opacity(0.15))
        .text_color(color)
        .child(label.to_string())
}

/// A small square icon button (zoom / fit / reload toolbar controls).
fn canvas_btn(
    id: &'static str,
    icon: gpui_component::IconName,
    hover: Hsla,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    use gpui_component::Icon;
    div()
        .id(id)
        .size(theme::scaled(theme::CONTROL_H))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_XS))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(Icon::new(icon).size_4())
        .on_click(on_click)
}

impl Render for SchemaDiagram {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);

        // First frame after load: frame the diagram once the canvas has
        // actually been painted (bounds are known).
        if self.pending_fit && f32::from(self.bounds.get().size.width) > 0. {
            self.pending_fit = false;
            self.fit();
        }

        // ---------------- toolbar ----------------
        let hover = p.tree_hover;
        let toolbar = h_flex()
            .h(theme::scaled(theme::TOOLBAR_H))
            .flex_none()
            .items_center()
            .gap_2()
            .px_2()
            .border_b_1()
            .border_color(p.toolbar_border)
            .bg(p.toolbar)
            .child(
                svg()
                    .path("icons/schema.svg")
                    .size_4()
                    .flex_none()
                    .text_color(p.muted_fg),
            )
            .child(
                div()
                    .text_size(theme::scaled(theme::TEXT_SM))
                    .text_color(p.muted_fg)
                    .min_w_0()
                    .truncate()
                    .child(format!(
                        "{} · {} — {}",
                        self.conn.database,
                        self.schema,
                        tr!("diagram.summary", tables = self.tables.len(), relations = self.relations.len())
                    )),
            )
            .when_some(self.error.clone(), |this, e| {
                this.child(
                    div()
                        .text_size(theme::scaled(theme::TEXT_SM))
                        .text_color(p.conn_err)
                        .truncate()
                        .child(format!("— {e}")),
                )
            })
            .when(self.loading, |this| {
                this.child(
                    div()
                        .text_size(theme::scaled(theme::TEXT_SM))
                        .text_color(p.muted_fg)
                        .child(tr!("common.loading")),
                )
            })
            .child(div().flex_1())
            .child(canvas_btn(
                "diagram-zoom-out",
                gpui_component::IconName::Minus,
                hover,
                cx.listener(|this, _, _, cx| {
                    this.zoom = (this.zoom / 1.25).max(MIN_ZOOM);
                    cx.notify();
                }),
            ))
            .child(
                div()
                    .w(px(40.))
                    .flex_none()
                    .text_center()
                    .text_size(theme::scaled(theme::TEXT_SM))
                    .text_color(p.muted_fg)
                    .child(format!("{:.0}%", self.zoom * 100.)),
            )
            .child(canvas_btn(
                "diagram-zoom-in",
                gpui_component::IconName::Plus,
                hover,
                cx.listener(|this, _, _, cx| {
                    this.zoom = (this.zoom * 1.25).min(2.);
                    cx.notify();
                }),
            ))
            .child(
                canvas_btn(
                    "diagram-layout",
                    gpui_component::IconName::LayoutDashboard,
                    hover,
                    cx.listener(|this, _, _, cx| {
                        this.relayout();
                        cx.notify();
                    }),
                )
                .tooltip(|_, cx| cx.new(|_| gpui_component::tooltip::Tooltip::new(tr!("diagram.auto_layout"))).into()),
            )
            .child(canvas_btn(
                "diagram-fit",
                gpui_component::IconName::Frame,
                hover,
                cx.listener(|this, _, _, cx| {
                    this.fit();
                    cx.notify();
                }),
            ))
            .child(canvas_btn(
                "diagram-reload",
                gpui_component::IconName::Redo,
                hover,
                cx.listener(|this, _, _, cx| {
                    this.reload(cx);
                }),
            ));

        // ---------------- edges ----------------
        let lines = self.lines();
        let hot: Vec<bool> = lines.iter().map(|l| self.is_hot(&self.relations[l.relation])).collect();
        let any_hot = hot.contains(&true);
        let z = self.zoom;
        let pan = self.pan;
        let bounds_cell = self.bounds.clone();
        // One color per referenced column, so lines stay apart where they
        // cross (the fifth chart color is the error red). Opaque mixes, as
        // trunks are painted once per key; in Oklab, which keeps the hue.
        let colors = [p.chart_1, p.chart_2, p.chart_3, p.chart_4];
        let background = p.background;
        let edges_canvas = canvas(
            move |bounds, _, _| {
                // Cache the canvas geometry for the wheel-zoom anchor math.
                bounds_cell.set(bounds);
            },
            move |bounds, _, window, _| {
                let o = bounds.origin;
                let to_screen = |(x, y): (f32, f32)| point(o.x + px(x * z + pan.0), o.y + px(y * z + pan.1));
                // Cold edges first, the highlighted ones on top.
                for on in [false, true] {
                    for (c, color) in colors.iter().enumerate() {
                        let mut stroke = PathBuilder::stroke(px(if on { 2.5 } else { 1.5 }));
                        let mut arrows = PathBuilder::fill();
                        let mut dots = Vec::new();
                        let mut tips: Vec<(f32, f32)> = Vec::new();
                        for (l, _) in lines.iter().zip(&hot).filter(|(l, h)| **h == on && l.net % colors.len() == c) {
                            stroke_line(&mut stroke, &l.points, z, &to_screen);
                            let n = l.points.len();
                            let (tip, before) = (l.points[n - 1], l.points[n - 2]);
                            let back = tip.0 + ARROW_L * (before.0 - tip.0).signum();
                            // Keys to one column end in the same arrow. Draw it
                            // once: the fill is even-odd, so a second one on
                            // top would leave it hollow.
                            let drawn = |t: &(f32, f32)| (t.0 - tip.0).abs() < 1. && (t.1 - tip.1).abs() < 1.;
                            if !tips.iter().any(drawn) {
                                tips.push(tip);
                                arrows.move_to(to_screen(tip));
                                arrows.line_to(to_screen((back, tip.1 - ARROW_W)));
                                arrows.line_to(to_screen((back, tip.1 + ARROW_W)));
                                arrows.close();
                            }
                            dots.push(to_screen(l.points[0]));
                        }
                        if dots.is_empty() {
                            continue;
                        }
                        let strength = if on { 1. } else if any_hot { 0.2 } else { 0.8 };
                        let color = color.mix_oklab(background, strength);
                        for path in [stroke.build(), arrows.build()].into_iter().flatten() {
                            window.paint_path(path, color);
                        }
                        let r = px((if on { 3.5 } else { 3. }) * z);
                        for d in dots {
                            let rect = Bounds::new(point(d.x - r, d.y - r), gpui::size(r * 2., r * 2.));
                            window.paint_quad(gpui::fill(rect, color).corner_radii(r));
                        }
                    }
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        // ---------------- nodes ----------------
        // Highlighted relations → the tables and column rows they touch.
        let hot: Vec<&Relation> = self.relations.iter().filter(|r| self.is_hot(r)).collect();
        let mut hot_cols: Vec<(String, String)> = Vec::new();
        let mut related: Vec<String> = self.focus_table().map(|t| vec![t.to_string()]).unwrap_or_default();
        for r in &hot {
            hot_cols.push((r.from_table.clone(), r.from_column.clone()));
            hot_cols.push((r.to_table.clone(), r.to_column.clone()));
            related.extend([r.from_table.clone(), r.to_table.clone()]);
        }
        let something_hot = !hot.is_empty() || self.focus_table().is_some();
        let related = something_hot.then_some(related);
        let tables = self.tables.clone();
        let mut nodes: Vec<AnyElement> = Vec::with_capacity(tables.len());
        for t in &tables {
            nodes.push(self.node_card(t, &p, related.as_deref(), &hot_cols, cx));
        }

        // ---------------- canvas ----------------
        let canvas_div = div()
            .id("diagram-canvas")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(p.background)
            .child(edges_canvas)
            .children(nodes)
            // Pan: dragging the background (node cards stop propagation).
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                this.drag = Drag::Pan { start: e.position, last: e.position };
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                match &mut this.drag {
                    Drag::Pan { last, .. } => {
                        this.pan.0 += f32::from(e.position.x - last.x);
                        this.pan.1 += f32::from(e.position.y - last.y);
                        *last = e.position;
                        cx.notify();
                    }
                    Drag::Node { table, last, .. } => {
                        let dx = f32::from(e.position.x - last.x) / this.zoom;
                        let dy = f32::from(e.position.y - last.y) / this.zoom;
                        *last = e.position;
                        let name = table.clone();
                        if let Some(pos) = this.pos.get_mut(&name) {
                            pos.0 += dx;
                            pos.1 += dy;
                        }
                        this.card_moved(&name);
                        this.arranged = true;
                        cx.notify();
                    }
                    Drag::None => {}
                }
            }))
            // Zoom anchored at the cursor (bounds come from the edges layer).
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let dy = match e.delta {
                    ScrollDelta::Pixels(d) => f32::from(d.y),
                    ScrollDelta::Lines(d) => d.y * 40.,
                };
                // Inverted: wheel up zooms out, wheel down zooms in.
                let factor = if dy < 0. { 0.9 } else { 1.1 };
                let old = this.zoom;
                let new = (old * factor).clamp(MIN_ZOOM, 2.);
                if new == old {
                    return;
                }
                let bounds = this.bounds.get();
                let mx = f32::from(e.position.x - bounds.origin.x);
                let my = f32::from(e.position.y - bounds.origin.y);
                let dx = (mx - this.pan.0) / old;
                let dy = (my - this.pan.1) / old;
                this.zoom = new;
                this.pan.0 = mx - dx * new;
                this.pan.1 = my - dy * new;
                cx.notify();
            }));

        // Window-level mouse-up: drags must end even when the button is
        // released outside the canvas (same paint-phase pattern as the
        // nav splitter in `app.rs`).
        let view = cx.entity().downgrade();
        let mouseup_guard = canvas(
            |_, _, _| {},
            {
                let view = view.clone();
                move |_, _, window, _| {
                    let view = view.clone();
                    window.on_mouse_event(
                        move |_: &MouseUpEvent, phase, _, cx: &mut gpui::App| {
                            if phase == DispatchPhase::Bubble {
                                view.update(cx, |this, cx| {
                                    let moved = |a: gpui::Point<Pixels>, b: gpui::Point<Pixels>| {
                                        f32::from((a.x - b.x).abs() + (a.y - b.y).abs()) > CLICK_SLOP
                                    };
                                    match std::mem::replace(&mut this.drag, Drag::None) {
                                        Drag::None => return,
                                        // A click on a card pins its relations;
                                        // clicking it again or the background
                                        // clears that.
                                        Drag::Node { table, start, last } if !moved(start, last) => {
                                            this.selected =
                                                (this.selected.as_deref() != Some(table.as_str())).then_some(table);
                                        }
                                        // Dropped: the other lines make way.
                                        Drag::Node { .. } => this.lines = None,
                                        Drag::Pan { start, last } if !moved(start, last) => this.selected = None,
                                        _ => {}
                                    }
                                    cx.notify();
                                })
                                .ok();
                            }
                        },
                    );
                }
            },
        )
        .absolute()
        .size_full();

        v_flex()
            .id("diagram-root")
            .size_full()
            .min_w_0()
            .min_h_0()
            .child(mouseup_guard)
            .child(toolbar)
            .child(canvas_div)
    }
}

/// Add one edge to a path: its corners, rounded.
fn stroke_line(
    b: &mut PathBuilder,
    points: &[(f32, f32)],
    z: f32,
    to_screen: &impl Fn((f32, f32)) -> gpui::Point<Pixels>,
) {
    b.move_to(to_screen(points[0]));
    for w in points.windows(3) {
        let (a, corner, c) = (w[0], w[1], w[2]);
        let reach = |p: (f32, f32)| (p.0 - corner.0).abs() + (p.1 - corner.1).abs();
        let r = EDGE_RADIUS.min(reach(a) / 2.).min(reach(c) / 2.);
        let towards = |p: (f32, f32)| {
            let t = r / reach(p).max(0.01);
            (corner.0 + (p.0 - corner.0) * t, corner.1 + (p.1 - corner.1) * t)
        };
        b.line_to(to_screen(towards(a)));
        // Too small to see a curve in.
        if r * z < 1. {
            b.line_to(to_screen(corner));
        } else {
            b.curve_to(to_screen(towards(c)), to_screen(corner));
        }
    }
    b.line_to(to_screen(points[points.len() - 1]));
}

/// The relations whose tables and columns are all on the canvas (with
/// their index), as links between cards.
fn links_of(tables: &[Arc<TableMeta>], relations: &[Relation]) -> Vec<(usize, Link)> {
    let card: HashMap<&str, usize> = tables.iter().enumerate().map(|(i, t)| (t.name.as_str(), i)).collect();
    let row = |t: usize, column: &str| tables[t].columns.iter().position(|c| c.name == column);
    let offset = |row: usize| HEADER_H + ROW_H * (row as f32 + 0.5);
    let mut nets: HashMap<(usize, usize), usize> = HashMap::new();
    let mut links = Vec::new();
    for (i, r) in relations.iter().enumerate() {
        let (Some(&from), Some(&to)) = (card.get(r.from_table.as_str()), card.get(r.to_table.as_str())) else {
            continue;
        };
        let (Some(from_row), Some(to_row)) = (row(from, &r.from_column), row(to, &r.to_column)) else {
            continue;
        };
        let next = nets.len();
        let net = *nets.entry((to, to_row)).or_insert(next);
        links.push((i, Link { from, to, from_off: offset(from_row), to_off: offset(to_row), net }));
    }
    links
}

/// The automatic layout: table name -> top-left origin.
fn layout_of(tables: &[Arc<TableMeta>], relations: &[Relation]) -> HashMap<String, (f32, f32)> {
    let heights: Vec<f32> = tables.iter().map(|t| node_height(t)).collect();
    let links: Vec<Link> = links_of(tables, relations).into_iter().map(|(_, l)| l).collect();
    tables.iter().map(|t| t.name.clone()).zip(layout(NODE_W, &heights, &links)).collect()
}
