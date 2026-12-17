//! Design tokens: the sizes every screen is built from. Colors are the
//! other half and live in `theme::Palette`.
//!
//! The look is soft and dense — rounded "island" panels on a darker frame,
//! quiet rows, one solid accent for the current object. All sizes are in
//! design px at the Normal interface scale: pass them through
//! `theme::scaled` (or multiply by `palette.scale` where pixels are needed,
//! e.g. virtual-list heights). Radii and hairlines stay raw `px`.

/// Spacing, on a 2 / 4 px grid. Gaps inside a row: `XS`–`SM`; padding of
/// strips and panels: `MD`–`LG`; between islands: `SM`; roomy cards and
/// empty states: `2XL`–`3XL`.
pub const SPACE_2XS: f32 = 2.;
pub const SPACE_XS: f32 = 4.;
pub const SPACE_SM: f32 = 6.;
pub const SPACE_MD: f32 = 8.;
pub const SPACE_LG: f32 = 12.;
pub const SPACE_2XL: f32 = 24.;
pub const SPACE_3XL: f32 = 32.;

/// Corner radii. Nested corners stay concentric: inner = outer − padding,
/// so rows (`SM`) sit `SPACE_XS` inside an island (`LG`).
pub const RADIUS_2XS: f32 = 2.; // inline type badges
pub const RADIUS_XS: f32 = 4.; // row actions, badges, notices
pub const RADIUS_SM: f32 = 6.; // rows, buttons, inputs, menus
pub const RADIUS_MD: f32 = 8.; // rail buttons, tiles
pub const RADIUS_LG: f32 = 10.; // islands (panels), dialogs

/// Type scale for chrome text.
pub const TEXT_XS: f32 = 12.; // badges, hints, captions
pub const TEXT_SM: f32 = 13.; // secondary text, toolbars, metadata
pub const TEXT_MD: f32 = 14.; // body: tree rows, tabs, cells, menus
pub const TEXT_LG: f32 = 15.; // emphasis, card titles
pub const TEXT_XL: f32 = 18.; // dialog and screen titles
/// AI chat transcript: read at length, so larger than the chrome.
pub const TEXT_CHAT: f32 = 15.; // messages
pub const TEXT_CHAT_CODE: f32 = 14.; // statements and their outcomes

/// Icon sizes by role. Controls and strips use `size_4()` (1 rem = 16 px).
pub const ICON_SM: f32 = 12.; // chevrons
pub const ICON_MD: f32 = 15.; // rows, search, inline glyphs
pub const ICON_LG: f32 = 18.; // large hit targets
pub const ICON_XL: f32 = 20.; // the left rail

/// Control sizing — one look for every toolbar (records, SQL, results,
/// AI chat).
///
/// - Strips (toolbars, pane headers, the AI composer bar): `TOOLBAR_H`.
/// - Every control on them — buttons with or without a label, icon
///   buttons, dropdown triggers, toggles, inputs: `CONTROL_H`, which is
///   gpui-component's `Size::Medium` (h_8 = 2 rem at the 16 px base), i.e.
///   the kit's default size. Never `.xsmall()` / `.small()` on a control.
/// - Chips (tag-like pick lists: providers, models, presets): `Size::Small`.
/// - Icons on controls and strips: `size_4()` (1 rem = 16 px, the kit's
///   Medium icon), never a fixed `px(..)` — those ignore the interface scale.
/// - Actions inside a list row or a tab (a row's "⋮", a schema's "+", a
///   tab's close): `ROW_ACTION`.
pub const TOOLBAR_H: f32 = 44.;
pub const CONTROL_H: f32 = 32.;
pub const ROW_ACTION: f32 = 22.;
/// Status badges (`ui::badge`).
pub const BADGE_H: f32 = 24.;

/// Lists and trees: one row, a dense row (a table's columns), and one
/// level of indentation.
pub const ROW_H: f32 = 30.;
pub const ROW_DENSE_H: f32 = 26.;
pub const INDENT: f32 = 16.;

/// The left rail and its buttons; panel headers with two lines of text.
pub const RAIL_W: f32 = 44.;
pub const RAIL_BTN: f32 = 36.;
pub const HEADER_H: f32 = 52.;

#[cfg(test)]
mod tests {
    use super::*;

    /// The UI-convention rules of AGENTS.md that a grep can check: no
    /// `.xsmall()`, no raw text sizes (the zoomed diagram canvas excepted),
    /// no fixed-pixel icon sizes, and spacing / radii only from tokens —
    /// a literal `px(n)` there is allowed for hairlines (0, 1) and negative
    /// centering offsets only.
    #[test]
    fn ui_uses_tokens() {
        const SPACING: &[&str] = &[
            "gap", "p", "px", "py", "pl", "pr", "pt", "pb", "m", "mx", "my", "ml", "mr", "mt",
            "mb", "rounded",
        ];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let mut bad = Vec::new();
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            let file = path.file_name().unwrap().to_string_lossy().to_string();
            if !file.ends_with(".rs") || file == "tokens.rs" {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap();
            for (n, line) in src.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                let mut hit = |why: &str| bad.push(format!("{file}:{}: {why}: {}", n + 1, line.trim()));
                if code.contains(".xsmall()") {
                    hit(".xsmall()");
                }
                if code.contains("text_size(px(") && file != "diagram.rs" {
                    hit("raw text size, use theme::scaled(TEXT_*)");
                }
                if code.contains("Size::Size(px(") && literal_after(code, "Size::Size(px(").is_some() {
                    hit("fixed icon size");
                }
                for m in SPACING {
                    for open in [format!(".{m}(px("), format!(".{m}(-px(")] {
                        if let Some(v) = literal_after(code, &open)
                            // Negative offsets center absolute dialogs
                            // (half their size) — geometry, not spacing.
                            && v > 1.
                        {
                            hit("literal spacing / radius, use a token");
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "UI token rules broken:
{}", bad.join("
"));
    }

    /// The number right after `open` when it is a bare literal (`px(6.)`),
    /// not an expression (`px(theme::SPACE_SM)`, `px(4. * z)`).
    fn literal_after(code: &str, open: &str) -> Option<f32> {
        let rest = &code[code.find(open)? + open.len()..];
        let end = rest.find(')')?;
        rest[..end].trim().parse().ok()
    }

    /// Rows sit `SPACE_XS` inside an island; the corners stay concentric.
    #[test]
    fn nested_corners_are_concentric() {
        assert_eq!(RADIUS_LG - SPACE_XS, RADIUS_SM);
    }
}
