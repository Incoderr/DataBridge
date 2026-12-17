//! DataBridge theme. Light is ported 1:1 from the web version's
//! `style.css` (OKLCH tokens converted to sRGB); dark is "Graphite", the
//! neutral palette of the v2 design concept (soft graphite islands, one
//! blue accent, colour only where it means something).

use gpui::{px, rems, rgb, App, Hsla, Rems, Window};
use gpui_component::{ActiveTheme, Theme, ThemeColor, ThemeMode};

/// Sizes (spacing, radii, type scale, heights): `theme::TEXT_MD`, …
pub use crate::ui::tokens::*;

/// The UI typeface for app chrome (buttons, menus, tabs, inputs).
pub const SANS_FONT: &str = "Public Sans";
/// The monospace typeface for data: grid cells, numbers, SQL-ish strings.
pub const MONO_FONT: &str = "JetBrains Mono";

/// App-specific palette beyond what gpui-component's `ThemeColor` covers.
/// Mirrors the CSS variables of the original web app.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    // base
    pub background: Hsla,
    pub foreground: Hsla,
    pub card: Hsla,
    pub primary: Hsla,
    pub primary_fg: Hsla,
    pub primary_hover: Hsla,
    pub secondary: Hsla,
    pub muted_fg: Hsla,
    pub accent: Hsla,
    pub accent_fg: Hsla,
    pub destructive: Hsla,
    pub destructive_hover: Hsla,
    pub border: Hsla,
    pub input: Hsla,
    // charts
    pub chart_1: Hsla,
    pub chart_2: Hsla,
    pub chart_3: Hsla,
    pub chart_4: Hsla,
    pub chart_5: Hsla,
    // app chrome surfaces
    pub toolbar: Hsla,
    pub toolbar_border: Hsla,
    pub active_tab: Hsla,
    pub inactive_tab: Hsla,
    pub tree_bg: Hsla,
    pub tree_hover: Hsla,
    pub tree_fg: Hsla,
    /// The current object's row: a solid accent dark enough for white text
    /// (≥ 4.5:1, unlike `primary`).
    pub selection: Hsla,
    pub selection_fg: Hsla,
    /// Tinted fill of a switched-on toggle (rail, filters) and its glyph.
    pub selection_soft: Hsla,
    pub selection_soft_fg: Hsla,
    /// Indent guides of trees.
    pub guide: Hsla,
    pub table_header: Hsla,
    pub table_border: Hsla,
    pub table_row_alt: Hsla,
    pub table_selected: Hsla,
    pub statusbar: Hsla,
    pub statusbar_fg: Hsla,
    pub conn_ok: Hsla,
    pub conn_err: Hsla,
    /// Caution: warnings, pending states (the kit's `warning` too).
    pub warning: Hsla,
    /// Status badges (`ui::badge`): work in flight (blue), waiting for
    /// the user (orange) and handed off (violet). Success / error / caution
    /// are `conn_ok` / `conn_err` / `warning`.
    pub info: Hsla,
    pub pending: Hsla,
    pub sent: Hsla,
    /// Backdrop behind modal dialogs (translucent).
    pub overlay: Hsla,
    /// Loading placeholders (`Skeleton`); translucent so it reads on any
    /// surface it sits on.
    pub skeleton: Hsla,
    pub keyword: Hsla,
    pub string: Hsla,
    pub number: Hsla,
    pub comment: Hsla,
    // Type tokens for the data grid (DrawSQL-style colored kinds).
    pub date: Hsla,
    pub json: Hsla,
    pub uuid: Hsla,
    pub sidebar: Hsla,
    /// Multiplier for hand-tuned `px()` sizes (interface scale setting).
    /// Rem-based utilities scale via `theme.font_size` on their own.
    pub scale: f32,
}

/// Every color token by name (`settings.json`, Settings → Colors) and its
/// slot in a [`Palette`].
macro_rules! palette_tokens {
    ($($f:ident),* $(,)?) => {
        pub const TOKENS: &[&str] = &[$(stringify!($f)),*];

        impl Palette {
            pub fn token_mut(&mut self, name: &str) -> Option<&mut Hsla> {
                match name {
                    $(stringify!($f) => Some(&mut self.$f),)*
                    _ => None,
                }
            }
        }
    };
}

palette_tokens!(
    background,
    foreground,
    card,
    primary,
    primary_fg,
    primary_hover,
    secondary,
    muted_fg,
    accent,
    accent_fg,
    destructive,
    destructive_hover,
    border,
    input,
    chart_1,
    chart_2,
    chart_3,
    chart_4,
    chart_5,
    toolbar,
    toolbar_border,
    active_tab,
    inactive_tab,
    tree_bg,
    tree_hover,
    tree_fg,
    selection,
    selection_fg,
    selection_soft,
    selection_soft_fg,
    guide,
    table_header,
    table_border,
    table_row_alt,
    table_selected,
    statusbar,
    statusbar_fg,
    conn_ok,
    conn_err,
    warning,
    info,
    pending,
    sent,
    overlay,
    skeleton,
    keyword,
    string,
    number,
    comment,
    date,
    json,
    uuid,
    sidebar,
);

fn p(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// A design-px size that follows the interface scale. Rems are relative to
/// `theme.font_size` (= `BASE_FONT_SIZE * factor`), so `scaled(n)` renders
/// as `n` px at Normal and grows / shrinks with Compact / Large.
pub fn scaled(design_px: f32) -> Rems {
    rems(design_px / crate::ui::settings::BASE_FONT_SIZE)
}

/// The dark palette: the v2 concept's (`DataBridge-UI/generator/build2.py`): window
/// `#0D0D0E` → islands `#151516` → controls `#1C1C1E` → active `#242427`,
/// few hairlines, a soft selection instead of a solid blue bar, no zebra.
pub fn dark_palette() -> Palette {
    let background = p(0x0D0D0E);
    let foreground = p(0xEDEDEF);
    let surface = p(0x151516);
    let raised = p(0x1C1C1E);
    let control = p(0x242427);
    let line = p(0x222224);
    let primary = p(0x4C8DFF);
    let muted_fg = p(0x8E8E93);
    Palette {
        background,
        foreground,
        card: surface,
        primary,
        primary_fg: p(0xFFFFFF),
        primary_hover: p(0x6AA0FF),
        secondary: raised,
        muted_fg,
        accent: control,
        accent_fg: foreground,
        destructive: p(0xFF5C5C),
        destructive_hover: p(0xFF7373),
        border: line,
        input: raised,
        chart_1: primary,
        chart_2: p(0x3DD68C),
        chart_3: p(0xFF9F43),
        chart_4: p(0xB98CFF),
        chart_5: p(0xFF5C5C),
        toolbar: surface,
        toolbar_border: line,
        active_tab: control,
        inactive_tab: surface,
        tree_bg: surface,
        tree_hover: raised,
        tree_fg: foreground,
        selection: p(0x1B2638),
        selection_fg: p(0xCFE0FF),
        selection_soft: p(0x1B2638),
        selection_soft_fg: p(0x7FAEFF),
        guide: line,
        table_header: raised,
        table_border: p(0x1F1F22),
        table_row_alt: background,
        table_selected: primary,
        statusbar: surface,
        statusbar_fg: muted_fg,
        conn_ok: p(0x3DD68C),
        conn_err: p(0xFF5C5C),
        warning: p(0xF5B84A),
        info: p(0x7FAEFF),
        pending: p(0xFF9F43),
        sent: p(0xB98CFF),
        overlay: p(0x000000).opacity(0.65),
        skeleton: muted_fg.opacity(0.18),
        keyword: p(0x3DD68C),
        string: p(0xE6A86A),
        number: p(0xF5B84A),
        comment: p(0x6B6B70),
        date: p(0xA0A0A6),
        json: p(0xB98CFF),
        uuid: p(0x3FC7E0),
        sidebar: background,
        scale: 1.0,
    }
}

pub fn light_palette() -> Palette {
    let background = p(0xF7F8FA);
    let foreground = p(0x1A2129);
    let toolbar = p(0xFFFFFF);
    let toolbar_border = p(0xE4E7EB);
    let primary = p(0x2E7CF6);
    Palette {
        background,
        foreground,
        card: p(0xFFFFFF),
        primary,
        primary_fg: p(0xFFFFFF),
        primary_hover: p(0x4A8EF8),
        secondary: p(0xF0F2F5),
        muted_fg: p(0x5C636E),
        accent: p(0xE9EEF5),
        accent_fg: p(0x1A2129),
        destructive: p(0xD93A49),
        destructive_hover: p(0xE5484D),
        border: p(0xE4E7EB),
        input: p(0xFFFFFF),
        chart_1: p(0x2E7CF6),
        chart_2: p(0x1A7F37),
        chart_3: p(0xC76A1F),
        chart_4: p(0x8250DF),
        chart_5: p(0xCF222E),
        toolbar,
        toolbar_border,
        active_tab: p(0xF0F2F5),
        inactive_tab: p(0xFFFFFF),
        tree_bg: p(0xFFFFFF),
        tree_hover: p(0xEEF2F6),
        tree_fg: foreground,
        selection: p(0x2563EB),
        selection_fg: p(0xFFFFFF),
        selection_soft: p(0xE3EDFE),
        selection_soft_fg: p(0x1D4FD0),
        guide: p(0xE4E7EB),
        table_header: p(0xF6F8FA),
        table_border: p(0xEAECEF),
        table_row_alt: p(0xFBFCFD),
        table_selected: primary,
        statusbar: p(0xF0F2F5),
        statusbar_fg: p(0x5C636E),
        conn_ok: p(0x1A7F37),
        conn_err: p(0xD1242F),
        warning: p(0x9A6700),
        info: p(0x0A62D0),
        pending: p(0xBC4C00),
        sent: p(0x8250DF),
        overlay: p(0x000000).opacity(0.3),
        skeleton: p(0x5C636E).opacity(0.16),
        keyword: p(0x1A7F37),
        string: p(0xBF4A0A),
        number: p(0x9A6700),
        comment: p(0x5C636E),
        date: p(0x0A62D0),
        json: p(0x8250DF),
        uuid: p(0x0E7C8C),
        sidebar: p(0xFCFCFD),
        scale: 1.0,
    }
}

/// The palette for the currently active theme mode.
pub fn palette(cx: &App) -> Palette {
    let dark = cx.theme().is_dark();
    let mut pal = if dark { dark_palette() } else { light_palette() };
    // The user's colors (Settings → Colors) over the built-in ones.
    crate::ui::colors::apply(&mut pal, dark, cx);
    pal.scale = crate::ui::settings::current(cx).factor();
    pal
}

/// Token color for a column kind — shared by the grid header, grid cells
/// and the schema-diagram cards.
pub fn kind_color(kind: &crate::core::model::ColumnKind, p: &Palette) -> Hsla {
    use crate::core::model::ColumnKind as K;
    match kind {
        K::Int | K::Float => p.number,
        K::Text => p.string,
        K::Date => p.date,
        K::Json => p.json,
        K::Uuid => p.uuid,
        K::Binary => p.comment,
        K::Bool => p.keyword,
    }
}

/// Re-apply the current theme mode with the active interface scale.
pub fn reapply(window: Option<&mut Window>, cx: &mut App) {
    let mode = if cx.theme().is_dark() {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    apply(mode, window, cx);
}

/// Overlay the DataBridge palette onto gpui-component's ThemeColor.
fn theme_colors(base: ThemeColor, pal: &Palette) -> ThemeColor {
    let mut c = base;
    c.background = pal.background;
    c.foreground = pal.foreground;
    c.popover = pal.card;
    c.popover_foreground = pal.foreground;
    c.list = pal.card;
    c.list_hover = pal.tree_hover;
    c.list_active = pal.selection;
    c.list_active_border = pal.selection;
    c.list_head = pal.table_header;
    c.list_even = pal.table_row_alt;
    c.primary = pal.primary;
    c.primary_foreground = pal.primary_fg;
    c.primary_hover = pal.primary_hover;
    c.primary_active = pal.primary_hover;
    // GPUI Kit 0.9 paints buttons from their own fields (no longer derived
    // from `primary` / `danger` / `secondary`).
    c.button_primary = pal.primary;
    c.button_primary_foreground = pal.primary_fg;
    c.button_primary_hover = pal.primary_hover;
    c.button_primary_active = pal.primary_hover;
    c.button_danger = pal.destructive;
    c.button_danger_foreground = p(0xFFFFFF);
    c.button_danger_hover = pal.destructive_hover;
    c.button_danger_active = pal.destructive_hover;
    c.button_secondary = pal.secondary;
    c.button_secondary_foreground = pal.foreground;
    c.button_secondary_hover = pal.tree_hover;
    c.button_secondary_active = pal.tree_hover;
    c.progress_bar = pal.primary;
    c.slider_bar = pal.primary;
    c.sidebar_primary = pal.primary;
    c.sidebar_primary_foreground = pal.primary_fg;
    c.status_bar = pal.toolbar;
    c.status_bar_border = pal.toolbar_border;
    c.secondary = pal.secondary;
    c.secondary_foreground = pal.foreground;
    c.secondary_hover = pal.tree_hover;
    c.secondary_active = pal.tree_hover;
    c.muted = pal.secondary;
    c.muted_foreground = pal.muted_fg;
    c.accent = pal.accent;
    c.accent_foreground = pal.foreground;
    c.danger = pal.destructive;
    c.danger_foreground = p(0xFFFFFF);
    c.danger_hover = pal.destructive_hover;
    c.danger_active = pal.destructive_hover;
    c.border = pal.border;
    c.input = pal.input;
    c.ring = pal.primary;
    c.caret = pal.primary;
    c.selection = pal.primary.opacity(0.35);
    c.scrollbar = pal.background;
    c.scrollbar_thumb = pal.toolbar_border;
    c.scrollbar_thumb_hover = pal.muted_fg;
    c.sidebar = pal.sidebar;
    c.sidebar_foreground = pal.foreground;
    c.sidebar_border = pal.border;
    c.sidebar_accent = pal.accent;
    c.sidebar_accent_foreground = pal.foreground;
    c.tab = pal.inactive_tab;
    c.tab_active = pal.active_tab;
    c.tab_bar = pal.inactive_tab;
    c.tab_foreground = pal.muted_fg;
    c.tab_active_foreground = pal.foreground;
    c.table = pal.background;
    c.table_head = pal.table_header;
    c.table_head_foreground = pal.muted_fg;
    c.table_even = pal.table_row_alt;
    // The crate paints the selected row as an overlay ON TOP of the cells, so
    // its bg must be invisible — the solid row background is drawn by our
    // `render_tr` instead. Only the outline stays.
    c.table_active = p(0x000000).opacity(0.0);
    c.table_active_border = pal.primary.opacity(0.55);
    c.table_hover = pal.tree_hover;
    c.table_row_border = pal.table_border;
    c.title_bar = pal.toolbar;
    c.title_bar_border = pal.toolbar_border;
    c.chart_1 = pal.chart_1;
    c.chart_2 = pal.chart_2;
    c.chart_3 = pal.chart_3;
    c.chart_4 = pal.chart_4;
    c.chart_5 = pal.chart_5;
    c.success = pal.conn_ok;
    c.success_foreground = p(0xFFFFFF);
    c.warning = pal.warning;
    c.warning_foreground = p(0xFFFFFF);
    c.link = pal.primary;
    c.link_hover = pal.primary_hover;
    c.link_active = pal.primary_hover;
    c.overlay = pal.overlay;
    c.skeleton = pal.skeleton;
    c.window_border = pal.border;
    c
}

/// Switch theme mode and re-apply the DataBridge palette.
pub fn apply(mode: ThemeMode, window: Option<&mut Window>, cx: &mut App) {
    Theme::change(mode, None, cx);
    let mut pal = if mode.is_dark() {
        dark_palette()
    } else {
        light_palette()
    };
    crate::ui::colors::apply(&mut pal, mode.is_dark(), cx);
    let base = if mode.is_dark() {
        *ThemeColor::dark()
    } else {
        *ThemeColor::light()
    };
    let font_size = crate::ui::settings::font_size(cx);
    let factor = crate::ui::settings::current(cx).factor();
    // `Theme::update`, not `global_mut`: since GPUI Kit 0.9 components read
    // `theme.tokens` (e.g. `tokens.primary`), which `update` reconciles with
    // the edited `colors`; a raw write leaves them on the stock palette.
    Theme::update(cx, |theme| {
        theme.colors = theme_colors(base, &pal);
        theme.font_family = SANS_FONT.into();
        theme.font_size = font_size;
        theme.mono_font_family = MONO_FONT.into();
        // Data (grid cells, inline code) stays at body size, not the 16 px
        // rem the kit's widgets are drawn in.
        theme.mono_font_size = px(TEXT_MD * factor);
        // The dark (Graphite) look rounds the kit's controls a step more.
        let g = mode.is_dark();
        theme.radius = px(if g { RADIUS_MD } else { RADIUS_SM });
        theme.radius_lg = px(if g { 14. } else { RADIUS_LG });
        theme.shadow = true;
    });
    if let Some(window) = window {
        window.refresh();
    }
}

/// Switch to `mode` (Settings dialog) and remember it.
pub fn set(mode: ThemeMode, window: &mut Window, cx: &mut App) {
    if cx.theme().is_dark() == mode.is_dark() {
        return;
    }
    apply(mode, Some(window), cx);
    crate::ui::settings::persist(cx);
}
