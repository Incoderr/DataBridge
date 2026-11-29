//! Design tokens: the sizes every screen is built from. Colors are the
//! other half and live in `theme::Palette`.
//!
//! The look is soft and dense — rounded "island" panels on a darker frame,
//! quiet rows, one solid accent for the current object. All sizes are in
//! design px at the Normal interface scale: pass them through
//! `theme::scaled` (or multiply by `palette.scale` where pixels are needed,
//! e.g. virtual-list heights). Radii and hairlines stay raw `px`.

/// Spacing, on a 2 / 4 px grid. Gaps inside a row: `XS`–`SM`; padding of
/// strips and panels: `MD`–`LG`; between islands: `SM`.
pub const SPACE_2XS: f32 = 2.;
pub const SPACE_XS: f32 = 4.;
pub const SPACE_SM: f32 = 6.;
pub const SPACE_MD: f32 = 8.;
pub const SPACE_LG: f32 = 12.;

/// Corner radii. Nested corners stay concentric: inner = outer − padding,
/// so rows (`SM`) sit `SPACE_XS` inside an island (`LG`).
pub const RADIUS_XS: f32 = 4.; // row actions, badges
pub const RADIUS_SM: f32 = 6.; // rows, buttons, inputs, menus
pub const RADIUS_MD: f32 = 8.; // rail buttons, tiles
pub const RADIUS_LG: f32 = 10.; // islands (panels), dialogs

/// Type scale for chrome text.
pub const TEXT_XS: f32 = 11.; // badges, hints, captions
pub const TEXT_SM: f32 = 12.; // secondary text, toolbars, metadata
pub const TEXT_MD: f32 = 13.; // body: tree rows, tabs, cells, menus
pub const TEXT_LG: f32 = 14.; // emphasis, card titles
pub const TEXT_XL: f32 = 16.; // dialog and screen titles

/// Icon sizes by role. Controls and strips use `size_4()` (1 rem = `MD`).
pub const ICON_SM: f32 = 12.; // chevrons
pub const ICON_MD: f32 = 14.; // rows, search, inline glyphs
pub const ICON_LG: f32 = 16.; // large hit targets
pub const ICON_XL: f32 = 18.; // the left rail

/// Control sizing — one look for every toolbar (records, SQL, results,
/// AI chat).
///
/// - Strips (toolbars, pane headers, the AI composer bar): `TOOLBAR_H`.
/// - Every control on them — buttons with or without a label, icon
///   buttons, dropdown triggers, toggles, inputs: `CONTROL_H`, which is
///   gpui-component's `Size::Medium` (h_8 = 2 rem at the 14 px base), i.e.
///   the kit's default size. Never `.xsmall()` / `.small()` on a control.
/// - Chips (tag-like pick lists: providers, models, presets): `Size::Small`.
/// - Icons on controls and strips: `size_4()` (1 rem = 14 px, the kit's
///   Medium icon), never a fixed `px(..)` — those ignore the interface scale.
/// - Actions inside a list row (a row's "⋮", a schema's "+"): `ROW_ACTION`.
pub const TOOLBAR_H: f32 = 40.;
pub const CONTROL_H: f32 = 28.;
pub const ROW_ACTION: f32 = 20.;

/// Lists and trees: one row, a dense row (a table's columns), and one
/// level of indentation.
pub const ROW_H: f32 = 28.;
pub const ROW_DENSE_H: f32 = 24.;
pub const INDENT: f32 = 14.;

/// The left rail and its buttons; panel headers with two lines of text.
pub const RAIL_W: f32 = 40.;
pub const RAIL_BTN: f32 = 34.;
pub const HEADER_H: f32 = 48.;

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows sit `SPACE_XS` inside an island; the corners stay concentric.
    #[test]
    fn nested_corners_are_concentric() {
        assert_eq!(RADIUS_LG - SPACE_XS, RADIUS_SM);
    }
}
