//! Narrow vertical toolbar on the far left. Port of the web app's `sidebar.tsx`.

use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Context, Div, IntoElement, ParentElement, SharedString, Stateful,
    Styled, Window, div, px, rgb, svg,
};
use gpui_component::tooltip::Tooltip;
use gpui_component::{v_flex, Icon, IconName};

use crate::ui::app::DataBridge;
use crate::ui::theme;

/// A rail button: a quiet glyph, tinted while its panel is shown.
/// `danger` hovers in the destructive color.
fn tool_btn(
    id: &'static str,
    label: SharedString,
    icon: Icon,
    active: bool,
    danger: bool,
    p: &theme::Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (hover_bg, hover_fg) = if danger {
        (p.destructive.opacity(0.14), p.destructive)
    } else if active {
        (p.selection_soft, p.selection_soft_fg)
    } else {
        (p.tree_hover, p.foreground)
    };
    div()
        .id(id)
        .size(theme::scaled(theme::RAIL_BTN))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_MD))
        .cursor_pointer()
        .text_color(if active { p.selection_soft_fg } else { p.muted_fg })
        .when(active, |this| this.bg(p.selection_soft))
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .tooltip(move |_, cx| cx.new(|_| Tooltip::new(label.clone())).into())
        .on_click(on_click)
        .child(icon.size(theme::scaled(theme::ICON_XL)))
}

fn divider(p: &theme::Palette) -> Div {
    div()
        .my(theme::scaled(theme::SPACE_XS))
        .h(px(1.))
        .w(theme::scaled(20.))
        .flex_none()
        .bg(p.toolbar_border)
}

impl DataBridge {
    /// The rail sits on the frame itself (no panel of its own): what is
    /// connected, the panels it can show, refresh, settings, disconnect
    /// (back to the wizard — the only way to another connection).
    pub fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let conn = self
            .active_conn
            .clone()
            .expect("render_sidebar requires an active connection");

        v_flex()
            .id("sidebar")
            .w(theme::scaled(theme::RAIL_W))
            .flex_none()
            .h_full()
            .items_center()
            .gap(theme::scaled(theme::SPACE_XS))
            // The active connection's brand glyph (name in the tooltip).
            .child(
                div()
                    .id("active-conn-brand")
                    .size(theme::scaled(theme::RAIL_BTN))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(theme::RADIUS_MD))
                    .bg(p.secondary)
                    .tooltip({
                        let name = conn.name.clone();
                        move |_, cx| cx.new(|_| Tooltip::new(tr!("sidebar.active", name = name))).into()
                    })
                    .child(
                        svg()
                            .path(conn.db_type.brand_icon())
                            .size(theme::scaled(theme::ICON_XL))
                            .flex_none()
                            .text_color(rgb(conn.db_type.brand_color())),
                    ),
            )
            .child(divider(&p))
            .child(tool_btn(
                "nav-toggle",
                tr!("sidebar.explorer"),
                Icon::empty().path("icons/database.svg"),
                self.show_nav,
                false,
                &p,
                cx.listener(|this, _, _, cx| {
                    this.show_nav = !this.show_nav;
                    cx.notify();
                }),
            ))
            .child(tool_btn(
                "ai-toggle",
                crate::ui::keymap::with_shortcut(tr!("ai.title"), "app.toggle_ai", cx).into(),
                Icon::new(IconName::Bot),
                self.show_ai,
                false,
                &p,
                cx.listener(|this, _, window, cx| this.toggle_ai(window, cx)),
            ))
            .child(divider(&p))
            .child(tool_btn(
                "refresh",
                crate::ui::keymap::with_shortcut(tr!("sidebar.refresh"), "app.refresh", cx).into(),
                Icon::empty().path("icons/refresh-cw.svg"),
                false,
                false,
                &p,
                cx.listener(|this, _, _, cx| this.refresh(cx)),
            ))
            .child(div().flex_1())
            .child(tool_btn(
                "settings",
                crate::ui::keymap::with_shortcut(tr!("settings.title"), "app.settings", cx).into(),
                Icon::new(IconName::Settings),
                false,
                false,
                &p,
                cx.listener(|this, _, _, cx| {
                    this.show_settings = true;
                    cx.notify();
                }),
            ))
            .child(tool_btn(
                "disconnect",
                tr!("sidebar.disconnect"),
                Icon::empty().path("icons/unplug.svg"),
                false,
                true,
                &p,
                cx.listener(|this, _, _, cx| this.terminate(cx)),
            ))
    }
}
