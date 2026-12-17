//! Status badges: a tinted pill with a colored glyph and label
//! ("✓ Success", "◌ Running", "✕ Failed"), and the same tint for notice
//! banners, so every state in the app reads the same way.
//!
//! The fill and outline are the status color at low opacity, the glyph and
//! text the color itself — readable on any island in both themes. Colors
//! come from the palette's status tokens (`conn_ok`, `conn_err`, `warning`,
//! `info`, `pending`, `sent`; muted for idle).

use gpui::{div, prelude::*, px, App, Div, FontWeight, Hsla, SharedString};
use gpui_component::{h_flex, Icon, IconName, Sizable as _};

use crate::ui::theme::{self, Palette};

/// What a badge says about its subject.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Work in flight: a query, a connection test, an AI round.
    Running,
    /// Waiting for the user: a step to confirm, unsaved edits.
    Pending,
    /// Handed off: a published message, a request on its way.
    Sent,
    /// Caution that is not a failure.
    Warning,
    Success,
    Failed,
    /// Nothing happening: not run yet, cancelled, not subscribed.
    Idle,
}

impl Status {
    pub fn color(self, p: &Palette) -> Hsla {
        match self {
            Status::Running => p.info,
            Status::Pending => p.pending,
            Status::Sent => p.sent,
            Status::Warning => p.warning,
            Status::Success => p.conn_ok,
            Status::Failed => p.conn_err,
            Status::Idle => p.muted_fg,
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Status::Running => Icon::empty().path("icons/circle-dashed.svg"),
            Status::Pending | Status::Warning => Icon::new(IconName::TriangleAlert),
            Status::Sent => Icon::empty().path("icons/send.svg"),
            Status::Success => Icon::new(IconName::CircleCheck),
            Status::Failed => Icon::new(IconName::CircleX),
            Status::Idle => Icon::empty().path("icons/clock.svg"),
        }
    }
}

/// Tint `el` as a surface of `color`: soft fill, faint outline, colored
/// text. Badges and notice banners share it.
pub fn tinted(el: Div, color: Hsla) -> Div {
    el.border_1()
        .border_color(color.opacity(0.22))
        .bg(color.opacity(0.12))
        .text_color(color)
}

/// A compact status pill: glyph + label in the status color. The label
/// starts with a capital (status strings are often mid-sentence lowercase).
pub fn badge(status: Status, label: impl Into<SharedString>, cx: &App) -> Div {
    let p = theme::palette(cx);
    let label = capitalize(&label.into());
    let color = status.color(&p);
    tinted(
        h_flex()
            .flex_none()
            .items_center()
            .gap(theme::scaled(theme::SPACE_XS))
            .h(theme::scaled(theme::BADGE_H))
            .px(theme::scaled(theme::SPACE_MD))
            .rounded(px(theme::RADIUS_MD))
            .text_size(theme::scaled(theme::TEXT_SM))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap(),
        color,
    )
    .child(status.icon().small().text_color(color))
    .child(div().child(label))
}

fn capitalize(s: &str) -> SharedString {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => (first.to_uppercase().collect::<String>() + chars.as_str()).into(),
        None => SharedString::default(),
    }
}

/// A full-width notice (error under a form, a failed query): the badge's
/// tint with room for a long, wrapping message.
pub fn notice(status: Status, message: impl Into<SharedString>, cx: &App) -> Div {
    let p = theme::palette(cx);
    let color = status.color(&p);
    tinted(
        h_flex()
            .items_start()
            .gap(theme::scaled(theme::SPACE_MD))
            .px(theme::scaled(theme::SPACE_LG))
            .py(theme::scaled(theme::SPACE_MD))
            .rounded(px(theme::RADIUS_MD))
            .text_size(theme::scaled(theme::TEXT_MD)),
        color,
    )
    .child(div().flex_none().pt(px(1.)).child(status.icon().size_4().text_color(color)))
    .child(div().flex_1().min_w_0().child(message.into()))
}
