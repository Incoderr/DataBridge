//! DataBridge entry point: window bootstrap, fonts, theme, root view.

// Release builds on Windows are a GUI app: no console window next to it.
// Debug builds keep the console for logs (`cargo run`).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// UI strings: `t!("key")` looks up locales/<locale>.yml (one file per language).
rust_i18n::i18n!("locales", fallback = "en");

/// Translated UI string as a `SharedString`: `tr!("key")` or
/// `tr!("key", name = value)` for `%{name}` placeholders.
macro_rules! tr {
    ($($arg:tt)*) => {
        gpui::SharedString::from(rust_i18n::t!($($arg)*).into_owned())
    };
}

mod ai_cli;
mod core;
mod drivers;
mod ui;

use gpui::prelude::*;
use gpui::{Bounds, Point, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_component::{Root, ThemeMode};

use ui::app;
use ui::assets;
use ui::theme;

fn main() {
    // CLI: `--mock` runs the built-in demo (seeded connections served by
    // the deterministic mock driver, nothing persisted); without it the
    // app remembers real connections (Stage 3) and connects for real.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ai_mode = args.iter().any(|a| a == "--ai");
    if !ai_mode && args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "DataBridge — database explorer\n\n\
             Usage: databridge [--mock]\n\n\
             Options:\n  \
             --mock  demo mode: seeded connections on the built-in mock driver,\n\
             \x20         nothing is read from or written to the connection store.\n  \
             --ai    headless AI chat on a remembered connection (see --ai --help)."
        );
        return;
    }
    // Headless AI chat: no window, no update housekeeping.
    if ai_mode {
        if args.iter().any(|a| a == "--help" || a == "-h") {
            println!("{}", ai_cli::USAGE);
            return;
        }
        core::registry::init(args.iter().any(|a| a == "--mock"));
        std::process::exit(ai_cli::run(&args));
    }
    let unknown: Vec<&String> = args
        .iter()
        .filter(|a| !matches!(a.as_str(), "--mock"))
        .collect();
    for a in unknown {
        eprintln!("DataBridge: unknown argument {a} (see --help)");
    }
    core::registry::init(args.iter().any(|a| a == "--mock"));
    // Leftovers of earlier updates (a swapped exe, downloaded installers),
    // and the mutex the installer waits for while we run.
    core::update::cleanup();
    core::update::hold_instance_mutex();

    let fonts: Vec<std::borrow::Cow<'static, [u8]>> = vec![
        include_bytes!("../assets/fonts/PublicSans-Regular.ttf")
            .as_slice()
            .into(),
        include_bytes!("../assets/fonts/PublicSans-Medium.ttf")
            .as_slice()
            .into(),
        include_bytes!("../assets/fonts/PublicSans-SemiBold.ttf")
            .as_slice()
            .into(),
        include_bytes!("../assets/fonts/PublicSans-Bold.ttf")
            .as_slice()
            .into(),
        include_bytes!("../assets/fonts/PublicSans-Italic.ttf")
            .as_slice()
            .into(),
        include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")
            .as_slice()
            .into(),
        include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf")
            .as_slice()
            .into(),
        include_bytes!("../assets/fonts/JetBrainsMono-Italic.ttf")
            .as_slice()
            .into(),
    ];

    gpui_platform::application()
        .with_assets(assets::AppAssets)
        .run(move |cx: &mut gpui::App| {
            core::runtime::init();
            cx.text_system().add_fonts(fonts).expect("failed to register fonts");

            gpui_component::init(cx);
            // Saved interface settings (scale, theme, editor font) and the
            // keymap — after gpui-component, whose bindings it captures.
            let dark = ui::settings::restore(cx);
            theme::apply(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);

            let bounds = Bounds {
                origin: Point {
                    x: px(160.),
                    y: px(100.),
                },
                size: size(px(1280.), px(820.)),
            };
            // `open_window` is async since GPUI Kit 0.13; still fail fast
            // (no window means nothing to show) once its task resolves.
            let window = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(760.), px(520.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("DataBridge".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    let view = cx.new(|cx| app::DataBridge::new(window, cx));
                    cx.new(|cx| Root::new(view, window, cx))
                },
            );
            cx.spawn(async move |_| {
                window.await.expect("failed to open window");
            })
            .detach();
        });
}
