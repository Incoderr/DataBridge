//! Settings → Colors: the user's own value for any `theme::Palette` token,
//! separately for the dark and the light theme.
//!
//! Overrides live in the [`ColorOverrides`] global (restored from and
//! persisted to `settings.json` as `#rrggbb[aa]` strings) and are laid over
//! the built-in palette by `theme::palette` and `theme::apply` — so every
//! view, and gpui-component's own `ThemeColor`, picks a change up on the
//! next frame. Only tokens that differ from the built-in value are stored.

use std::collections::BTreeMap;

use gpui::{App, Global, Hsla, Rgba};

use crate::ui::theme::{self, Palette};

/// The Settings tab's sections: a label key and its tokens, in order.
/// Together they list every token exactly once (`groups_cover_every_token`).
pub const GROUPS: &[(&str, &[&str])] = &[
    (
        "colors.group_base",
        &["background", "foreground", "muted_fg", "card", "border", "input", "secondary", "accent", "accent_fg", "overlay", "skeleton"],
    ),
    (
        "colors.group_accent",
        &[
            "primary", "primary_fg", "primary_hover", "selection", "selection_fg", "selection_soft",
            "selection_soft_fg", "destructive", "destructive_hover",
        ],
    ),
    (
        "colors.group_chrome",
        &[
            "toolbar", "toolbar_border", "sidebar", "tree_bg", "tree_fg", "tree_hover", "guide",
            "active_tab", "inactive_tab", "statusbar", "statusbar_fg",
        ],
    ),
    ("colors.group_grid", &["table_header", "table_border", "table_row_alt", "table_selected"]),
    ("colors.group_types", &["number", "string", "date", "keyword", "json", "uuid", "comment"]),
    ("colors.group_status", &["conn_ok", "conn_err", "warning", "info", "pending", "sent"]),
    ("colors.group_charts", &["chart_1", "chart_2", "chart_3", "chart_4", "chart_5"]),
];

/// The user's colors per theme mode, by token name.
#[derive(Default)]
pub struct ColorOverrides {
    pub dark: BTreeMap<String, Hsla>,
    pub light: BTreeMap<String, Hsla>,
}

impl Global for ColorOverrides {}

impl ColorOverrides {
    fn mode(&self, dark: bool) -> &BTreeMap<String, Hsla> {
        if dark { &self.dark } else { &self.light }
    }

    fn mode_mut(&mut self, dark: bool) -> &mut BTreeMap<String, Hsla> {
        if dark { &mut self.dark } else { &mut self.light }
    }
}

/// Lay the user's colors for `dark` over `pal`.
pub fn apply(pal: &mut Palette, dark: bool, cx: &App) {
    let Some(o) = cx.try_global::<ColorOverrides>() else {
        return;
    };
    for (token, color) in o.mode(dark) {
        if let Some(slot) = pal.token_mut(token) {
            *slot = *color;
        }
    }
}

/// The user's color for `token`, if any.
pub fn get(token: &str, dark: bool, cx: &App) -> Option<Hsla> {
    cx.try_global::<ColorOverrides>()?.mode(dark).get(token).copied()
}

/// Set (`Some`) or reset (`None`) `token`. A color equal to the built-in
/// one is a reset, so the file keeps only real changes. The caller
/// re-applies the theme and persists.
pub fn set(token: &str, color: Option<Hsla>, dark: bool, cx: &mut App) {
    let builtin = builtin(token, dark);
    let color = color.filter(|c| Some(to_hex(*c)) != builtin.map(to_hex));
    let o = cx.default_global::<ColorOverrides>().mode_mut(dark);
    match color {
        Some(c) => {
            o.insert(token.to_string(), c);
        }
        None => {
            o.remove(token);
        }
    }
}

/// Forget every color of one theme mode.
pub fn reset_all(dark: bool, cx: &mut App) {
    cx.default_global::<ColorOverrides>().mode_mut(dark).clear();
}

/// The built-in value of `token`.
pub fn builtin(token: &str, dark: bool) -> Option<Hsla> {
    let mut pal = if dark { theme::dark_palette() } else { theme::light_palette() };
    pal.token_mut(token).map(|c| *c)
}

/// Load the stored maps (unknown tokens and bad values are skipped).
pub fn restore(dark: &BTreeMap<String, String>, light: &BTreeMap<String, String>, cx: &mut App) {
    let parse = |m: &BTreeMap<String, String>| {
        m.iter()
            .filter(|(k, _)| theme::TOKENS.contains(&k.as_str()))
            .filter_map(|(k, v)| from_hex(v).map(|c| (k.clone(), c)))
            .collect()
    };
    cx.set_global(ColorOverrides { dark: parse(dark), light: parse(light) });
}

/// The maps `settings.json` stores: `(dark, light)`.
pub fn stored(cx: &App) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let hex = |m: &BTreeMap<String, Hsla>| m.iter().map(|(k, v)| (k.clone(), to_hex(*v))).collect();
    match cx.try_global::<ColorOverrides>() {
        Some(o) => (hex(&o.dark), hex(&o.light)),
        None => Default::default(),
    }
}

/// `#rrggbb`, or `#rrggbbaa` when not opaque.
pub fn to_hex(c: Hsla) -> String {
    let Rgba { r, g, b, a } = c.to_rgb();
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    if byte(a) == 255 {
        format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b), byte(a))
    }
}

/// `#rgb`, `#rrggbb` or `#rrggbbaa` (the `#` is optional).
pub fn from_hex(s: &str) -> Option<Hsla> {
    let h = s.trim().trim_start_matches('#');
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let h = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 | 8 => h.to_string(),
        _ => return None,
    };
    let v = u32::from_str_radix(&h, 16).ok()?;
    let (rgb, a) = if h.len() == 8 { (v >> 8, (v & 0xff) as f32 / 255.) } else { (v, 1.) };
    let mut c: Hsla = gpui::rgb(rgb).into();
    c.a = a;
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_cover_every_token() {
        let listed: Vec<&str> = GROUPS.iter().flat_map(|(_, t)| t.iter().copied()).collect();
        for t in theme::TOKENS {
            assert_eq!(listed.iter().filter(|l| *l == t).count(), 1, "token {t} must be listed once");
        }
        assert_eq!(listed.len(), theme::TOKENS.len(), "a group lists an unknown token");
    }

    #[test]
    fn every_token_and_group_is_translated() {
        let keys = GROUPS
            .iter()
            .map(|(g, _)| g.to_string())
            .chain(theme::TOKENS.iter().map(|t| format!("color.{t}")));
        for key in keys {
            for locale in crate::ui::settings::Language::ALL.map(crate::ui::settings::Language::key) {
                let text = rust_i18n::t!(&key, locale = locale);
                assert_ne!(text, key, "missing {locale} text for {key}");
            }
        }
    }

    #[test]
    fn hex_round_trips() {
        for s in ["#3e8bff", "#0e0f12", "#ffffff", "#00000080"] {
            assert_eq!(to_hex(from_hex(s).unwrap()), s);
        }
        assert_eq!(to_hex(from_hex("abc").unwrap()), "#aabbcc");
        assert_eq!(from_hex("#12345"), None);
        assert_eq!(from_hex("zzzzzz"), None);
        // Every built-in color survives the trip (what `set` compares).
        for dark in [true, false] {
            for t in theme::TOKENS {
                let c = builtin(t, dark).unwrap();
                assert_eq!(to_hex(from_hex(&to_hex(c)).unwrap()), to_hex(c));
            }
        }
    }
}
