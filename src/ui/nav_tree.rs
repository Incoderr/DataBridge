//! Database explorer: the island right of the rail. Port of the web app's
//! `fileTree.tsx`.
//!
//! schema → Tables / Views / Routines → object → columns. The connection
//! itself is the panel's header, not a tree level, so objects sit two
//! indents deep. Sizes come from `ui::tokens`.
//!
//! The tree body scrolls and is virtualized (`v_virtual_list`): every
//! frame `visible_tree_rows` rebuilds a flat *data* model of the visible
//! nodes, and only the on-screen slice of that model is turned into
//! elements — a schema with thousands of tables costs one cheap pass,
//! not thousands of element trees.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    Anchor, AnyElement, App, ClickEvent, ClipboardItem, Context, Div, ElementId, FontWeight, Hsla,
    IntoElement, MouseButton, ParentElement, SharedString, Stateful, Styled, WeakEntity, Window,
    div, px, relative, size, svg,
};
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_component::input::Input;
use gpui_component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_component::scroll::Scrollbar;
use gpui_component::skeleton::Skeleton;
use gpui_component::tooltip::Tooltip;
use gpui_component::{h_flex, v_flex, v_virtual_list, Icon, IconName, Sizable as _, Size};

use crate::core::model::{group_digits, NodeKind, TableMeta};
use crate::ui::app::DataBridge;
use crate::ui::theme;

pub type SelectedPath = Option<(String, String)>;

// ---------------- row model ----------------

/// Empty-note metrics: `note_row` renders with exactly these, so the
/// virtual list can position note rows without measuring them.
const NOTE_PAD_Y: f32 = 28.;
const NOTE_LINE_H: f32 = 18.;
const NOTE_GAP: f32 = 4.;

/// Fixed slots keep labels aligned on every level.
const CHEVRON_W: f32 = 16.;
/// Right margin of every row: the overlay scrollbar's thumb (gpui-base
/// `scrollbar.rs`: 4 px inset + 8 px while hovered) sits over this strip.
const SCROLLBAR_GUTTER: f32 = 12.;
const ICON_W: f32 = 18.;

fn note_height(lines: usize) -> f32 {
    let lines = lines.max(1) as f32;
    NOTE_PAD_Y * 2. + lines * NOTE_LINE_H + (lines - 1.) * NOTE_GAP
}

/// One visible tree row, as data. The virtual list converts only the
/// on-screen range of these into elements.
pub enum TreeRow {
    /// A schema: expandable, with its diagram / new-table actions.
    /// `pubsub`: the store has Pub/Sub (Redis) and no relations, so the
    /// row offers Pub/Sub instead of the diagram.
    Schema { name: String, open: bool, can_create: bool, pubsub: bool },
    /// Tables / Views / Routines of a schema.
    Group { label: SharedString, count: usize, node_id: String, open: bool },
    /// Table / view / routine — opens a records tab. `open` is `None` when
    /// it has no columns to show (routines; a collection read empty);
    /// `sql`: the store speaks SQL.
    Leaf { meta: Arc<TableMeta>, schema: String, selected: bool, open: Option<bool>, sql: bool },
    /// A column of an expanded table.
    Column { meta: Arc<TableMeta>, schema: String, ix: usize },
    /// Empty-state / no-match note. Lines render single-line truncated at
    /// a fixed line height, so the height is exactly `note_height(len)`.
    Note { lines: Vec<String> },
    /// Placeholder while the first schema load runs: an indented bar of
    /// `width` (a fraction of the row).
    Skeleton { depth: usize, width: f32 },
}

impl TreeRow {
    /// The height the virtual list reserves for this row. Every height is
    /// known up-front — that is what makes the list virtualizable.
    fn height(&self) -> f32 {
        match self {
            Self::Schema { .. } | Self::Group { .. } | Self::Leaf { .. } | Self::Skeleton { .. } => {
                theme::ROW_H
            }
            Self::Column { .. } => theme::ROW_DENSE_H,
            Self::Note { lines } => note_height(lines.len()),
        }
    }
}

/// The `expanded` id of a table's column list.
pub fn leaf_id(schema: &str, name: &str) -> String {
    format!("t:{schema}:{name}")
}

fn glyph(path: impl Into<SharedString>, size: f32, color: Hsla) -> AnyElement {
    svg()
        .path(path)
        .size(theme::scaled(size))
        .flex_none()
        .text_color(color)
        .into_any_element()
}

/// Glyph of a table / view / routine in its kind's color.
fn kind_glyph(kind: NodeKind, p: &theme::Palette) -> (&'static str, Hsla) {
    match kind {
        NodeKind::View => ("icons/eye.svg", p.chart_2),
        NodeKind::Function | NodeKind::Procedure => ("icons/sigma.svg", p.chart_3),
        _ => ("icons/table.svg", p.primary),
    }
}

fn chevron(open: bool, color: Hsla) -> AnyElement {
    let icon = if open {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    };
    Icon::new(icon)
        .size(theme::scaled(theme::ICON_SM))
        .text_color(color)
        .into_any_element()
}

/// A fixed-width, centered cell of a row (chevron, icon).
fn slot(w: f32) -> Div {
    div()
        .w(theme::scaled(w))
        .h_full()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
}

impl DataBridge {
    pub fn render_nav_tree(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        // Rebuild the flat visible-row model first (pure data), then let
        // the virtual list render only the on-screen slice of it.
        let selected = self.selected_path();
        let rows = self.visible_tree_rows(&selected);
        self.nav_rows = rows;

        v_flex()
            .id("nav-tree")
            .w(px(self.nav_width))
            .min_w(px(180.))
            .flex_none()
            .h_full()
            .bg(p.tree_bg)
            .text_color(p.tree_fg)
            .rounded(px(theme::RADIUS_LG))
            .border_1()
            .border_color(p.toolbar_border)
            .overflow_hidden()
            .child(self.render_nav_header(&p, cx))
            .child(
                div()
                    .flex_none()
                    .px(theme::scaled(theme::SPACE_MD))
                    .pb(theme::scaled(theme::SPACE_MD))
                    .child(
                        Input::new(&self.search)
                            .prefix(glyph("icons/search.svg", theme::ICON_MD, p.muted_fg))
                            .cleanable(true),
                    ),
            )
            // tree body — virtualized scroll: `nav_rows` is the flat model,
            // the list turns only the visible range into elements and the
            // scrollbar overlays the same container.
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .pb(theme::scaled(theme::SPACE_XS))
                    .child(
                        v_virtual_list(
                            cx.entity(),
                            "nav-tree-rows",
                            Rc::new(
                                self.nav_rows
                                    .iter()
                                    .map(|row| size(px(0.), px(row.height() * p.scale)))
                                    .collect::<Vec<_>>(),
                            ),
                            |this: &mut DataBridge,
                             range: Range<usize>,
                             _window: &mut Window,
                             cx: &mut Context<DataBridge>| {
                                let p = theme::palette(cx);
                                range
                                    .filter_map(|ix| {
                                        this.nav_rows.get(ix).map(|row| {
                                            // Root-laid virtual items shrink-wrap to
                                            // their content; the full-width wrapper
                                            // restores the stretch behavior of the
                                            // plain flex column this tree used before,
                                            // so hover/selection span the whole row.
                                            v_flex()
                                                .w_full()
                                                .child(render_tree_row(row, &p, cx))
                                                .into_any_element()
                                        })
                                    })
                                    .collect::<Vec<AnyElement>>()
                            },
                        )
                        // Keep the scroll position on the entity; the same
                        // handle drives the scrollbar overlay below.
                        .track_scroll(&self.tree_scroll),
                    )
                    .child(Scrollbar::vertical(&self.tree_scroll)),
            )
    }

    /// Connection name over its database, and the tree's tools.
    fn render_nav_header(&self, p: &theme::Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let conn = self
            .active_conn
            .as_ref()
            .expect("render_nav_tree requires an active connection");
        let database = Some(conn.database.clone()).filter(|d| !d.is_empty() && *d != conn.name);
        let only_tables = self.filter_only_tables;

        h_flex()
            .h(theme::scaled(theme::HEADER_H))
            .flex_none()
            .items_center()
            .gap(theme::scaled(theme::SPACE_2XS))
            .pl(theme::scaled(theme::SPACE_LG))
            .pr(theme::scaled(theme::SPACE_SM))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(theme::scaled(theme::TEXT_MD))
                            .line_height(theme::scaled(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(conn.name.clone()),
                    )
                    .when_some(database, |this, db| {
                        this.child(
                            div()
                                .truncate()
                                .text_size(theme::scaled(theme::TEXT_XS))
                                .line_height(theme::scaled(14.))
                                .text_color(p.muted_fg)
                                .child(db),
                        )
                    }),
            )
            .child(
                Button::new("tree-filter")
                    .ghost()
                    .icon(Icon::empty().path("icons/filter.svg").text_color(if only_tables {
                        p.selection_soft_fg
                    } else {
                        p.muted_fg
                    }))
                    .when(only_tables, |b| b.bg(p.selection_soft))
                    .tooltip(tr!("tree.only_tables"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.filter_only_tables = !this.filter_only_tables;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("tree-collapse")
                    .ghost()
                    .icon(Icon::empty().path("icons/collapse-all.svg").text_color(p.muted_fg))
                    .tooltip(tr!("tree.collapse_all"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.expanded.clear();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("tree-reload")
                    .ghost()
                    .icon(Icon::empty().path("icons/refresh-cw.svg").text_color(p.muted_fg))
                    .tooltip(crate::ui::keymap::with_shortcut(
                        tr!("sidebar.refresh"),
                        "app.refresh",
                        cx,
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            )
    }

    /// The flat list of visible tree rows, honoring expansion + search
    /// filter. Pure data — cheap to rebuild every frame; only the
    /// on-screen slice is ever turned into elements.
    fn visible_tree_rows(&self, selected: &SelectedPath) -> Vec<TreeRow> {
        let mut rows: Vec<TreeRow> = Vec::new();

        if self.schemas_loading {
            // The shape of a typical tree: schema, its group, a few tables.
            const SHAPE: [(usize, f32); 9] = [
                (0, 0.45),
                (1, 0.35),
                (2, 0.6),
                (2, 0.5),
                (2, 0.7),
                (2, 0.45),
                (2, 0.55),
                (1, 0.3),
                (2, 0.5),
            ];
            rows.extend(SHAPE.iter().map(|&(depth, width)| TreeRow::Skeleton { depth, width }));
            return rows;
        }
        if self.schemas.is_empty() {
            rows.push(TreeRow::Note {
                lines: vec![tr!("tree.no_objects").into()],
            });
            return rows;
        }

        let q = self.query.trim().to_lowercase();
        let matches = |label: &str| q.is_empty() || label.to_lowercase().contains(&q);
        let can_create = self.can_create_tables();
        let pubsub = self.has_pubsub();
        let expanded = &self.expanded;
        let probed = &self.probed;

        for sch in &self.schemas {
            let filtered = |list: &[Arc<TableMeta>]| -> Vec<Arc<TableMeta>> {
                list.iter().filter(|t| matches(&t.name)).cloned().collect()
            };
            // (id, label, objects, shown even when empty)
            let mut groups = vec![(
                "tables",
                tr!("tree.tables"),
                filtered(&sch.tables),
                q.is_empty(),
            )];
            if !self.filter_only_tables {
                groups.push(("views", tr!("tree.views"), filtered(&sch.views), false));
                groups.push(("routines", tr!("tree.routines"), filtered(&sch.functions), false));
            }
            if !matches(&sch.name) && groups.iter().all(|g| g.2.is_empty()) {
                continue;
            }

            let open = expanded.contains(&format!("s:{}", sch.name));
            rows.push(TreeRow::Schema {
                name: sch.name.clone(),
                open,
                can_create,
                pubsub,
            });
            if !open {
                continue;
            }

            for (key, label, objects, always) in groups {
                if objects.is_empty() && !always {
                    continue;
                }
                let node_id = format!("ss:{}:{key}", sch.name);
                let open = expanded.contains(&node_id);
                rows.push(TreeRow::Group {
                    label,
                    count: objects.len(),
                    node_id,
                    open,
                });
                if !open {
                    continue;
                }
                for meta in objects {
                    // Tables and views always offer their columns: unknown
                    // ones (MongoDB collections not opened yet) are read on
                    // expand. Routines, and leaves a read found no columns
                    // for, have nothing to expand.
                    let id = leaf_id(&sch.name, &meta.name);
                    let expandable = if meta.columns.is_empty() {
                        !matches!(meta.kind, NodeKind::Function | NodeKind::Procedure)
                            && !probed.contains(&id)
                    } else {
                        true
                    };
                    let open = expandable.then(|| expanded.contains(&id));
                    rows.push(TreeRow::Leaf {
                        meta: meta.clone(),
                        schema: sch.name.clone(),
                        selected: selected
                            .as_ref()
                            .is_some_and(|(s, n)| s == &sch.name && n == &meta.name),
                        open,
                        sql: can_create,
                    });
                    if open == Some(true) {
                        rows.extend((0..meta.columns.len()).map(|ix| TreeRow::Column {
                            meta: meta.clone(),
                            schema: sch.name.clone(),
                            ix,
                        }));
                    }
                }
            }
        }

        if rows.is_empty() {
            rows.push(TreeRow::Note {
                lines: vec![tr!("tree.no_matches", q = q).to_string()],
            });
        }

        rows
    }
}

/// Turn one model row into its element. Called only for visible rows.
fn render_tree_row(row: &TreeRow, p: &theme::Palette, cx: &mut Context<DataBridge>) -> AnyElement {
    match row {
        TreeRow::Schema { name, open, can_create, pubsub } => {
            schema_row(name, *open, *can_create, *pubsub, p, cx)
        }
        TreeRow::Group { label, count, node_id, open } => {
            group_row(label.clone(), *count, node_id, *open, p, cx)
        }
        TreeRow::Leaf { meta, schema, selected, open, sql } => {
            leaf_row(meta, schema, *selected, *open, *sql, p, cx)
        }
        TreeRow::Column { meta, schema, ix } => column_row(meta, schema, *ix, p, cx),
        TreeRow::Note { lines } => note_row(lines, p).into_any_element(),
        TreeRow::Skeleton { depth, width } => skeleton_row(*depth, *width),
    }
}

/// A loading placeholder laid out like a row (same inset and indent);
/// the kit's `Skeleton` paints with the palette's `skeleton` token.
fn skeleton_row(depth: usize, width: f32) -> AnyElement {
    div()
        .h(theme::scaled(theme::ROW_H))
        .ml(theme::scaled(theme::SPACE_XS))
        .mr(px(SCROLLBAR_GUTTER))
        .pl(theme::scaled(theme::SPACE_XS + depth as f32 * theme::INDENT))
        .pr(theme::scaled(theme::SPACE_SM))
        .flex()
        .items_center()
        .gap(theme::scaled(theme::SPACE_SM))
        .child(Skeleton::new().size_4().flex_none().rounded(px(theme::RADIUS_SM)))
        .child(
            div()
                .flex_1()
                .child(Skeleton::new().h_3().w(relative(width)).rounded(px(theme::RADIUS_SM))),
        )
        .into_any_element()
}

/// What every row shares: height, inset from the island's edge, indent with
/// its guide lines, soft corners, hover (`hover`: its fill — gpui allows
/// one hover style per element).
fn row_base(id: String, depth: usize, h: f32, hover: Hsla, p: &theme::Palette) -> Stateful<Div> {
    let group = SharedString::from(id.clone());
    div()
        .id(ElementId::Name(id.into()))
        .group(group)
        .relative()
        .h(theme::scaled(h))
        .ml(theme::scaled(theme::SPACE_XS))
        // Clear the overlay scrollbar's thumb so it never covers counts
        // and the "⋮" at the row's right edge.
        .mr(px(SCROLLBAR_GUTTER))
        .pl(theme::scaled(theme::SPACE_XS + depth as f32 * theme::INDENT))
        .pr(theme::scaled(theme::SPACE_SM))
        .flex()
        .items_center()
        .gap(theme::scaled(theme::SPACE_XS))
        .rounded(px(theme::RADIUS_SM))
        .text_size(theme::scaled(theme::TEXT_MD))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        // Guides run under the chevrons of the levels above; schemas are
        // roots and draw none.
        .children((1..depth).map(|level| {
            let x = theme::SPACE_XS + level as f32 * theme::INDENT + CHEVRON_W / 2.;
            div()
                .absolute()
                .top_0()
                .left(theme::scaled(x))
                .h_full()
                .w(px(1.))
                .bg(p.guide)
        }))
}

/// The muted number / type at a row's right edge.
fn row_meta(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex_none()
        .text_size(theme::scaled(theme::TEXT_XS))
        .text_color(color)
        .child(text.into())
}

/// A small icon button inside a row.
fn row_action(
    id: String,
    path: &'static str,
    tip: SharedString,
    p: &theme::Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (hover_bg, hover_fg) = (p.accent, p.foreground);
    div()
        .id(ElementId::Name(id.into()))
        .size(theme::scaled(theme::ROW_ACTION))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_XS))
        .text_color(p.muted_fg)
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .tooltip(move |_, cx| cx.new(|_| Tooltip::new(tip.clone())).into())
        // The row under it must not react to this click.
        .on_click(move |e, window, cx| {
            cx.stop_propagation();
            on_click(e, window, cx);
        })
        .child(Icon::empty().path(path).size(theme::scaled(theme::ICON_MD)))
}

fn copy_item(name: String) -> PopupMenuItem {
    PopupMenuItem::new(tr!("tree.copy_name"))
        .icon(IconName::Copy)
        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(name.clone())))
}

fn schema_row(
    name: &str,
    open: bool,
    can_create: bool,
    pubsub: bool,
    p: &theme::Palette,
    cx: &mut Context<DataBridge>,
) -> AnyElement {
    let node = format!("s:{name}");
    let app = cx.entity().downgrade();
    let (diagram, create, menu_name) = (name.to_string(), name.to_string(), name.to_string());
    row_base(node.clone(), 0, theme::ROW_H, p.tree_hover, p)
        .child(slot(CHEVRON_W).child(chevron(open, p.muted_fg)))
        .child(slot(ICON_W).child(glyph("icons/database.svg", theme::ICON_MD, p.muted_fg)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.tree_fg)
                .child(name.to_string()),
        )
        .child(if pubsub {
            row_action(
                format!("ps:{name}"),
                "icons/radio.svg",
                tr!("pubsub.tab"),
                p,
                cx.listener(|this, _, window, cx| this.open_pubsub(window, cx)),
            )
        } else {
            row_action(
                format!("d:{name}"),
                "icons/schema.svg",
                tr!("tree.diagram"),
                p,
                cx.listener(move |this, _, window, cx| this.open_diagram(&diagram, window, cx)),
            )
        })
        .when(can_create, |this| {
            this.child(row_action(
                format!("nt:{name}"),
                "icons/plus.svg",
                tr!("common.new_table"),
                p,
                cx.listener(move |this, _, window, cx| this.open_create_table(&create, window, cx)),
            ))
        })
        .on_click(cx.listener(move |this, _, window, cx| this.toggle_node(&node, window, cx)))
        .context_menu(move |menu, _, _| {
            let (diagram_app, create_app) = (app.clone(), app.clone());
            let (diagram, create) = (menu_name.clone(), menu_name.clone());
            let mut menu = if pubsub {
                menu.item(
                    PopupMenuItem::new(tr!("pubsub.tab"))
                        .icon(Icon::empty().path("icons/radio.svg"))
                        .on_click(move |_, window, cx| {
                            diagram_app.update(cx, |this, cx| this.open_pubsub(window, cx)).ok();
                        }),
                )
            } else {
                menu.item(
                    PopupMenuItem::new(tr!("tree.diagram"))
                        .icon(Icon::empty().path("icons/schema.svg"))
                        .on_click(move |_, window, cx| {
                            diagram_app
                                .update(cx, |this, cx| this.open_diagram(&diagram, window, cx))
                                .ok();
                        }),
                )
            };
            if can_create {
                menu = menu.item(
                    PopupMenuItem::new(tr!("common.new_table"))
                        .icon(IconName::Plus)
                        .on_click(move |_, window, cx| {
                            create_app
                                .update(cx, |this, cx| this.open_create_table(&create, window, cx))
                                .ok();
                        }),
                );
            }
            menu.separator().item(copy_item(menu_name.clone()))
        })
        .into_any_element()
}

fn group_row(
    label: SharedString,
    count: usize,
    node_id: &str,
    open: bool,
    p: &theme::Palette,
    cx: &mut Context<DataBridge>,
) -> AnyElement {
    let node = node_id.to_string();
    row_base(node.clone(), 1, theme::ROW_H, p.tree_hover, p)
        .text_color(p.muted_fg)
        .child(slot(CHEVRON_W).child(chevron(open, p.muted_fg)))
        .child(div().flex_1().min_w_0().truncate().child(label))
        .child(row_meta(count.to_string(), p.muted_fg))
        .on_click(cx.listener(move |this, _, window, cx| this.toggle_node(&node, window, cx)))
        .into_any_element()
}

/// A table / view / routine. A click opens its tab, the chevron its
/// columns; the "⋮" shown on hover is the context menu.
fn leaf_row(
    meta: &Arc<TableMeta>,
    schema: &str,
    selected: bool,
    open: Option<bool>,
    sql: bool,
    p: &theme::Palette,
    cx: &mut Context<DataBridge>,
) -> AnyElement {
    let id = leaf_id(schema, &meta.name);
    let group = SharedString::from(id.clone());
    let (path, color) = kind_glyph(meta.kind, p);
    // On the selected row everything takes the selection's foreground — the
    // primary-colored table glyph would melt into the fill.
    let (fg, sub, icon_color) = if selected {
        (p.selection_fg, p.selection_fg, p.selection_fg)
    } else {
        (p.tree_fg, p.muted_fg, color)
    };
    let selection = p.selection;
    let menu = LeafMenu {
        app: cx.entity().downgrade(),
        schema: schema.to_string(),
        meta: meta.clone(),
        sql,
    };
    let dropdown = menu.clone();
    let node = (schema.to_string(), meta.clone());
    let toggle = id.clone();
    let probe = meta.clone();

    let hover = if selected { selection } else { p.tree_hover };
    row_base(id.clone(), 2, theme::ROW_H, hover, p)
        .text_color(fg)
        .when(selected, |this| this.bg(selection))
        .child(slot(CHEVRON_W).when_some(open, |this, open| {
            this.child(
                slot(CHEVRON_W)
                    .id("chevron")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.toggle_node(&toggle, window, cx);
                        if this.expanded.contains(&toggle) {
                            this.probe_columns(probe.clone(), cx);
                        }
                    }))
                    .child(chevron(open, sub)),
            )
        }))
        .child(slot(ICON_W).child(glyph(path, theme::ICON_MD, icon_color)))
        .child(div().flex_1().min_w_0().truncate().child(meta.name.clone()))
        // Row count, swapped for the "⋮" while the row is hovered.
        .child(
            h_flex()
                .relative()
                .flex_none()
                .justify_end()
                .min_w(theme::scaled(theme::ROW_ACTION))
                .h_full()
                .when(meta.row_count > 0, |this| {
                    this.child(
                        row_meta(group_digits(meta.row_count), sub)
                            .group_hover(group.clone(), |s| s.invisible()),
                    )
                })
                .child(
                    h_flex()
                        .absolute()
                        .top_0()
                        .right_0()
                        .h_full()
                        .invisible()
                        .group_hover(group, |s| s.visible())
                        // Keep the press from opening the table.
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            Button::new(SharedString::from(format!("more:{id}")))
                                .custom(
                                    ButtonCustomVariant::new(cx)
                                        .foreground(sub)
                                        .hover(fg.opacity(0.14))
                                        .active(fg.opacity(0.2)),
                                )
                                .with_size(Size::Size(px(theme::ROW_ACTION * p.scale)))
                                .icon(IconName::EllipsisVertical)
                                .tooltip(tr!("tree.more"))
                                .dropdown_menu_with_anchor(Anchor::TopRight, move |m, _, _| {
                                    dropdown.build(m)
                                }),
                        ),
                ),
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            let (schema, meta) = &node;
            this.open_tab(schema, meta.clone(), window, cx);
        }))
        .context_menu(move |m, _, _| menu.build(m))
        .into_any_element()
}

/// The menu of a table / view / routine: right click and "⋮".
#[derive(Clone)]
struct LeafMenu {
    app: WeakEntity<DataBridge>,
    schema: String,
    meta: Arc<TableMeta>,
    /// Offer a seeded query tab.
    sql: bool,
}

impl LeafMenu {
    fn item(
        &self,
        label: SharedString,
        icon: Icon,
        run: fn(&mut DataBridge, &str, Arc<TableMeta>, &mut Window, &mut Context<DataBridge>),
    ) -> PopupMenuItem {
        let Self { app, schema, meta, .. } = self.clone();
        PopupMenuItem::new(label).icon(icon).on_click(move |_, window, cx| {
            app.update(cx, |this, cx| run(this, &schema, meta.clone(), window, cx))
                .ok();
        })
    }

    fn build(&self, menu: PopupMenu) -> PopupMenu {
        let mut menu = menu.item(self.item(
            tr!("tree.open"),
            Icon::new(IconName::ArrowRight),
            |this, schema, meta, window, cx| this.open_tab(schema, meta, window, cx),
        ));
        if self.sql && self.meta.kind.drop_keyword().is_some() {
            menu = menu.item(self.item(
                tr!("tree.query"),
                Icon::new(IconName::SquareTerminal),
                |this, schema, meta, window, cx| this.open_select(schema, &meta.name, window, cx),
            ));
        }
        menu = menu.item(copy_item(self.meta.name.clone()));
        // Only droppable objects (tables, views).
        if self.meta.kind.drop_keyword().is_some() {
            let label = if self.meta.kind == NodeKind::View {
                tr!("tree.drop_view")
            } else {
                tr!("tree.drop_table")
            };
            menu = menu.separator().item(self.item(
                label,
                Icon::empty().path("icons/trash.svg"),
                |this, schema, meta, _, cx| this.ask_drop(schema, meta, cx),
            ));
        }
        menu
    }
}

/// A column of an expanded table: key / kind glyph, name, type. A click
/// opens the table.
fn column_row(
    meta: &Arc<TableMeta>,
    schema: &str,
    ix: usize,
    p: &theme::Palette,
    cx: &mut Context<DataBridge>,
) -> AnyElement {
    let Some(col) = meta.columns.get(ix) else {
        return div().into_any_element();
    };
    let icon = if col.primary_key {
        glyph("icons/key.svg", theme::ICON_SM, p.number)
    } else {
        glyph("icons/column.svg", theme::ICON_SM, theme::kind_color(&col.kind, p))
    };
    let node = (schema.to_string(), meta.clone());
    let name = col.name.clone();
    row_base(
        format!("c:{schema}:{}:{}", meta.name, col.name),
        3,
        theme::ROW_DENSE_H,
        p.tree_hover,
        p,
    )
    .text_size(theme::scaled(theme::TEXT_SM))
    .text_color(p.tree_fg)
    .child(slot(CHEVRON_W).child(icon))
    .child(div().flex_1().min_w_0().truncate().child(col.name.clone()))
    .child(
        row_meta(col.type_.clone(), p.muted_fg)
            .max_w(relative(0.45))
            .truncate()
            .font_family(theme::MONO_FONT),
    )
    .on_click(cx.listener(move |this, _, window, cx| {
        let (schema, meta) = &node;
        this.open_tab(schema, meta.clone(), window, cx);
    }))
    .context_menu(move |menu, _, _| menu.item(copy_item(name.clone())))
    .into_any_element()
}

/// The empty-state / no-match note. Lines render single-line truncated at
/// a fixed line height, so the row's natural height is exactly
/// `note_height(lines)` — the virtual list needs no measuring.
fn note_row(lines: &[String], p: &theme::Palette) -> Div {
    v_flex()
        .px_4()
        .py(theme::scaled(NOTE_PAD_Y))
        .gap(theme::scaled(NOTE_GAP))
        .text_size(theme::scaled(theme::TEXT_MD))
        .line_height(theme::scaled(NOTE_LINE_H))
        .text_color(p.muted_fg)
        .children(
            lines
                .iter()
                .map(|line| div().min_w_0().truncate().child(line.clone())),
        )
}
