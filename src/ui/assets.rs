//! Asset source: DataBridge brand + extra icons first, then the bundled
//! gpui-component Lucide icon set as a fallback.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

/// Brand glyphs for supported databases (simple-icons paths).
static BRAND_ICONS: &[(&str, &[u8])] = &[
    (
        "brand/postgresql.svg",
        include_bytes!("../../assets/icons/postgresql.svg"),
    ),
    ("brand/mysql.svg", include_bytes!("../../assets/icons/mysql.svg")),
    ("brand/sqlite.svg", include_bytes!("../../assets/icons/sqlite.svg")),
    (
        "brand/mongodb.svg",
        include_bytes!("../../assets/icons/mongodb.svg"),
    ),
    ("brand/redis.svg", include_bytes!("../../assets/icons/redis.svg")),
    (
        "brand/mariadb.svg",
        include_bytes!("../../assets/icons/mariadb.svg"),
    ),
    (
        "brand/clickhouse.svg",
        include_bytes!("../../assets/icons/clickhouse.svg"),
    ),
    (
        "brand/apachecassandra.svg",
        include_bytes!("../../assets/icons/apachecassandra.svg"),
    ),
    (
        "brand/scylladb.svg",
        include_bytes!("../../assets/icons/scylladb.svg"),
    ),
    // Wire-compatible products (DbType::brand_icon).
    ("brand/cockroachlabs.svg", include_bytes!("../../assets/icons/cockroachlabs.svg")),
    ("brand/timescale.svg", include_bytes!("../../assets/icons/timescale.svg")),
    ("brand/neon.svg", include_bytes!("../../assets/icons/neon.svg")),
    ("brand/supabase.svg", include_bytes!("../../assets/icons/supabase.svg")),
    ("brand/tidb.svg", include_bytes!("../../assets/icons/tidb.svg")),
    ("brand/planetscale.svg", include_bytes!("../../assets/icons/planetscale.svg")),
    ("brand/singlestore.svg", include_bytes!("../../assets/icons/singlestore.svg")),
    ("brand/apachedoris.svg", include_bytes!("../../assets/icons/apachedoris.svg")),
    ("brand/oceanbase.svg", include_bytes!("../../assets/icons/oceanbase.svg")),
    ("brand/ferretdb.svg", include_bytes!("../../assets/icons/ferretdb.svg")),
    ("brand/amazondocumentdb.svg", include_bytes!("../../assets/icons/amazondocumentdb.svg")),
    // Not in simple-icons: drawn in its style for DataBridge (unofficial).
    ("brand/yugabytedb.svg", include_bytes!("../../assets/icons/yugabytedb.svg")),
    ("brand/starrocks.svg", include_bytes!("../../assets/icons/starrocks.svg")),
    ("brand/azurecosmosdb.svg", include_bytes!("../../assets/icons/azurecosmosdb.svg")),
    ("brand/valkey.svg", include_bytes!("../../assets/icons/valkey.svg")),
    ("brand/keydb.svg", include_bytes!("../../assets/icons/keydb.svg")),
    ("brand/dragonfly.svg", include_bytes!("../../assets/icons/dragonfly.svg")),
];

/// Extra Lucide glyphs missing from the bundled gpui-component icon set.
static EXTRA_ICONS: &[(&str, &[u8])] = &[
    ("icons/cube.svg", include_bytes!("../../assets/icons/cube.svg")),
    // The app's own mark (one-color; the colored one is assets/logo.svg).
    ("icons/databridge.svg", include_bytes!("../../assets/icons/databridge.svg")),
    ("icons/table.svg", include_bytes!("../../assets/icons/table.svg")),
    ("icons/braces.svg", include_bytes!("../../assets/icons/braces.svg")),
    ("icons/schema.svg", include_bytes!("../../assets/icons/schema.svg")),
    ("icons/sigma.svg", include_bytes!("../../assets/icons/sigma.svg")),
    ("icons/filter.svg", include_bytes!("../../assets/icons/filter.svg")),
    (
        "icons/download.svg",
        include_bytes!("../../assets/icons/download.svg"),
    ),
    ("icons/play.svg", include_bytes!("../../assets/icons/play.svg")),
    ("icons/stop.svg", include_bytes!("../../assets/icons/stop.svg")),
    // Settings → Keyboard tab.
    ("icons/keyboard.svg", include_bytes!("../../assets/icons/keyboard.svg")),
    // Records toolbar: edit / delete row (not in the kit's embedded set).
    ("icons/pencil.svg", include_bytes!("../../assets/icons/pencil.svg")),
    ("icons/trash.svg", include_bytes!("../../assets/icons/trash.svg")),
    // Status badges (`ui::badge`): running, idle, sent (lucide).
    ("icons/circle-dashed.svg", include_bytes!("../../assets/icons/circle-dashed.svg")),
    ("icons/clock.svg", include_bytes!("../../assets/icons/clock.svg")),
    ("icons/send.svg", include_bytes!("../../assets/icons/send.svg")),
    // Workspace empty state (own drawing: stacked table cards + spark).
    ("icons/empty-tables.svg", include_bytes!("../../assets/icons/empty-tables.svg")),
    // Results pane chart toggle / kinds (chart-pie is in the kit's set).
    ("icons/chart-column.svg", include_bytes!("../../assets/icons/chart-column.svg")),
    ("icons/chart-line.svg", include_bytes!("../../assets/icons/chart-line.svg")),
    ("icons/chart-area.svg", include_bytes!("../../assets/icons/chart-area.svg")),
    // Explorer tree and rail.
    ("icons/database.svg", include_bytes!("../../assets/icons/database.svg")),
    ("icons/column.svg", include_bytes!("../../assets/icons/column.svg")),
    ("icons/key.svg", include_bytes!("../../assets/icons/key.svg")),
    ("icons/collapse-all.svg", include_bytes!("../../assets/icons/collapse-all.svg")),
    ("icons/unplug.svg", include_bytes!("../../assets/icons/unplug.svg")),
    // Pub/Sub (Redis): lucide `radio`.
    ("icons/radio.svg", include_bytes!("../../assets/icons/radio.svg")),
];

/// DataBridge's own icon family (`assets/icons/v2`, drawn for it with
/// `icongen.py`: 20×20, one 1.5 stroke, round caps; `run` and the AI mark
/// filled). They replace the Lucide glyph at the same path, so every
/// `Icon` — ours and the kit's — picks them up.
static V2_ICONS: &[(&str, &[u8])] = &[
    ("icons/table.svg", include_bytes!("../../assets/icons/v2/table.svg")),
    ("icons/stop.svg", include_bytes!("../../assets/icons/v2/stop.svg")),
    ("icons/chart-column.svg", include_bytes!("../../assets/icons/v2/chart.svg")),
    ("icons/pencil.svg", include_bytes!("../../assets/icons/v2/pencil.svg")),
    ("icons/filter.svg", include_bytes!("../../assets/icons/v2/filter.svg")),
    ("icons/database.svg", include_bytes!("../../assets/icons/v2/database.svg")),
    ("icons/sigma.svg", include_bytes!("../../assets/icons/v2/function.svg")),
    ("icons/refresh-cw.svg", include_bytes!("../../assets/icons/v2/refresh.svg")),
    ("icons/play.svg", include_bytes!("../../assets/icons/v2/play.svg")),
    ("icons/keyboard.svg", include_bytes!("../../assets/icons/v2/keyboard.svg")),
    ("icons/key.svg", include_bytes!("../../assets/icons/v2/key.svg")),
    ("icons/download.svg", include_bytes!("../../assets/icons/v2/export.svg")),
    ("icons/clock.svg", include_bytes!("../../assets/icons/v2/history.svg")),
    ("icons/trash.svg", include_bytes!("../../assets/icons/v2/trash.svg")),
    ("icons/plus.svg", include_bytes!("../../assets/icons/v2/plus.svg")),
    ("icons/search.svg", include_bytes!("../../assets/icons/v2/search.svg")),
    ("icons/palette.svg", include_bytes!("../../assets/icons/v2/palette.svg")),
    ("icons/eye.svg", include_bytes!("../../assets/icons/v2/view.svg")),
    ("icons/collapse-all.svg", include_bytes!("../../assets/icons/v2/collapse-all.svg")),
    ("icons/unplug.svg", include_bytes!("../../assets/icons/v2/unplug.svg")),
    ("icons/column.svg", include_bytes!("../../assets/icons/v2/column.svg")),
    ("icons/braces.svg", include_bytes!("../../assets/icons/v2/braces.svg")),
    ("icons/send.svg", include_bytes!("../../assets/icons/v2/send.svg")),
    ("icons/undo.svg", include_bytes!("../../assets/icons/v2/undo.svg")),
    ("icons/undo-2.svg", include_bytes!("../../assets/icons/v2/undo.svg")),
    ("icons/redo.svg", include_bytes!("../../assets/icons/v2/redo.svg")),
    ("icons/redo-2.svg", include_bytes!("../../assets/icons/v2/redo.svg")),
    ("icons/copy.svg", include_bytes!("../../assets/icons/v2/copy.svg")),
    ("icons/close.svg", include_bytes!("../../assets/icons/v2/x.svg")),
    ("icons/chevron-right.svg", include_bytes!("../../assets/icons/v2/chevron-right.svg")),
    ("icons/chevron-down.svg", include_bytes!("../../assets/icons/v2/chevron-down.svg")),
    ("icons/chevron-left.svg", include_bytes!("../../assets/icons/v2/chevron-left.svg")),
    ("icons/chevron-up.svg", include_bytes!("../../assets/icons/v2/chevron-up.svg")),
    ("icons/chevrons-up-down.svg", include_bytes!("../../assets/icons/v2/chevrons-up-down.svg")),
    ("icons/square-terminal.svg", include_bytes!("../../assets/icons/v2/query.svg")),
    ("icons/settings.svg", include_bytes!("../../assets/icons/v2/settings.svg")),
    ("icons/check.svg", include_bytes!("../../assets/icons/v2/check.svg")),
    ("icons/triangle-alert.svg", include_bytes!("../../assets/icons/v2/warning.svg")),
    ("icons/circle-check.svg", include_bytes!("../../assets/icons/v2/check-circle.svg")),
    ("icons/circle-x.svg", include_bytes!("../../assets/icons/v2/circle-x.svg")),
    ("icons/circle-alert.svg", include_bytes!("../../assets/icons/v2/circle-alert.svg")),
    ("icons/info.svg", include_bytes!("../../assets/icons/v2/info.svg")),
    ("icons/bot.svg", include_bytes!("../../assets/icons/v2/sparkle.svg")),
    ("icons/ellipsis-vertical.svg", include_bytes!("../../assets/icons/v2/ellipsis-vertical.svg")),
    ("icons/ellipsis.svg", include_bytes!("../../assets/icons/v2/ellipsis.svg")),
    ("icons/arrow-up.svg", include_bytes!("../../assets/icons/v2/arrow-up.svg")),
    ("icons/arrow-down.svg", include_bytes!("../../assets/icons/v2/arrow-down.svg")),
    ("icons/arrow-right.svg", include_bytes!("../../assets/icons/v2/arrow-right.svg")),
    ("icons/arrow-left.svg", include_bytes!("../../assets/icons/v2/arrow-left.svg")),
    ("icons/minus.svg", include_bytes!("../../assets/icons/v2/minus.svg")),
];

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = V2_ICONS.iter().find(|(p, _)| *p == path)
        {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        if let Some((_, bytes)) = BRAND_ICONS.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        if let Some((_, bytes)) = EXTRA_ICONS.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(BRAND_ICONS
            .iter()
            .chain(EXTRA_ICONS.iter())
            .map(|(p, _)| SharedString::from(*p))
            .chain(gpui_kit_assets::Assets.list(path)?)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every database type's brand glyph is registered.
    #[test]
    fn every_brand_icon_loads() {
        for t in crate::core::model::DbType::ALL {
            assert!(
                matches!(AppAssets.load(t.brand_icon()), Ok(Some(_))),
                "{} ({:?})",
                t.brand_icon(),
                t
            );
        }
    }

    /// Every Graphite replacement stands in for a glyph that exists, so
    /// the classic look never loses an icon the Graphite one draws.
    #[test]
    fn every_v2_icon_replaces_a_known_glyph() {
        for (path, bytes) in V2_ICONS {
            assert!(std::str::from_utf8(bytes).is_ok_and(|s| s.contains("<svg")), "{path}");
            let classic = EXTRA_ICONS.iter().any(|(p, _)| p == path)
                || matches!(gpui_kit_assets::Assets.load(path), Ok(Some(_)));
            assert!(classic, "{path} has no classic glyph");
        }
    }

    /// Every `"icons/….svg"` the UI names must load — a glyph missing from
    /// both our assets and the kit's embedded set renders as nothing.
    #[test]
    fn every_icon_path_in_the_ui_loads() {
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
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            // Product code only (this test names a pattern itself).
            let src = src.split("#[cfg(test)]").next().unwrap_or("");
            for (ix, _) in src.match_indices("\"icons/") {
                let rest = &src[ix + 1..];
                let path = &rest[..rest.find('"').unwrap()];
                if path.ends_with(".svg") && !matches!(AppAssets.load(path), Ok(Some(_))) {
                    missing.push(format!("{path} ({})", f.display()));
                }
            }
        }
        assert!(missing.is_empty(), "icons that do not load:\n{}", missing.join("\n"));
    }
}
