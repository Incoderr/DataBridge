//! Draws a `core::chart::ChartData` with gpui-component's charts (bar,
//! line, area, pie). Colors come from the palette's `chart_1..5`; the
//! data arrives already aggregated and capped, so this is presentation
//! only. [`ChartPanel`] is the interactive chart of one result set (kind /
//! X / Y / aggregation controls plus the plot), shared by the SQL tab's
//! results pane (`ui/query.rs`) and the table tab's Chart view
//! (`ui/workspace.rs`); [`chart_element`] alone draws the AI chat's charts.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Hsla, IntoElement, Render, SharedString, Window, div, px, svg};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::chart::{AreaChart, BarChart, LineChart, PieChart};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::{Disableable, Selectable as _, h_flex, v_flex};

use crate::core::chart::{self, Agg, ChartData, ChartKind, ChartRequest, ChartSpec, short_number};
use crate::core::model::{ColumnMeta, Row};
use crate::ui::theme;

/// One point: its label, every series' value, and its position (pie colors).
#[derive(Clone)]
struct Pt {
    label: SharedString,
    vals: Rc<[f64]>,
    ix: usize,
}

pub fn series_colors(cx: &App) -> [Hsla; 5] {
    let p = theme::palette(cx);
    [p.chart_1, p.chart_2, p.chart_3, p.chart_4, p.chart_5]
}

/// The Y axis title: the aggregation and, for one series, its column
/// (`Sum · price`); several series are named by the legend.
fn y_title(data: &ChartData, spec: &ChartSpec) -> SharedString {
    match (spec.agg, data.series.as_slice()) {
        (Agg::Count, _) => tr!("chart.agg_count"),
        (agg, [one]) => format!("{} · {}", agg_label(agg), one.name).into(),
        (agg, _) => agg_label(agg),
    }
}

/// The chart itself (fills its parent) with its axis titles and value
/// ticks. `key` replays the draw-in animation when the data changes.
pub fn chart_element(data: &ChartData, spec: &ChartSpec, key: u64, cx: &App) -> AnyElement {
    let kind = spec.kind;
    let p = theme::palette(cx);
    let colors = series_colors(cx);
    let pts: Vec<Pt> = data
        .labels
        .iter()
        .enumerate()
        .map(|(i, l)| Pt {
            label: l.clone().into(),
            vals: data.series.iter().map(|s| s.values.get(i).copied().unwrap_or(0.)).collect(),
            ix: i,
        })
        .collect();
    let n = pts.len();
    // Thin out X labels on long axes (≈ 6–8 visible: date labels are
    // wide, and the results pane is often narrow).
    let tick_margin = n.div_ceil(8).max(1);
    let fmt = |v: f64| SharedString::from(short_number(v));

    let chart = match kind {
        ChartKind::Bar => {
            let c = colors[0];
            BarChart::new(pts)
                .appear_key(key)
                .band(|p: &Pt| p.label.clone())
                .value(|p: &Pt| p.vals[0])
                .fill(move |_, _, _, _| c)
                // A handful of bars must not turn into slabs.
                .max_band_width(px(56.))
                .value_axis(true)
                .tick_margin(tick_margin)
                .value_tick_format(fmt)
                .tooltip_title(|p: &Pt| p.label.clone())
                .tooltip_value(|_, v| short_number(v).into())
                .into_any_element()
        }
        // The kit's LineChart draws a single series (a second `.y()`
        // replaces the first), so several lines are an AreaChart without
        // fill; the area tooltip lists every series.
        ChartKind::Line if data.series.len() == 1 => {
            // Straight segments: the kit's default natural spline overshoots
            // the data (above the top tick, below zero) on uneven values.
            let mut chart = LineChart::new(pts)
                .appear_key(key)
                .linear()
                .y_axis(true)
                .x(|p: &Pt| p.label.clone())
                .tick_margin(tick_margin)
                .y_tick_format(fmt)
                .tooltip_title(|p: &Pt| p.label.clone())
                .y(|p: &Pt| p.vals[0])
                .stroke(colors[0])
                .name(data.series[0].name.clone());
            if n <= 60 {
                chart = chart.dot();
            }
            chart.into_any_element()
        }
        ChartKind::Line | ChartKind::Area => {
            let fill = kind == ChartKind::Area;
            let mut chart = AreaChart::new(pts)
                .appear_key(key)
                .y_axis(true)
                .x(|p: &Pt| p.label.clone())
                .tick_margin(tick_margin)
                .y_tick_format(fmt)
                .tooltip_title(|p: &Pt| p.label.clone());
            for (s, series) in data.series.iter().enumerate() {
                let c = colors[s % colors.len()];
                chart = chart
                    .y(move |p: &Pt| p.vals[s])
                    .stroke(c)
                    .fill(if fill { c.opacity(0.25) } else { c.opacity(0.) })
                    // Per series, like stroke / fill (see Line).
                    .linear()
                    .name(series.name.clone());
            }
            chart.into_any_element()
        }
        ChartKind::Pie => PieChart::new(pts)
            .appear_key(key)
            .value(|p: &Pt| p.vals[0].max(0.) as f32)
            .color(move |p: &Pt| colors[p.ix % colors.len()])
            .inner_radius_ratio(0.55)
            .pad_angle(0.01)
            .label(|p: &Pt| p.label.clone())
            .tooltip_name(|p: &Pt| p.label.clone())
            .tooltip_value(|_, v, _| short_number(v as f64).into())
            .into_any_element(),
    };
    if kind == ChartKind::Pie {
        return div().size_full().p_3().child(chart).into_any_element();
    }
    let title = |text: SharedString| {
        div()
            .flex_none()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(theme::scaled(theme::TEXT_XS))
            .text_color(p.muted_fg)
            .child(text)
    };
    v_flex()
        .size_full()
        .p_3()
        .gap_1()
        // Y above its axis (the value ticks sit right under it), X under
        // the band / time axis.
        .child(h_flex().gap_1().child(title(format!("↑ {}", y_title(data, spec)).into())))
        .child(div().flex_1().min_h_0().child(chart))
        .child(h_flex().justify_center().child(title(format!("{} →", data.x_name).into())))
        .into_any_element()
}

/// Series legend (line / area with more than one series).
pub fn legend(data: &ChartData, cx: &App) -> AnyElement {
    let p = theme::palette(cx);
    let colors = series_colors(cx);
    let mut row = h_flex().gap_3().flex_wrap();
    for (s, series) in data.series.iter().enumerate() {
        row = row.child(
            h_flex()
                .gap_1()
                .items_center()
                .child(div().size(theme::scaled(8.)).rounded_full().bg(colors[s % colors.len()]))
                .child(
                    div()
                        .text_size(theme::scaled(theme::TEXT_SM))
                        .text_color(p.muted_fg)
                        .font_family(theme::MONO_FONT)
                        .child(series.name.clone()),
                ),
        );
    }
    row.into_any_element()
}

// ---------------- interactive chart of a result set ----------------

/// Chart kind icons (Lucide).
pub fn kind_icon(k: ChartKind) -> &'static str {
    match k {
        ChartKind::Bar => "icons/chart-column.svg",
        ChartKind::Line => "icons/chart-line.svg",
        ChartKind::Area => "icons/chart-area.svg",
        ChartKind::Pie => "icons/chart-pie.svg",
    }
}

fn kind_label(k: ChartKind) -> SharedString {
    match k {
        ChartKind::Bar => tr!("chart.bar"),
        ChartKind::Line => tr!("chart.line"),
        ChartKind::Area => tr!("chart.area"),
        ChartKind::Pie => tr!("chart.pie"),
    }
}

fn agg_label(a: Agg) -> SharedString {
    match a {
        Agg::Sum => tr!("chart.agg_sum"),
        Agg::Avg => tr!("chart.agg_avg"),
        Agg::Min => tr!("chart.agg_min"),
        Agg::Max => tr!("chart.agg_max"),
        Agg::Count => tr!("chart.agg_count"),
    }
}

/// The chart of one result set: its spec (`None`: nothing plottable),
/// the points built from it, and the controls that change it.
pub struct ChartPanel {
    cols: Vec<ColumnMeta>,
    rows: Rc<Vec<Row>>,
    spec: Option<ChartSpec>,
    data: Rc<ChartData>,
    /// Bumped on every new chart data — replays the draw-in animation.
    seq: u64,
}

impl ChartPanel {
    pub fn new() -> Self {
        Self { cols: Vec::new(), rows: Rc::new(Vec::new()), spec: None, data: Rc::new(ChartData::default()), seq: 0 }
    }

    /// New rows. The settings survive when the columns did not change
    /// (the same query re-run, the next page); otherwise they are
    /// suggested anew.
    pub fn set_result(&mut self, cols: Vec<ColumnMeta>, rows: Rc<Vec<Row>>, cx: &mut Context<Self>) {
        let same_cols = self.cols.len() == cols.len() && self.cols.iter().zip(&cols).all(|(a, b)| a.name == b.name);
        self.cols = cols;
        self.rows = rows;
        if !same_cols || self.spec.is_none() {
            self.spec = chart::suggest(&self.cols, &self.rows);
        }
        self.rebuild_chart();
        cx.notify();
    }

    /// Apply a requested chart to the current rows; `false` when it
    /// resolves to nothing.
    pub fn request(&mut self, req: &ChartRequest, cx: &mut Context<Self>) -> bool {
        let Some(spec) = req.resolve(&self.cols, &self.rows) else { return false };
        self.spec = Some(spec);
        self.rebuild_chart();
        cx.notify();
        true
    }

    /// Something is plottable.
    pub fn has_chart(&self) -> bool {
        self.spec.is_some()
    }

    /// Replay the draw-in animation (the chart was just shown).
    pub fn replay(&mut self, cx: &mut Context<Self>) {
        self.seq += 1;
        cx.notify();
    }
}

impl Default for ChartPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for ChartPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.body(cx))
    }
}

impl ChartPanel {
    fn rebuild_chart(&mut self) {
        self.data = Rc::new(match &self.spec {
            Some(spec) => chart::build(spec, &self.cols, &self.rows, &tr!("chart.other")),
            None => ChartData::default(),
        });
        self.seq += 1;
    }

    fn update_chart(&mut self, f: impl FnOnce(&mut ChartSpec), cx: &mut Context<Self>) {
        if let Some(spec) = &mut self.spec {
            f(spec);
            self.rebuild_chart();
            cx.notify();
        }
    }

    /// Kind / X / Y / aggregation controls (and the clipping note) for
    /// the host's toolbar; empty when nothing is plottable.
    pub fn controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::palette(cx);
        let view = cx.entity().downgrade();
        let icon = |path: &'static str, active: bool| {
            svg().path(path).size_4().flex_none().text_color(if active { p.primary } else { p.muted_fg })
        };
        let sep = || div().mx_1().h(theme::scaled(20.)).w(px(1.)).flex_none().bg(p.toolbar_border);
        let mut bar = h_flex().flex_1().min_w_0().items_center().gap_1();
        let Some(spec) = self.spec.clone() else {
            return bar.into_any_element();
        };
        for k in ChartKind::ALL {
            bar = bar.child(
                Button::new(SharedString::from(format!("chart-kind-{k:?}")))
                    .ghost()
                    .selected(spec.kind == k)
                    .tooltip(kind_label(k))
                    .child(icon(kind_icon(k), spec.kind == k))
                    .on_click(cx.listener(move |this, _, _, cx| this.update_chart(|s| s.kind = k, cx))),
            );
        }
        let names: Vec<String> = self.cols.iter().map(|c| c.name.clone()).collect();
        let numeric: Vec<usize> = (0..names.len())
            .filter(|&i| chart::is_numeric(i, &self.cols, &self.rows))
            .collect();

        let x_menu = {
            let (view, names) = (view.clone(), names.clone());
            let current = spec.x;
            Button::new("chart-x")
                .outline()
                .label(format!("X: {}", names.get(current).cloned().unwrap_or_default()))
                .dropdown_menu(move |menu, _, _| {
                    let mut menu = menu.scrollable(true).max_h(px(320.));
                    for (i, name) in names.iter().enumerate() {
                        let view = view.clone();
                        menu = menu.item(PopupMenuItem::new(name.clone()).checked(i == current).on_click(
                            move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.update_chart(
                                        |s| {
                                            s.x = i;
                                            s.ys.retain(|&y| y != i);
                                        },
                                        cx,
                                    )
                                });
                            },
                        ));
                    }
                    menu
                })
        };
        let y_label = if spec.agg == Agg::Count {
            tr!("chart.agg_count").to_string()
        } else {
            let ys: Vec<&str> = spec
                .ys
                .iter()
                .take(if spec.kind.single_series() { 1 } else { chart::MAX_SERIES })
                .filter_map(|&i| names.get(i).map(String::as_str))
                .collect();
            if ys.is_empty() { "—".into() } else { ys.join(", ") }
        };
        let y_menu = {
            let (view, names, ys) = (view.clone(), names.clone(), spec.ys.clone());
            let numeric = numeric.clone();
            let single = spec.kind.single_series();
            Button::new("chart-y")
                .outline()
                .label(format!("Y: {y_label}"))
                .disabled(numeric.is_empty() || spec.agg == Agg::Count)
                .dropdown_menu(move |menu, _, _| {
                    let mut menu = menu.scrollable(true).max_h(px(320.));
                    for &i in &numeric {
                        let view = view.clone();
                        // Bar / pie draw only the first series.
                        let on = if single { ys.first() == Some(&i) } else { ys.contains(&i) };
                        menu = menu.item(PopupMenuItem::new(names[i].clone()).checked(on).on_click(
                            move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.update_chart(|s| toggle_series(s, i, single), cx)
                                });
                            },
                        ));
                    }
                    menu
                })
        };
        let agg_menu = {
            let view = view.clone();
            let current = spec.agg;
            let has_numeric = !numeric.is_empty();
            let first_num = numeric.iter().copied().find(|&i| i != spec.x);
            Button::new("chart-agg")
                .outline()
                .label(agg_label(current))
                .tooltip(tr!("chart.agg_hint"))
                .dropdown_menu(move |menu, _, _| {
                    let mut menu = menu;
                    for a in Agg::ALL {
                        if a != Agg::Count && !has_numeric {
                            continue;
                        }
                        let view = view.clone();
                        menu = menu.item(PopupMenuItem::new(agg_label(a)).checked(a == current).on_click(
                            move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.update_chart(
                                        |s| {
                                            s.agg = a;
                                            // Back from Count: pick a series.
                                            if a != Agg::Count && s.ys.is_empty() {
                                                if let Some(y) = first_num.filter(|&y| y != s.x) {
                                                    s.ys.push(y);
                                                }
                                            }
                                        },
                                        cx,
                                    )
                                });
                            },
                        ));
                    }
                    menu
                })
        };
        // Bars / slices shown (the biggest, or the first on a sorted axis).
        let top_menu = spec.kind.single_series().then(|| {
            let view = view.clone();
            let current = spec.top;
            Button::new("chart-top")
                .outline()
                .label(tr!("chart.top", n = current))
                .tooltip(tr!("chart.top_hint"))
                .dropdown_menu(move |menu, _, _| {
                    let mut menu = menu;
                    for n in chart::TOP_CHOICES {
                        let view = view.clone();
                        menu = menu.item(PopupMenuItem::new(tr!("chart.top", n = n)).checked(n == current).on_click(
                            move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| this.update_chart(|s| s.top = n, cx));
                            },
                        ));
                    }
                    menu
                })
        });
        bar = bar
            .child(sep())
            .child(x_menu)
            .child(y_menu)
            .child(agg_menu)
            .children(top_menu)
            .child(div().flex_1());
        if self.data.clipped {
            bar = bar.child(
                div()
                    .flex_none()
                    .text_size(theme::scaled(theme::TEXT_XS))
                    .text_color(p.muted_fg)
                    .child(match spec.kind {
                        ChartKind::Bar => tr!("chart.shown", n = self.data.labels.len(), total = self.data.total),
                        ChartKind::Pie => tr!("chart.clipped_categories", n = spec.top),
                        _ => tr!("chart.clipped_points", n = chart::MAX_POINTS),
                    }),
            );
        }
        bar.into_any_element()
    }

    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::palette(cx);
        match &self.spec {
            Some(spec) if !self.data.is_empty() => {
                let chart = chart_element(&self.data, spec, self.seq, cx);
                // Several series: the legend sits above the plot (in the
                // header it wrapped into the toolbar).
                if spec.kind.single_series() || self.data.series.len() < 2 {
                    return chart;
                }
                v_flex()
                    .size_full()
                    .child(
                        h_flex()
                            .flex_none()
                            .justify_end()
                            .px_3()
                            .pt_2()
                            .child(legend(&self.data, cx)),
                    )
                    .child(div().flex_1().min_h_0().child(chart))
                    .into_any_element()
            }
            _ => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(theme::scaled(theme::TEXT_MD))
                .text_color(p.muted_fg)
                .child(tr!("chart.nothing"))
                .into_any_element(),
        }
    }
}

/// Y menu click: bar / pie draw one series (the clicked one becomes it);
/// line / area toggle it (at least one stays, at most `MAX_SERIES`).
fn toggle_series(s: &mut ChartSpec, i: usize, single: bool) {
    if single {
        s.ys.retain(|&y| y != i);
        s.ys.insert(0, i);
    } else if s.ys.contains(&i) {
        if s.ys.len() > 1 {
            s.ys.retain(|&y| y != i);
        }
    } else if s.ys.len() < chart::MAX_SERIES {
        s.ys.push(i);
    }
    if s.x == i {
        // The X column became a series: move X to the first free column.
        s.x = (0..).find(|c| !s.ys.contains(c)).unwrap_or(0);
    }
}

