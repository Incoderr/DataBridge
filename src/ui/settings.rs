//! Interface settings (scale, theme, language, SQL editor font, update check,
//! keyboard preset — `ui::keymap`), shared app-wide via
//! Globals and persisted in `settings.json` (`core::storage::AppSettings`):
//! loaded once in `main` (`restore`), written on every change (`persist`).

use gpui::{px, App, Global, Pixels, Window};

/// Preset interface scales shown in the Settings dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiScale {
    Compact,
    Normal,
    Large,
}

impl UiScale {
    pub const ALL: [UiScale; 3] = [UiScale::Compact, UiScale::Normal, UiScale::Large];

    pub fn factor(self) -> f32 {
        match self {
            UiScale::Compact => 0.85,
            UiScale::Normal => 1.0,
            UiScale::Large => 1.2,
        }
    }

    /// The `settings.json` spelling.
    pub fn key(self) -> &'static str {
        match self {
            UiScale::Compact => "compact",
            UiScale::Normal => "normal",
            UiScale::Large => "large",
        }
    }

    /// Translated name (Settings dialog).
    pub fn label(self) -> String {
        match self {
            UiScale::Compact => rust_i18n::t!("settings.scale_compact"),
            UiScale::Normal => rust_i18n::t!("settings.scale_normal"),
            UiScale::Large => rust_i18n::t!("settings.scale_large"),
        }
        .into_owned()
    }

    pub fn percent(self) -> u32 {
        (self.factor() * 100.).round() as u32
    }
}

/// UI language. The active one is rust-i18n's process-wide locale (shared
/// with gpui-component's own strings), set from `LanguageChoice`. Each has its own file `locales/<key>.yml`; missing keys fall back to `en`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    En,
    Ru,
    De,
    Es,
    Fr,
    PtBr,
    ZhCn,
    Ja,
}

impl Language {
    pub const ALL: [Language; 8] = [
        Language::En,
        Language::Ru,
        Language::De,
        Language::Es,
        Language::Fr,
        Language::PtBr,
        Language::ZhCn,
        Language::Ja,
    ];

    /// Locale code: the file name in `locales/` and the `settings.json` value.
    pub fn key(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Ru => "ru",
            Language::De => "de",
            Language::Es => "es",
            Language::Fr => "fr",
            Language::PtBr => "pt-BR",
            Language::ZhCn => "zh-CN",
            Language::Ja => "ja",
        }
    }

    /// Native name — shown untranslated so it is findable in any locale.
    pub fn label(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::Ru => "Русский",
            Language::De => "Deutsch",
            Language::Es => "Español",
            Language::Fr => "Français",
            Language::PtBr => "Português (Brasil)",
            Language::ZhCn => "简体中文",
            Language::Ja => "日本語",
        }
    }

    pub fn from_key(key: &str) -> Option<Language> {
        Language::ALL.into_iter().find(|l| l.key() == key)
    }

    /// The closest language to a BCP 47 tag from the OS (`ru-RU`,
    /// `pt_BR.UTF-8`, `zh-Hans-CN`…): matched on the primary subtag.
    /// Traditional Chinese is not matched — it would read as the wrong
    /// script — and falls through to the next OS language.
    pub fn from_os_tag(tag: &str) -> Option<Language> {
        let tag = tag.split('.').next().unwrap_or("").to_ascii_lowercase().replace('_', "-");
        let mut parts = tag.split('-');
        Some(match parts.next()? {
            "en" => Language::En,
            "ru" => Language::Ru,
            "de" => Language::De,
            "es" => Language::Es,
            "fr" => Language::Fr,
            "pt" => Language::PtBr,
            "ja" => Language::Ja,
            "zh" => {
                if parts.any(|p| matches!(p, "hant" | "tw" | "hk" | "mo")) {
                    return None;
                }
                Language::ZhCn
            }
            _ => return None,
        })
    }

    /// The OS's preferred UI language, in its order of preference;
    /// English when none of them is translated.
    pub fn system() -> Language {
        sys_locale::get_locales()
            .find_map(|tag| Language::from_os_tag(&tag))
            .unwrap_or(Language::En)
    }
}

/// The user's language choice: `None` follows the OS (`Language::system`).
pub struct LanguageChoice(pub Option<Language>);
impl Global for LanguageChoice {}

pub fn language_choice(cx: &App) -> Option<Language> {
    cx.try_global::<LanguageChoice>().and_then(|g| g.0)
}

/// Switch the UI language (`None` = the OS language) and repaint every window.
pub fn set_language(choice: Option<Language>, cx: &mut App) {
    if language_choice(cx) == choice {
        return;
    }
    cx.set_global(LanguageChoice(choice));
    rust_i18n::set_locale(choice.unwrap_or_else(Language::system).key());
    cx.refresh_windows();
    persist(cx);
}

/// Process-wide active scale.
pub struct UiScaleGlobal(pub UiScale);
impl Global for UiScaleGlobal {}

pub fn current(cx: &App) -> UiScale {
    cx.try_global::<UiScaleGlobal>()
        .map(|g| g.0)
        .unwrap_or(UiScale::Normal)
}

/// Base design font size before scaling (`theme.font_size = base * factor`).
/// All rem-based utilities (gap_1, size_4, text_sm…) scale with it because
/// `Root` feeds `theme.font_size` into `window.set_rem_size`.
///
/// 16, the web's rem: gpui-component sizes its widgets in rems for that
/// base (menu text `text_sm` = 14 px, items 26 px, Medium buttons 32 px).
/// At 14 they shrank to 12.25 / 22.75 / 28 px and read as cramped. Our own
/// chrome is unaffected — `theme::scaled` converts design px through this
/// constant — and the root view sets body text to `TEXT_MD` itself.
pub const BASE_FONT_SIZE: f32 = 16.0;

pub fn font_size(cx: &App) -> Pixels {
    px(BASE_FONT_SIZE * current(cx).factor())
}

/// Switch the active scale and re-apply the theme so every surface repaints.
pub fn set(scale: UiScale, window: Option<&mut Window>, cx: &mut App) {
    if current(cx) == scale {
        return;
    }
    cx.set_global(UiScaleGlobal(scale));
    crate::ui::theme::reapply(window, cx);
    persist(cx);
}

/// Apply the saved settings (before the first window opens); returns
/// whether the dark theme was chosen.
pub fn restore(cx: &mut App) -> bool {
    let s = crate::core::storage::load_settings();
    let scale = UiScale::ALL
        .into_iter()
        .find(|u| u.key() == s.ui_scale)
        .unwrap_or(UiScale::Normal);
    cx.set_global(UiScaleGlobal(scale));
    cx.set_global(EditorFontSize(s.editor_font.clamp(EDITOR_FONT_MIN, EDITOR_FONT_MAX)));
    // "" (or an unknown code) follows the OS language.
    let choice = Language::from_key(&s.language);
    cx.set_global(LanguageChoice(choice));
    rust_i18n::set_locale(choice.unwrap_or_else(Language::system).key());
    cx.set_global(CheckUpdates(s.check_updates));
    crate::ui::colors::restore(&s.colors_dark, &s.colors_light, cx);
    // After gpui-component's init: the keymap captures its bindings.
    crate::ui::keymap::init(
        crate::ui::keymap::Preset::from_key(&s.keymap),
        vec![crate::ui::query::fixed_bindings],
        cx,
    );
    s.dark
}

/// "Check for updates at startup" (Settings dialog, `core::update`).
pub struct CheckUpdates(pub bool);
impl Global for CheckUpdates {}

pub fn check_updates(cx: &App) -> bool {
    cx.try_global::<CheckUpdates>().is_none_or(|g| g.0)
}

pub fn set_check_updates(on: bool, cx: &mut App) {
    cx.set_global(CheckUpdates(on));
    persist(cx);
}

/// Write the current settings to `settings.json`.
pub fn persist(cx: &App) {
    use gpui_component::ActiveTheme as _;
    crate::core::storage::save_settings(&crate::core::storage::AppSettings {
        ui_scale: current(cx).key().into(),
        dark: cx.theme().is_dark(),
        editor_font: editor_font_size(cx),
        language: language_choice(cx).map_or("", Language::key).into(),
        check_updates: check_updates(cx),
        keymap: crate::ui::keymap::preset(cx).key().into(),
        colors_dark: crate::ui::colors::stored(cx).0,
        colors_light: crate::ui::colors::stored(cx).1,
    });
}

/// SQL editor font size in design px at the Normal interface scale
/// (rendered through `theme::scaled`); Ctrl+wheel over an editor changes
/// it for every SQL tab.
pub struct EditorFontSize(pub f32);
impl Global for EditorFontSize {}

pub const EDITOR_FONT_DEFAULT: f32 = 14.;
pub const EDITOR_FONT_MIN: f32 = 9.;
pub const EDITOR_FONT_MAX: f32 = 32.;

pub fn editor_font_size(cx: &App) -> f32 {
    cx.try_global::<EditorFontSize>()
        .map(|g| g.0)
        .unwrap_or(EDITOR_FONT_DEFAULT)
}

/// Step the editor font by `delta` px (clamped) and repaint.
pub fn bump_editor_font_size(delta: f32, cx: &mut App) {
    let size = (editor_font_size(cx) + delta).clamp(EDITOR_FONT_MIN, EDITOR_FONT_MAX);
    cx.set_global(EditorFontSize(size));
    cx.refresh_windows();
    persist(cx);
}

#[cfg(test)]
mod tests {
    use super::Language;

    /// Every locale file is compiled in; an unknown locale falls back to
    /// English.
    #[test]
    fn locales_are_embedded() {
        assert_eq!(rust_i18n::t!("settings.title", locale = "ru"), "Настройки");
        assert_eq!(rust_i18n::t!("settings.title", locale = "en"), "Settings");
        assert_eq!(rust_i18n::t!("settings.title", locale = "xx"), "Settings");
        let available = rust_i18n::available_locales!();
        for l in Language::ALL {
            assert!(available.iter().any(|a| a == l.key()), "no locales/{}.yml", l.key());
        }
        assert_eq!(rust_i18n::t!("tree.no_matches", locale = "ru", q = "x"), "Ничего не найдено по «x»");
    }

    /// Every `tr!("key")` / `t!("key")` under src/ui resolves in both
    /// languages — a typo or a forgotten key shows up as a raw key otherwise.
    #[test]
    fn every_ui_key_is_translated() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui"), &mut files);
        let mut missing = Vec::new();
        let mut seen = 0;
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            // Product code only (this test mentions the macros itself).
            let src = src.split("#[cfg(test)]").next().unwrap_or("");
            for marker in ["tr!(\"", "t!(\""] {
                for (ix, _) in src.match_indices(marker) {
                    // `format!("` also ends in `t!("`: a macro name starts
                    // after a non-identifier character.
                    let prev = src[..ix].chars().next_back().unwrap_or(' ');
                    if prev.is_alphanumeric() || prev == '_' {
                        continue;
                    }
                    let rest = &src[ix + marker.len()..];
                    let key = &rest[..rest.find('"').unwrap()];
                    seen += 1;
                    for loc in Language::ALL.map(Language::key) {
                        if rust_i18n::t!(key, locale = loc) == key {
                            missing.push(format!("{loc}: {key} ({})", f.display()));
                        }
                    }
                }
            }
        }
        assert!(seen > 100, "only {seen} keys found — scanner broken?");
        assert!(missing.is_empty(), "untranslated keys:\n{}", missing.join("\n"));
    }

    /// Every language file has exactly the keys of `en.yml`: a key missing
    /// in one would silently show English there.
    #[test]
    fn every_locale_has_every_key() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
        let keys = |code: &str| -> std::collections::BTreeSet<String> {
            let text = std::fs::read_to_string(dir.join(format!("{code}.yml"))).unwrap();
            text.lines()
                .filter(|l| !l.starts_with('#') && !l.starts_with(' ') && l.contains(':'))
                .map(|l| l[..l.find(':').unwrap()].to_string())
                .collect()
        };
        let reference = keys("en");
        assert!(reference.len() > 300);
        for l in Language::ALL {
            let have = keys(l.key());
            let missing: Vec<_> = reference.difference(&have).collect();
            let extra: Vec<_> = have.difference(&reference).collect();
            assert!(missing.is_empty() && extra.is_empty(), "{}: missing {missing:?}, extra {extra:?}", l.key());
        }
    }

    #[test]
    fn os_tags_map_to_languages() {
        assert_eq!(Language::from_os_tag("ru-RU"), Some(Language::Ru));
        assert_eq!(Language::from_os_tag("en_US.UTF-8"), Some(Language::En));
        assert_eq!(Language::from_os_tag("pt-PT"), Some(Language::PtBr));
        assert_eq!(Language::from_os_tag("zh-Hans-CN"), Some(Language::ZhCn));
        assert_eq!(Language::from_os_tag("zh-CN"), Some(Language::ZhCn));
        assert_eq!(Language::from_os_tag("zh-TW"), None);
        assert_eq!(Language::from_os_tag("de"), Some(Language::De));
        assert_eq!(Language::from_os_tag("ko-KR"), None);
        assert_eq!(Language::from_os_tag(""), None);
    }
}
