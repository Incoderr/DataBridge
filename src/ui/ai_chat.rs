//! AI side chat (Stage 6): a right-hand panel talking to any
//! OpenAI-compatible server (`core::ai`). The active connection's schema
//! (names + types, never rows) goes into the system prompt on every send.
//!
//! Two modes (`AiMode`, saved in `ai.json`):
//! - **Manual** — code blocks get Run / Open in SQL tab / Copy; nothing
//!   executes without a click.
//! - **Auto** — after each answer the assistant's statements run in order
//!   (stop on the first error), the outcomes go back to the model as
//!   `[ok]` / `[error]` messages and it continues, up to
//!   `ai::MAX_AUTO_STEPS` rounds. `ai::needs_confirmation` statements
//!   (DROP, TRUNCATE, UPDATE/DELETE without WHERE) always wait for Run.
//!   The request (`ai::wire`) and the Auto decision (`ai::plan_auto`) are
//!   shared with the headless `--ai` mode (`ai_cli.rs`).
//!
//! The assistant can also *show* things (`ai::Block`):
//! - ```` ```chart <kind> x=… y=… ```` blocks draw their query as a chart
//!   right in the transcript. A finished answer builds its charts at
//!   once when the query is `ai::is_read_only` (both modes — reading is
//!   what a chart is); anything else, and charts of a reopened
//!   conversation, wait for "Build chart". "Open in tab" puts the query
//!   into a SQL tab that runs it and shows the same chart. Rows stay
//!   on screen; they never go back to the model. Slots are keyed by
//!   (entry, block) and stale-guarded by `chart_gen`.
//! - ```` ```open ```` blocks (`table <schema>.<name>`, `diagram <schema>`)
//!   open those workspace tabs when the answer finishes; the chips
//!   stay in the transcript to reopen them.
//!
//! The assistant's prose (`Block::Text`) is Markdown, drawn by the kit's
//! `TextView` (`prose`). It is model output, so images are never loaded and
//! only web / mail links open. User messages stay plain text.
//!
//! Until the first text arrives the answer reads "thinking…" with the seconds
//! since the request (`start_clock`). Reasoning the server streams sits above
//! the answer, folded (`render_reasoning`); it opens while still growing.
//! Unfolded, it is at most `REASONING_MAX_H` tall and scrolls on its own
//! (following its end while the model still thinks).
//!
//! Scrolling (`StickyScroll`): the transcript follows new text only while
//! it is at the bottom; scrolled up, it stays put and offers "To latest".
//! Sending always returns to the bottom.
//!
//! Under an answer: model · time · speed (`stats_line`). The header's ring
//! shows how full the context window is and opens the token details of the
//! newest answer (`context_rows`). The composer names the model (click:
//! settings) and picks its reasoning effort, when the model has one. The
//! window size and the efforts come from the server's model list, fetched
//! quietly with the first message when not known yet (`ensure_info`).
//!
//! Conversations persist in `ai_history.json` (history list in the
//! header). Enter sends, Shift+Enter inserts a newline (chat convention). Streaming and
//! execution are stale-guarded by `send_id` (same pattern as
//! `RecordsDelegate::load`); Stop bumps it and drops the stream task,
//! which cancels the HTTP request.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    Anchor, ClipboardItem, Context, Entity, FontWeight, Hsla, Image, ImageSource, IntoElement, Overflow,
    ParentElement, Pixels, Render, ScrollHandle, SharedString, StyleRefinement, Styled, Subscription, Task, WeakEntity, Window, div, point, px,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::popover::Popover;
use gpui_component::progress::ProgressCircle;
use gpui_component::scroll::{ScrollableElement, Scrollbar, ScrollbarMode};
use gpui_component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_component::text::{TextView, TextViewStyle};
use gpui_component::{Disableable, Icon, IconName, Sizable, h_flex, v_flex};

use crate::core::ai::{
    self, AiConfig, AiEvent, AiMode, AiSettings, AnswerStats, AutoHold, Block, Conversation,
    Entry, ModelInfo, OpenTarget, PRESETS, Provider, Reasoning,
};
use crate::core::chart::{self, ChartData, ChartRequest, ChartSpec};
use crate::core::model::group_digits;
use crate::core::session::CancelToken;

use crate::ui::app::DataBridge;
use crate::ui::query::RESULT_LIMIT;
use crate::ui::badge::{self, Status};
use crate::ui::theme;

/// A ```` ```chart ```` block's state in the transcript.
enum ChartSlot {
    Loading,
    Ready { spec: ChartSpec, data: Rc<ChartData>, key: u64 },
    Failed(String),
}

pub struct AiChatView {
    app: WeakEntity<DataBridge>,
    /// Providers + mode as saved in `ai.json`.
    settings: AiSettings,
    /// Request config of the active provider (derived from `settings`).
    cfg: AiConfig,
    conv_id: String,
    entries: Vec<Entry>,
    history: Vec<Conversation>,
    show_history: bool,
    input: Entity<TextareaState>,
    scroll: StickyScroll,
    streaming: bool,
    /// When the current answer was asked for.
    asked: Instant,
    /// Statements are being executed (manual Run or an Auto round).
    running: bool,
    send_id: u64,
    task: Option<Task<()>>,
    /// Cancels the statement being executed (Stop); dropping `task` alone
    /// would leave it running in the database.
    exec_cancel: Option<CancelToken>,
    /// Auto rounds since the user's last message.
    auto_steps: usize,
    /// Charts of the transcript by (entry, block) index.
    charts: HashMap<(usize, usize), ChartSlot>,
    /// Stale guard of chart queries: bumped whenever the transcript is
    /// replaced or truncated (the indexes would point elsewhere).
    chart_gen: u64,
    /// Answers (entry index) whose reasoning is unfolded, with the fold's
    /// own scroll position (it is `REASONING_MAX_H` tall at most).
    open_reasoning: HashMap<usize, StickyScroll>,
    error: Option<String>,
    notice: Option<String>,
    // settings
    show_settings: bool,
    /// The preset picker ("Add provider") is open.
    adding: bool,
    name: Entity<InputState>,
    base_url: Entity<InputState>,
    model: Entity<InputState>,
    api_key: Entity<InputState>,
    models: Vec<ModelInfo>,
    models_loading: bool,
    models_gen: u64,
    /// The server's models: a searchable dropdown instead of one button
    /// per model (OpenRouter lists 400+). The Model field stays for ids
    /// the server does not list (under "Advanced").
    model_select: Entity<SelectState<SearchableVec<String>>>,
    /// Name, server URL and the raw model id are shown.
    show_advanced: bool,
    _subs: Vec<Subscription>,
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn is_ddl(sql: &str) -> bool {
    crate::core::model::changes_schema(sql)
}

/// Height of unfolded reasoning; longer reasoning scrolls inside the fold.
const REASONING_MAX_H: f32 = 240.;

/// How close to the end counts as "at the bottom": about a line of text.
const BOTTOM_ZONE: Pixels = px(24.);

/// A scroll position that sticks to the end of growing content until the
/// user scrolls up.
struct StickyScroll {
    handle: ScrollHandle,
    follow: bool,
    /// Offset seen by the previous `sync`.
    last: Pixels,
    /// The next frame grows without being followed.
    hold: bool,
}

impl StickyScroll {
    fn new() -> Self {
        Self { handle: ScrollHandle::new(), follow: true, last: px(0.), hold: false }
    }

    /// Distance to the end as of the last frame, plus what the user
    /// scrolled since (offsets are negative).
    fn distance(&self) -> Pixels {
        self.handle.max_offset().y + self.handle.offset().y
    }

    /// Call in every render that draws the content. A following frame ends
    /// exactly at the bottom, so any distance means the user went up;
    /// coming back down, the last line is close enough.
    fn sync(&mut self) {
        let offset = self.handle.offset().y;
        if std::mem::take(&mut self.hold) {
            self.follow = false;
            self.last = offset;
            return;
        }
        let distance = self.distance();
        self.follow = distance <= px(1.) || (!self.follow && offset < self.last && distance <= BOTTOM_ZONE);
        self.last = offset;
        if self.follow {
            // Applied in this frame's layout, so it includes what just grew.
            self.handle.scroll_to_bottom();
        }
    }

    /// The user unfolds something: keep it where it is instead of running
    /// to the end of what appears.
    fn hold(&mut self) {
        self.hold = true;
    }

    /// Go to the end and follow it (from the next render on).
    fn to_bottom(&mut self) {
        self.handle.set_offset(point(px(0.), -self.handle.max_offset().y));
        self.follow = true;
        self.hold = false;
    }

    /// Far enough from the end to offer the way back.
    fn is_away(&self) -> bool {
        !self.follow && self.distance() > BOTTOM_ZONE
    }
}

/// Thousands and decimal separators of the UI language.
fn separators(locale: &str) -> (&'static str, &'static str) {
    match locale {
        "ru" | "fr" => ("\u{a0}", ","),
        "de" | "es" | "pt-BR" => (".", ","),
        _ => (",", "."),
    }
}

fn count(n: u64) -> String {
    group_digits(n).replace(',', separators(&rust_i18n::locale()).0)
}

fn decimal(v: f32) -> String {
    format!("{v:.1}").replace('.', separators(&rust_i18n::locale()).1)
}

/// `1,240 → 860`, with `≈` before an estimate.
fn token_flow(s: &AnswerStats) -> String {
    let approx = if s.estimated { "≈" } else { "" };
    match s.prompt {
        Some(p) => format!("{} → {approx}{}", count(p), count(s.completion)),
        None => format!("{approx}{}", count(s.completion)),
    }
}

/// The line under an answer: model · time · speed.
fn stats_line(s: &AnswerStats) -> String {
    let mut parts = Vec::new();
    if !s.model.is_empty() {
        parts.push(s.model.clone());
    }
    if let Some(ms) = s.total_ms {
        parts.push(seconds(ms));
    }
    if let Some(v) = s.speed {
        let approx = if s.estimated { "≈" } else { "" };
        let v = if v < 10. { decimal(v) } else { count(v.round() as u64) };
        parts.push(tr!("ai.stats_speed", n = format!("{approx}{v}")).to_string());
    }
    parts.join(" · ")
}

/// `3.1 s`, whole seconds from ten on.
fn seconds(ms: u64) -> String {
    let s = ms as f32 / 1000.;
    let n = if s < 9.95 { decimal(s) } else { count(s.round() as u64) };
    tr!("ai.stats_time", n = n).to_string()
}

/// "thinking… 12 s"; the first second goes without a number.
fn thinking_label(elapsed: Duration) -> String {
    match elapsed.as_secs() {
        0 => tr!("ai.thinking").to_string(),
        s => format!("{} {}", tr!("ai.thinking"), tr!("ai.stats_time", n = count(s))),
    }
}

/// Share of the context window in use, in whole percent; anything counts as
/// at least 1.
fn usage_percent(used: u64, limit: u64) -> u64 {
    ((used as f64 / limit.max(1) as f64 * 100.).round() as u64).max((used > 0) as u64)
}

/// The context panel: label and value. The parts do not overlap: input is
/// without the cache, output without reasoning, and all add up to the total.
fn context_rows(
    last: Option<&AnswerStats>,
    limit: Option<u64>,
    total: Option<&AnswerStats>,
) -> Vec<(SharedString, String)> {
    let dash = || "—".to_string();
    let approx = if last.is_some_and(|s| s.estimated) { "≈" } else { "" };
    let out = |f: fn(&AnswerStats) -> u64| last.map_or_else(dash, |s| format!("{approx}{}", count(f(s))));
    // Only the server's `usage` knows these.
    let known = last.filter(|s| s.prompt.is_some());
    let used = last.and_then(|s| s.context());
    vec![
        (tr!("ai.ctx_limit"), limit.map_or_else(dash, count)),
        (tr!("ai.ctx_total"), used.map_or_else(dash, |n| format!("{approx}{}", count(n)))),
        (
            tr!("ai.ctx_usage"),
            used.zip(limit).map_or_else(dash, |(n, l)| format!("{approx}{}%", usage_percent(n, l))),
        ),
        (
            tr!("ai.ctx_input"),
            known.map_or_else(dash, |s| {
                count(s.prompt.unwrap_or(0).saturating_sub(s.cache_read + s.cache_write))
            }),
        ),
        (tr!("ai.ctx_output"), out(|s| s.completion.saturating_sub(s.reasoning))),
        (tr!("ai.ctx_reasoning"), out(|s| s.reasoning)),
        (
            tr!("ai.ctx_cache"),
            known.map_or_else(dash, |s| format!("{} / {}", count(s.cache_read), count(s.cache_write))),
        ),
        (tr!("ai.ctx_first"), last.and_then(|s| s.first_ms).map_or_else(dash, seconds)),
        (tr!("ai.ctx_conversation"), total.map_or_else(dash, token_flow)),
    ]
}

/// "xhigh" → "Xhigh"; the levels are protocol words and stay untranslated.
fn effort_label(effort: &str) -> SharedString {
    let mut c = effort.chars();
    match c.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), c.as_str()).into(),
        None => tr!("ai.effort_default"),
    }
}

/// Links of an answer that may open: never `file:`, UNC paths or app schemes.
fn is_safe_link(url: &str) -> bool {
    let url = url.trim().to_ascii_lowercase();
    ["https://", "http://", "mailto:"].iter().any(|s| url.starts_with(s))
}

/// The assistant's prose as Markdown. Wide tables scroll sideways: the
/// panel is narrow.
fn prose(id: SharedString, text: String) -> TextView {
    let mut table = StyleRefinement::default();
    table.overflow.x = Some(Overflow::Scroll);
    TextView::markdown(id, text)
        .style(TextViewStyle::default().table(table))
        // Fetching an image would let an answer send data to its URL.
        .image_source(|_| ImageSource::Image(Arc::new(Image::empty())))
        .on_link_click(|url, _, _, cx| {
            if is_safe_link(url) {
                cx.open_url(url);
            }
        })
}

/// At most `n` lines of `s`, with a marker when something was cut.
fn clip_lines(s: &str, n: usize) -> String {
    let mut lines = s.lines();
    let head: Vec<&str> = lines.by_ref().take(n).collect();
    let rest = lines.count();
    let mut out = head.join("\n");
    if rest > 0 {
        out.push_str(&format!("\n… {}", tr!("ai.more_lines", n = rest)));
    }
    out
}

impl AiChatView {
    pub fn new(app: WeakEntity<DataBridge>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = ai::load_settings();
        let cfg = settings.config();
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 10)
                // Enter submits (PressEnter, no newline); Shift+Enter
                // inserts the newline.
                .submit_on_enter(true)
                .placeholder(tr!("ai.placeholder"))
        });
        let field = |v: &str, ph: &str, masked: bool, window: &mut Window, cx: &mut Context<Self>| {
            let (v, ph) = (v.to_string(), ph.to_string());
            cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(ph).masked(masked);
                s.set_value(v, window, cx);
                s
            })
        };
        let name = field(
            settings.active().map(|p| p.name.as_str()).unwrap_or(""),
            &tr!("common.name"),
            false,
            window,
            cx,
        );
        let base_url = field(&cfg.base_url, "https://…/v1", false, window, cx);
        let model = field(&cfg.model, &tr!("ai.model_ph"), false, window, cx);
        let api_key = field(&cfg.api_key, &tr!("ai.key_ph"), true, window, cx);
        let model_select =
            cx.new(|cx| SelectState::new(SearchableVec::new(Vec::<String>::new()), None, window, cx).searchable(true));
        // Picking a model applies it at once (no Save needed).
        let model_sub = cx.subscribe_in(&model_select, window, |this, _, ev: &SelectEvent<SearchableVec<String>>, window, cx| {
            let SelectEvent::Confirm(Some(m)) = ev else { return };
            this.pick_model(m.clone(), window, cx);
        });

        // Enter (and Ctrl+Enter) send; Shift+Enter is a newline, which the
        // input inserts itself (`submit_on_enter`).
        let send_sub = cx.subscribe_in(&input, window, |this, _, ev, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = ev {
                if !this.busy() {
                    this.send(window, cx);
                }
            }
        });
        let show_settings = cfg.model.trim().is_empty();
        let adding = settings.providers.is_empty();
        Self {
            app,
            settings,
            cfg,
            conv_id: new_id(),
            entries: Vec::new(),
            history: ai::load_history(),
            show_history: false,
            input,
            scroll: StickyScroll::new(),
            streaming: false,
            asked: Instant::now(),
            running: false,
            send_id: 0,
            exec_cancel: None,
            task: None,
            auto_steps: 0,
            charts: HashMap::new(),
            chart_gen: 0,
            open_reasoning: HashMap::new(),
            error: None,
            notice: None,
            show_settings,
            adding,
            name,
            base_url,
            model,
            api_key,
            models: Vec::new(),
            models_loading: false,
            models_gen: 0,
            model_select,
            show_advanced: false,
            _subs: vec![send_sub, model_sub],
        }
    }

    fn busy(&self) -> bool {
        self.streaming || self.running
    }

    // ---------------- settings ----------------

    fn read_settings(&self, cx: &Context<Self>) -> AiConfig {
        AiConfig {
            base_url: self.base_url.read(cx).value().trim().to_string(),
            model: self.model.read(cx).value().trim().to_string(),
            api_key: self.api_key.read(cx).value().trim().to_string(),
            ..self.cfg.clone()
        }
    }

    /// Copy the form into the active provider and persist it (file + key).
    fn commit_inputs(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        let form = self.read_settings(cx);
        let Some(p) = self.settings.active_mut() else { return };
        if !name.is_empty() {
            p.name = name;
        }
        p.base_url = form.base_url;
        p.model = form.model;
        p.api_key = form.api_key;
        p.learn(&self.models);
        let p = p.clone();
        ai::save_key(&p);
        ai::save_settings(&self.settings);
        self.cfg = self.settings.config();
    }

    /// Open / close the settings; opening loads the model list when the
    /// provider is set up and it is not loaded yet.
    fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_settings = !self.show_settings;
        if self.show_settings {
            self.ensure_models(window, cx);
        }
        cx.notify();
    }

    /// Load the model list unless it is loaded / loading, or the provider
    /// cannot answer yet (no URL, or a hosted service without its key).
    fn ensure_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.models.is_empty() || self.models_loading {
            return;
        }
        let form = self.read_settings(cx);
        let needs_key = PRESETS.iter().any(|p| p.needs_key && p.base_url == form.base_url);
        if form.base_url.is_empty() || (needs_key && form.api_key.is_empty()) {
            return;
        }
        self.fetch_models(false, window, cx);
    }

    /// Learn the current model's context window and efforts, unless known.
    fn ensure_info(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.cfg.model.trim();
        if model.is_empty() || self.cfg.info.is_some() || !self.models.is_empty() || self.models_loading {
            return;
        }
        self.fetch_models(true, window, cx);
    }

    fn set_effort(&mut self, effort: String, cx: &mut Context<Self>) {
        if let Some(p) = self.settings.active_mut() {
            p.effort = effort;
            ai::save_settings(&self.settings);
            self.cfg = self.settings.config();
        }
        cx.notify();
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.commit_inputs(cx);
        self.show_settings = false;
        self.error = None;
        cx.notify();
    }

    /// Fill the form from the active provider; the model list belongs to
    /// the previous server, so it is dropped (and any fetch in flight).
    fn load_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.settings.active().cloned();
        let get = |f: fn(&Provider) -> &String| p.as_ref().map(|p| f(p).clone()).unwrap_or_default();
        let vals = [
            (&self.name, get(|p| &p.name)),
            (&self.base_url, get(|p| &p.base_url)),
            (&self.model, get(|p| &p.model)),
            (&self.api_key, get(|p| &p.api_key)),
        ];
        for (input, v) in vals {
            input.update(cx, |s, cx| s.set_value(v, window, cx));
        }
        self.models.clear();
        self.models_gen += 1;
        self.models_loading = false;
        self.model_select
            .update(cx, |s, cx| s.set_items(SearchableVec::new(Vec::<String>::new()), window, cx));
        self.error = None;
        cx.notify();
    }

    fn select_provider(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.active().is_some_and(|p| p.id == id) {
            return;
        }
        self.commit_inputs(cx);
        self.settings.active = id;
        ai::save_settings(&self.settings);
        self.cfg = self.settings.config();
        self.load_inputs(window, cx);
        self.ensure_models(window, cx);
    }

    fn add_provider(&mut self, preset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(preset) = PRESETS.get(preset) else { return };
        self.commit_inputs(cx);
        let p = Provider::from_preset(preset, &self.settings.providers);
        self.settings.active = p.id.clone();
        self.settings.providers.push(p);
        ai::save_settings(&self.settings);
        self.cfg = self.settings.config();
        self.adding = false;
        self.load_inputs(window, cx);
        if preset.needs_key {
            self.notice = Some(tr!("ai.paste_key", name = preset.name).to_string());
        } else if !preset.base_url.is_empty() {
            self.ensure_models(window, cx);
        } else {
            // Custom: the URL is the first thing to fill in.
            self.show_advanced = true;
        }
    }

    fn remove_provider(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.settings.active().cloned() else { return };
        ai::forget_provider(&p);
        self.settings.providers.retain(|x| x.id != p.id);
        self.settings.active = self.settings.providers.first().map(|x| x.id.clone()).unwrap_or_default();
        ai::save_settings(&self.settings);
        self.cfg = self.settings.config();
        self.adding = self.settings.providers.is_empty();
        self.load_inputs(window, cx);
    }

    fn set_mode(&mut self, mode: AiMode, cx: &mut Context<Self>) {
        self.settings.mode = mode;
        self.cfg.mode = mode;
        ai::save_settings(&self.settings);
        cx.notify();
    }

    /// `quiet`: a background lookup, which leaves the error line alone.
    fn fetch_models(&mut self, quiet: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.models_gen += 1;
        let id = self.models_gen;
        self.models_loading = true;
        if !quiet {
            self.error = None;
        }
        cx.notify();
        let rx = ai::list_models(self.read_settings(cx));
        cx.spawn_in(window, async move |this, cx| {
            let res = rx.await;
            let _ = cx.update(|window, cx| {
                let _ = this.update(cx, |v, cx| {
                    if v.models_gen != id {
                        return;
                    }
                    v.models_loading = false;
                    match res {
                        Ok(Err(_)) | Err(_) if quiet => {}
                        Ok(Ok(list)) if list.is_empty() && quiet => {}
                        Ok(Ok(list)) if list.is_empty() => v.error = Some(tr!("ai.no_models").into()),
                        Ok(Ok(list)) => {
                            let current = v.model.read(cx).value().trim().to_string();
                            v.model_select.update(cx, |s, cx| {
                                let ids: Vec<String> = list.iter().map(|m| m.id.clone()).collect();
                                s.set_items(SearchableVec::new(ids), window, cx);
                                s.set_selected_value(&current, window, cx);
                            });
                            v.models = list;
                            if let Some(p) = v.settings.active_mut() {
                                p.learn(&v.models);
                                ai::save_settings(&v.settings);
                                v.cfg = v.settings.config();
                            }
                        }
                        Ok(Err(e)) => v.error = Some(e.message().to_string()),
                        Err(_) => v.error = Some(tr!("ai.cancelled").into()),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn pick_model(&mut self, m: String, window: &mut Window, cx: &mut Context<Self>) {
        self.model.update(cx, |s, cx| s.set_value(m, window, cx));
        self.commit_inputs(cx);
        self.error = None;
        cx.notify();
    }

    // ---------------- history ----------------

    fn persist(&mut self) {
        if self.entries.is_empty() {
            return;
        }
        let conv = Conversation {
            id: self.conv_id.clone(),
            title: Conversation::derive_title(&self.entries),
            updated: ai::now_ms(),
            entries: self.entries.clone(),
        };
        // Re-reads the file: conversations saved by `--ai` meanwhile stay.
        self.history = ai::store_conversation(conv);
    }

    fn new_chat(&mut self, cx: &mut Context<Self>) {
        self.stop(cx);
        self.persist();
        self.conv_id = new_id();
        self.entries.clear();
        self.scroll.to_bottom();
        self.reset_blocks();
        self.error = None;
        self.notice = None;
        self.show_history = false;
        cx.notify();
    }

    fn open_conv(&mut self, id: String, cx: &mut Context<Self>) {
        self.stop(cx);
        self.persist();
        if let Some(c) = self.history.iter().find(|c| c.id == id) {
            self.conv_id = c.id.clone();
            self.entries = c.entries.clone();
        }
        self.reset_blocks();
        self.error = None;
        self.notice = None;
        self.show_history = false;
        self.scroll.to_bottom();
        cx.notify();
    }

    fn delete_conv(&mut self, id: String, cx: &mut Context<Self>) {
        self.history = ai::delete_conversation(&id);
        if self.conv_id == id {
            self.stop(cx);
            self.conv_id = new_id();
            self.entries.clear();
            self.scroll.to_bottom();
            self.reset_blocks();
        }
        cx.notify();
    }

    // ---------------- chat ----------------

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.send_id += 1;
        self.task = None; // drops the receiver → the sidecar request stops
        if let Some(cancel) = self.exec_cancel.take() {
            cancel.cancel();
        }
        if self.streaming {
            self.drop_empty_answer();
        }
        self.streaming = false;
        self.running = false;
        cx.notify();
    }

    /// The answer ended before its first text.
    fn drop_empty_answer(&mut self) {
        if matches!(self.entries.last(), Some(Entry::Assistant { text, .. }) if text.is_empty()) {
            self.entries.pop();
            self.open_reasoning.remove(&self.entries.len());
        }
    }

    /// The current answer has no text yet.
    fn thinking(&self) -> bool {
        self.streaming
            && matches!(self.entries.last(), Some(Entry::Assistant { text, .. }) if text.trim().is_empty())
    }

    /// Redraw every second while the model thinks: the seconds on screen are
    /// the only sign of life of a server that streams no reasoning.
    fn start_clock(&self, cx: &mut Context<Self>) {
        let id = self.send_id;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let thinking = this.update(cx, |v, cx| {
                    let thinking = v.send_id == id && v.thinking();
                    if thinking {
                        cx.notify();
                    }
                    thinking
                });
                if !thinking.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn toggle_reasoning(&mut self, mi: usize, cx: &mut Context<Self>) {
        if self.open_reasoning.remove(&mi).is_none() {
            let mut fold = StickyScroll::new();
            // Reasoning that is still growing is followed like an answer;
            // finished reasoning opens at its start, and the transcript
            // stays where it is.
            if !(self.thinking() && mi + 1 == self.entries.len()) {
                fold.hold();
                self.scroll.hold();
            }
            self.open_reasoning.insert(mi, fold);
        }
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        self.send_text(text, window, cx);
    }

    fn send_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.trim().to_string();
        if text.is_empty() || self.busy() {
            return;
        }
        if self.cfg.model.trim().is_empty() {
            self.show_settings = true;
            self.error = Some(tr!("ai.choose_model").into());
            cx.notify();
            return;
        }
        self.input.update(cx, |s, cx| s.set_value("", window, cx));
        self.show_history = false;
        self.auto_steps = 0;
        self.notice = None;
        self.ensure_info(window, cx);
        self.entries.push(Entry::User { text });
        self.scroll.to_bottom();
        self.persist();
        self.start_stream(window, cx);
    }

    /// Ask the model for the next answer over the whole transcript.
    fn start_stream(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = &self.entries;
        let wire = self
            .app
            .read_with(cx, |a, _| {
                ai::wire(a.active_conn.as_ref().map(|c| c.db_type), &a.schemas, entries)
            })
            .unwrap_or_else(|_| ai::wire(None, &[], entries));
        self.entries.push(Entry::Assistant { text: String::new(), stats: None, reasoning: None });

        self.send_id += 1;
        let id = self.send_id;
        self.streaming = true;
        self.asked = Instant::now();
        self.start_clock(cx);
        self.error = None;
        cx.notify();

        let model = self.cfg.model.clone();
        let mut rx = ai::stream_chat(self.cfg.clone(), wire);
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            while let Some(ev) = rx.recv().await {
                let finished = matches!(ev, AiEvent::Done | AiEvent::Error(_));
                let alive = cx
                    .update(|window, cx| {
                        this.update(cx, |v, cx| {
                            if v.send_id != id {
                                return false;
                            }
                            match ev {
                                AiEvent::Delta(s) => {
                                    if let Some(Entry::Assistant { text, .. }) = v.entries.last_mut() {
                                        text.push_str(&s);
                                    }
                                }
                                AiEvent::Reasoning(s) => {
                                    let sent = v.asked;
                                    if let Some(Entry::Assistant { reasoning, .. }) = v.entries.last_mut() {
                                        Reasoning::push(reasoning, &s, sent);
                                    }
                                }
                                AiEvent::Usage(mut s) => {
                                    // The model's name may have arrived meanwhile (`ensure_info`).
                                    if v.cfg.model == model {
                                        s.model = v.cfg.model_label().to_string();
                                    }
                                    if let Some(Entry::Assistant { stats, .. }) = v.entries.last_mut() {
                                        *stats = Some(s);
                                    }
                                }
                                AiEvent::Done => v.finish_answer(window, cx),
                                AiEvent::Error(e) => {
                                    v.streaming = false;
                                    v.error = Some(e);
                                    v.drop_empty_answer();
                                    v.persist();
                                }
                            }
                            cx.notify();
                            true
                        })
                        .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if finished || !alive {
                    break;
                }
            }
        }));
    }

    /// Answer complete: save, and in Auto mode run its statements.
    fn finish_answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.streaming = false;
        self.persist();
        self.show_blocks(window, cx);
        if self.cfg.mode != AiMode::Auto {
            return;
        }
        // Run up to the first statement that needs a human (`ai::plan_auto`).
        let plan = ai::plan_auto(&self.entries, self.auto_steps);
        if let Some(hold) = plan.hold {
            self.notice = Some(match hold {
                AutoHold::StepLimit => tr!("ai.auto_paused", n = ai::MAX_AUTO_STEPS).to_string(),
                AutoHold::Destructive => tr!("ai.destructive").to_string(),
                AutoHold::Repeat => tr!("ai.repeat_pause").to_string(),
            });
        }
        if plan.run.is_empty() {
            return;
        }
        self.auto_steps += 1;
        self.execute(plan.run, true, window, cx);
    }

    /// Run `sqls` in order on the active connection, appending one `Exec`
    /// entry each; stops at the first error. `continue_after` hands the
    /// outcomes back to the model (Auto mode).
    fn execute(
        &mut self,
        sqls: Vec<String>,
        continue_after: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.app.read_with(cx, |a, _| a.session.clone()).ok().flatten();
        let Some(session) = session else {
            self.error = Some(tr!("ai.connect_first").into());
            cx.notify();
            return;
        };
        self.send_id += 1;
        let id = self.send_id;
        self.running = true;
        self.error = None;
        cx.notify();
        let cancel = CancelToken::new();
        self.exec_cancel = Some(cancel.clone());
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            let (mut ddl, mut writes) = (false, false);
            for sql in sqls {
                let res = match session.execute(sql.clone(), RESULT_LIMIT, cancel.clone()).await {
                    Ok(r) => r,
                    Err(_) => return,
                };
                let (ok, outcome) = ai::describe_outcome(&res);
                ddl |= ok && is_ddl(&sql);
                writes |= ok && !crate::core::model::is_select_like(&sql);
                let keep_going = this
                    .update(cx, |v, cx| {
                        if v.send_id != id {
                            return false;
                        }
                        v.entries.push(Entry::Exec { sql, ok, outcome });
                        cx.notify();
                        ok
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
            let _ = cx.update(|window, cx| {
                let _ = this.update(cx, |v, cx| {
                    if v.send_id != id {
                        return;
                    }
                    v.running = false;
                    v.persist();
                    if ddl || writes {
                        let _ = v.app.update(cx, |a, cx| a.data_changed(ddl, cx));
                    }
                    if continue_after {
                        v.start_stream(window, cx);
                    }
                    cx.notify();
                });
            });
        }));
    }

    /// Manual Run on a code block. In Auto mode the model also sees the
    /// outcome and continues (this is how a paused round resumes).
    fn run_block(&mut self, sql: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.notice = None;
        let cont = self.cfg.mode == AiMode::Auto;
        if cont {
            self.auto_steps = 0;
        }
        self.execute(vec![sql], cont, window, cx);
    }

    /// Retry: drop everything after the last user message (the answer and
    /// any statements it ran) and ask the model again. Statements already
    /// executed against the database are *not* undone.
    fn regenerate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(last_user) = self
            .entries
            .iter()
            .rposition(|e| matches!(e, Entry::User { .. }))
        else {
            return;
        };
        self.entries.truncate(last_user + 1);
        self.scroll.to_bottom();
        self.reset_blocks();
        self.auto_steps = 0;
        self.notice = None;
        self.error = None;
        self.persist();
        self.start_stream(window, cx);
    }

    /// Put the last user message back into the input for editing; the
    /// turn it started is removed.
    fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(ix) = self
            .entries
            .iter()
            .rposition(|e| matches!(e, Entry::User { .. }))
        else {
            return;
        };
        if let Entry::User { text } = self.entries[ix].clone() {
            self.entries.truncate(ix);
            self.reset_blocks();
            self.persist();
            self.input.update(cx, |s, cx| s.set_value(text, window, cx));
            cx.notify();
        }
    }

    fn open_sql(&mut self, sql: String, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |a, cx| a.open_query_tab_seeded(sql, window, cx));
    }

    // ---------------- charts and tabs ----------------

    /// The transcript was replaced or truncated: forget what is keyed by
    /// entry index.
    fn reset_blocks(&mut self) {
        self.open_reasoning.clear();
        self.charts.clear();
        self.chart_gen += 1;
    }

    /// The answer just finished: build its read-only charts and open the
    /// tabs it asked for.
    fn show_blocks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mi) = self.entries.len().checked_sub(1) else { return };
        let Some(Entry::Assistant { text, .. }) = self.entries.last() else { return };
        let mut missing = Vec::new();
        for (si, block) in ai::blocks(text).into_iter().enumerate() {
            match block {
                Block::Chart { req, sql } if ai::is_read_only(&sql) => {
                    self.load_chart(mi, si, req, sql, window, cx)
                }
                Block::Open(targets) => {
                    for t in targets {
                        if !self.open_target(&t, window, cx) {
                            missing.push(target_name(&t));
                        }
                    }
                }
                _ => {}
            }
        }
        if !missing.is_empty() {
            self.notice = Some(tr!("ai.open_missing", name = missing.join(", ")).to_string());
        }
    }

    /// Run a chart block's query and draw it into slot (`mi`, `si`).
    fn load_chart(
        &mut self,
        mi: usize,
        si: usize,
        req: ChartRequest,
        sql: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.app.read_with(cx, |a, _| a.session.clone()).ok().flatten();
        let Some(session) = session else {
            self.charts.insert((mi, si), ChartSlot::Failed(tr!("ai.connect_first").into()));
            cx.notify();
            return;
        };
        self.charts.insert((mi, si), ChartSlot::Loading);
        let generation = self.chart_gen;
        cx.notify();
        let rx = session.execute(sql, RESULT_LIMIT, CancelToken::new());
        cx.spawn_in(window, async move |this, cx| {
            let res = rx.await;
            let _ = this.update(cx, |v, cx| {
                if v.chart_gen != generation {
                    return;
                }
                let slot = match res {
                    Ok(Ok(page)) if page.rows.is_empty() => ChartSlot::Failed(tr!("chart.nothing").into()),
                    // One text cell: a server (or demo mode) notice — show it.
                    Ok(Ok(page)) if page.rows.len() == 1 && page.columns.len() == 1 => {
                        ChartSlot::Failed(page.rows[0][0].display())
                    }
                    Ok(Ok(page)) => {
                        let built = req.resolve(&page.columns, &page.rows).map(|spec| {
                            let data = chart::build(&spec, &page.columns, &page.rows, &tr!("chart.other"));
                            (spec, data)
                        });
                        match built {
                            Some((spec, data)) if !data.is_empty() => ChartSlot::Ready {
                                spec,
                                data: Rc::new(data),
                                key: generation * 1000 + (mi * 50 + si) as u64,
                            },
                            _ => ChartSlot::Failed(tr!("chart.no_numbers").into()),
                        }
                    }
                    Ok(Err(e)) => ChartSlot::Failed(e.message().to_string()),
                    Err(_) => ChartSlot::Failed(tr!("ai.cancelled").into()),
                };
                v.charts.insert((mi, si), slot);
                cx.notify();
            });
        })
        .detach();
    }

    fn open_target(&mut self, t: &OpenTarget, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.app.update(cx, |a, cx| a.open_ai_target(t, window, cx)).unwrap_or(false)
    }

    fn open_chart_tab(&mut self, sql: String, req: ChartRequest, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |a, cx| a.open_chart_tab(sql, req, window, cx));
    }
}

/// How an ```` ```open ```` line reads on its chip / in "not found".
fn target_name(t: &OpenTarget) -> String {
    match t {
        OpenTarget::Table { schema: Some(s), name } => format!("{s}.{name}"),
        OpenTarget::Table { schema: None, name } => name.clone(),
        OpenTarget::Diagram { schema } => format!(
            "{} · {}",
            schema.as_deref().unwrap_or("…"),
            tr!("app.tab_diagram")
        ),
    }
}

impl AiChatView {
    /// The context ring; its popover holds the token details.
    fn render_context(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let last = ai::last_stats(&self.entries);
        let limit = self.cfg.info.as_ref().and_then(|i| i.context);
        let rows = context_rows(last, limit, ai::total_stats(&self.entries).as_ref());
        let used = last.and_then(|s| s.context());
        let percent = used.zip(limit).map(|(n, l)| usage_percent(n, l));
        // Without a known window the plain count says more than an empty ring.
        let label = percent.map(|n| format!("{n}%")).or(used.map(count));
        Popover::new("ai-context")
            .anchor(Anchor::TopRight)
            .trigger(
                Button::new("ai-context-btn").ghost().tooltip(tr!("ai.ctx")).child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(
                            ProgressCircle::new("ai-context-ring")
                                .size_4()
                                .value(percent.unwrap_or(0).min(100) as f32),
                        )
                        .children(label.map(|l| {
                            div().text_size(theme::scaled(theme::TEXT_SM)).text_color(p.muted_fg).child(l)
                        })),
                ),
            )
            .on_open_change(cx.listener(|this, open: &bool, window, cx| {
                if *open {
                    this.ensure_info(window, cx);
                }
            }))
            .content(move |_, _, _| {
                h_flex().w(px(400.)).flex_wrap().items_start().children(rows.iter().map(|(label, value)| {
                    v_flex()
                        .w(gpui::relative(0.5))
                        .p(theme::scaled(theme::SPACE_SM))
                        .child(
                            div()
                                .text_size(theme::scaled(theme::TEXT_SM))
                                .text_color(p.muted_fg)
                                .child(label.clone()),
                        )
                        .child(
                            div()
                                .text_size(theme::scaled(theme::TEXT_LG))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(value.clone()),
                        )
                }))
            })
    }

    /// Under the input: "provider / model" (opens the settings) and the
    /// reasoning effort.
    fn render_model_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let provider = self.settings.active();
        let efforts = provider.filter(|p| !p.model.is_empty()).map(|p| p.efforts()).unwrap_or_default();
        let model = if self.cfg.model.is_empty() {
            tr!("ai.choose_model")
        } else {
            self.cfg.model_label().to_string().into()
        };
        let effort = (!efforts.is_empty()).then(|| {
            let current = self.cfg.effort.clone();
            let view = cx.entity().downgrade();
            Button::new("ai-effort")
                .ghost()
                .label(effort_label(&current))
                .dropdown_caret(true)
                .tooltip(tr!("ai.effort"))
                .dropdown_menu_with_anchor(Anchor::BottomRight, move |mut menu, _, _| {
                    for e in std::iter::once(String::new()).chain(efforts.iter().cloned()) {
                        let view = view.clone();
                        menu = menu.item(PopupMenuItem::new(effort_label(&e)).checked(e == current).on_click(
                            move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| this.set_effort(e.clone(), cx));
                            },
                        ));
                    }
                    menu
                })
        });
        h_flex()
            .items_center()
            .gap_1()
            .child(
                h_flex()
                    .id("ai-model")
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .px_1()
                    .cursor_pointer()
                    .text_size(theme::scaled(theme::TEXT_MD))
                    .children(provider.map(|prov| {
                        div().flex_none().text_color(p.muted_fg).child(format!("{} /", prov.name))
                    }))
                    .child(div().min_w_0().truncate().child(model))
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_settings(window, cx))),
            )
            .children(effort)
    }
}

impl Render for AiChatView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let connected = self
            .app
            .read_with(cx, |a, _| a.active_conn.is_some())
            .unwrap_or(false);
        let busy = self.busy();
        let auto = self.cfg.mode == AiMode::Auto;

        let icon_btn = |id: &'static str, icon: IconName, tip: SharedString| {
            Button::new(id).ghost().icon(Icon::new(icon)).tooltip(tip)
        };
        let mode_btn = |id: &'static str, label: SharedString, on: bool| {
            let b = Button::new(id).label(label);
            if on { b.primary() } else { b.ghost() }
        };

        let header = h_flex()
            .h(theme::scaled(theme::TOOLBAR_H))
            .flex_none()
            .items_center()
            .gap_1()
            .px_2()
            .border_b_1()
            .border_color(p.toolbar_border)
            .bg(p.toolbar)
            .child(Icon::new(IconName::Bot).size_4().text_color(p.primary))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(theme::scaled(theme::TEXT_MD))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!("ai.title")),
            )
            .child(self.render_context(cx))
            .child(icon_btn("ai-history", IconName::Inbox, tr!("ai.history")).on_click(cx.listener(
                |this, _, _, cx| {
                    this.show_history = !this.show_history;
                    if this.show_history {
                        // Pick up conversations saved by `--ai` meanwhile.
                        this.history = ai::load_history();
                    }
                    cx.notify();
                },
            )))
            .child(icon_btn("ai-new", IconName::Plus, tr!("ai.new_chat")).on_click(
                cx.listener(|this, _, _, cx| this.new_chat(cx)),
            ))
            .child(icon_btn("ai-settings", IconName::Settings, tr!("ai.model_settings")).on_click(
                cx.listener(|this, _, window, cx| this.toggle_settings(window, cx)),
            ));

        let settings = self.show_settings.then(|| self.render_settings(cx));

        let body = if self.show_history {
            self.render_history(cx)
        } else {
            self.scroll.sync();
            for fold in self.open_reasoning.values_mut() {
                fold.sync();
            }
            self.render_transcript(connected, busy, cx)
        };

        let composer = v_flex()
            .flex_none()
            .gap_1()
            .p_2()
            .border_t_1()
            .border_color(p.border)
            .when_some(self.notice.clone(), |this, n| {
                this.child(
                    div()
                        .text_size(theme::scaled(theme::TEXT_SM))
                        .text_color(p.muted_fg)
                        .child(n),
                )
            })
            .when_some(self.error.clone(), |this, e| {
                this.child(
                    div()
                        .text_size(theme::scaled(theme::TEXT_SM))
                        .text_color(p.conn_err)
                        .child(e),
                )
            })
            .child(Textarea::new(&self.input))
            .child(self.render_model_row(cx))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
            .child(
                h_flex()
                    .gap(theme::scaled(theme::SPACE_2XS))
                    .p(theme::scaled(theme::SPACE_2XS))
                    .rounded(px(theme::RADIUS_SM))
                    .bg(p.background)
                    .child(
                        mode_btn("ai-manual", tr!("ai.manual"), !auto)
                            .tooltip(tr!("ai.manual_tip"))
                            .on_click(cx.listener(|this, _, _, cx| this.set_mode(AiMode::Manual, cx))),
                    )
                    .child(
                        mode_btn("ai-auto", tr!("ai.auto"), auto)
                            .tooltip(tr!("ai.auto_tip"))
                            .on_click(cx.listener(|this, _, _, cx| this.set_mode(AiMode::Auto, cx))),
                    ),
            )
                    .child(
                        div()
                            .flex_1()
                            .text_size(theme::scaled(theme::TEXT_XS))
                            .text_color(p.muted_fg)
                            .child(if self.running {
                                tr!("ai.running_sql")
                            } else if self.streaming {
                                tr!("ai.answering")
                            } else {
                                SharedString::default()
                            }),
                    )
                    .child(if busy {
                        Button::new("ai-stop")
                            .outline()
                            .icon(Icon::new(IconName::CircleX))
                            .label(tr!("ai.stop"))
                            .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
                    } else {
                        Button::new("ai-send")
                            .primary()
                            .icon(Icon::new(IconName::ArrowUp))
                            .label(tr!("ai.send"))
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
                    }),
            );

        v_flex()
            .id("ai-panel")
            .size_full()
            .bg(p.card)
            .text_color(p.foreground)
            .child(header)
            .children(settings)
            .child(body)
            .child(composer)
    }
}

impl AiChatView {
    /// A ```` ```chart ```` block: the chart (or its state), its query and
    /// Copy / Open in tab / Build chart.
    #[allow(clippy::too_many_arguments)]
    fn render_chart_block(
        &self,
        mi: usize,
        si: usize,
        req: ChartRequest,
        sql: String,
        connected: bool,
        pending: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let p = theme::palette(cx);
        let slot = self.charts.get(&(mi, si));
        let kind = match slot {
            Some(ChartSlot::Ready { spec, .. }) => Some(spec.kind),
            _ => req.kind,
        };
        let title: SharedString = req.title.clone().map(Into::into).unwrap_or_else(|| tr!("chart.title"));
        let note = |s: SharedString, color: Hsla| {
            div()
                .px_2()
                .py(theme::scaled(theme::SPACE_SM))
                .text_size(theme::scaled(theme::TEXT_MD))
                .text_color(color)
                .child(s)
        };
        let body = match slot {
            Some(ChartSlot::Ready { spec, data, key }) => {
                let chart = crate::ui::chart::chart_element(data, spec, *key, cx);
                let legend = (!spec.kind.single_series() && data.series.len() > 1)
                    .then(|| div().px_2().child(crate::ui::chart::legend(data, cx)));
                v_flex()
                    .child(div().h(px(220.)).w_full().child(chart))
                    .children(legend)
                    .into_any_element()
            }
            Some(ChartSlot::Loading) => note(tr!("ai.chart_loading"), p.muted_fg).into_any_element(),
            Some(ChartSlot::Failed(e)) => note(e.clone().into(), p.conn_err).into_any_element(),
            None if pending => note(tr!("ai.chart_loading"), p.muted_fg).into_any_element(),
            None => note(tr!("ai.chart_hint"), p.muted_fg).into_any_element(),
        };
        let (copy_sql, tab_sql, build_sql) = (sql.clone(), sql.clone(), sql.clone());
        let (tab_req, build_req) = (req.clone(), req);
        let ready = matches!(slot, Some(ChartSlot::Ready { .. }));
        let loading = matches!(slot, Some(ChartSlot::Loading)) || pending;
        v_flex()
            .rounded(px(theme::RADIUS_XS))
            .border_1()
            .border_color(p.border)
            .bg(p.background)
            .child(
                h_flex()
                    .gap_2()
                    .px_2()
                    .pt_1()
                    .items_center()
                    .child(
                        gpui::svg()
                            .path(crate::ui::chart::kind_icon(kind.unwrap_or(chart::ChartKind::Bar)))
                            .size_4()
                            .flex_none()
                            .text_color(p.primary),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(theme::scaled(theme::TEXT_LG))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    ),
            )
            .child(body)
            .child(
                div()
                    .px_2()
                    .font_family(theme::MONO_FONT)
                    .text_size(theme::scaled(theme::TEXT_SM))
                    .text_color(p.muted_fg)
                    .child(clip_lines(&sql, 3)),
            )
            .child(
                h_flex()
                    .gap_1()
                    .px_1()
                    .py_1()
                    .justify_end()
                    .child(
                        Button::new(SharedString::from(format!("ai-chart-copy-{mi}-{si}")))
                            .ghost()
                            .icon(Icon::new(IconName::Copy))
                            .tooltip(tr!("ai.copy"))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_sql.clone()))
                            }),
                    )
                    .child(
                        Button::new(SharedString::from(format!("ai-chart-tab-{mi}-{si}")))
                            .outline()
                            .icon(Icon::new(IconName::ExternalLink))
                            .label(tr!("ai.open_tab"))
                            .disabled(!connected || pending)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_chart_tab(tab_sql.clone(), tab_req.clone(), window, cx)
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("ai-chart-build-{mi}-{si}")))
                            .primary()
                            .label(if ready { tr!("ai.chart_rebuild") } else { tr!("ai.chart_build") })
                            .disabled(!connected || loading)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.load_chart(mi, si, build_req.clone(), build_sql.clone(), window, cx)
                            })),
                    ),
            )
            .into_any_element()
    }

    /// An ```` ```open ```` block: one chip per tab (click reopens it).
    fn render_open_block(
        &self,
        mi: usize,
        si: usize,
        targets: Vec<OpenTarget>,
        connected: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let p = theme::palette(cx);
        let mut row = h_flex().flex_wrap().gap_1().items_center().child(
            div()
                .text_size(theme::scaled(theme::TEXT_XS))
                .text_color(p.muted_fg)
                .child(tr!("ai.opened")),
        );
        for (ti, t) in targets.into_iter().enumerate() {
            let icon = match t {
                OpenTarget::Table { .. } => "icons/table.svg",
                OpenTarget::Diagram { .. } => "icons/schema.svg",
            };
            row = row.child(
                Button::new(SharedString::from(format!("ai-open-tab-{mi}-{si}-{ti}")))
                    .small()
                    .outline()
                    .child(gpui::svg().path(icon).size_4().flex_none().text_color(p.primary))
                    .label(target_name(&t))
                    .disabled(!connected)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if !this.open_target(&t, window, cx) {
                            this.notice = Some(tr!("ai.open_missing", name = target_name(&t)).to_string());
                            cx.notify();
                        }
                    })),
            );
        }
        row.into_any_element()
    }

    fn render_settings(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = theme::palette(cx);
        let label = |s: SharedString| {
            div()
                .text_size(theme::scaled(theme::TEXT_XS))
                .text_color(p.muted_fg)
                .child(s)
        };
        // Provider chips: one per configured endpoint, plus "Add".
        let active_id = self.settings.active().map(|p| p.id.clone());
        let mut providers = h_flex().flex_wrap().gap_1();
        for (i, prov) in self.settings.providers.iter().enumerate() {
            let id = prov.id.clone();
            let b = Button::new(("ai-provider", i)).small().label(prov.name.clone());
            let b = if active_id.as_deref() == Some(prov.id.as_str()) { b.primary() } else { b.outline() };
            providers = providers.child(b.on_click(cx.listener(move |this, _, window, cx| {
                this.select_provider(id.clone(), window, cx)
            })));
        }
        providers = providers.child(
            Button::new("ai-provider-add")
                .small()
                .ghost()
                .icon(Icon::new(IconName::Plus))
                .label(tr!("ai.add"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.adding = !this.adding || this.settings.providers.is_empty();
                    cx.notify();
                })),
        );

        let presets = self.adding.then(|| {
            let mut row = h_flex().flex_wrap().gap_1();
            for (i, pr) in PRESETS.iter().enumerate() {
                row = row.child(
                    Button::new(("ai-preset", i))
                        .small()
                        .outline()
                        .label(pr.name)
                        .tooltip(if pr.base_url.is_empty() { tr!("ai.custom_tip") } else { SharedString::from(pr.base_url) })
                        .on_click(cx.listener(move |this, _, window, cx| this.add_provider(i, window, cx))),
                );
            }
            v_flex().gap_1().child(label(tr!("ai.add_provider"))).child(row)
        });

        let head = v_flex()
            .flex_none()
            .gap_1()
            .p_2()
            .border_b_1()
            .border_color(p.border)
            .child(label(tr!("ai.provider")))
            .child(providers)
            .children(presets);
        if self.settings.providers.is_empty() {
            return head.into_any_element();
        }

        // Model: the server's list (searchable) once loaded, else the id.
        let loaded = !self.models.is_empty();
        let current = self.model.read(cx).value().trim().to_string();
        let model_field = if loaded {
            Select::new(&self.model_select)
                .placeholder(if current.is_empty() { tr!("ai.pick_model") } else { current.clone().into() })
                .search_placeholder(tr!("ai.search_models", n = self.models.len()))
                .menu_max_h(px(360.))
                .into_any_element()
        } else {
            Input::new(&self.model).into_any_element()
        };
        let reload = Button::new("ai-models")
            .ghost()
            .icon(Icon::new(if self.models_loading { IconName::LoaderCircle } else { IconName::Redo2 }))
            .tooltip(tr!("ai.reload_models"))
            .disabled(self.models_loading)
            .on_click(cx.listener(|this, _, window, cx| this.fetch_models(false, window, cx)));

        let advanced = self.show_advanced.then(|| {
            v_flex()
                .gap_1()
                .pl_2()
                .border_l_1()
                .border_color(p.border)
                .child(label(tr!("common.name")))
                .child(Input::new(&self.name))
                .child(label(tr!("ai.server")))
                .child(Input::new(&self.base_url))
                .when(loaded, |t| t.child(label(tr!("ai.model_id"))).child(Input::new(&self.model)))
        });

        head.child(label(tr!("ai.api_key")))
            .child(Input::new(&self.api_key).mask_toggle())
            .child(label(tr!("ai.model")))
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(div().flex_1().min_w_0().child(model_field))
                    .child(reload),
            )
            .child(
                h_flex().child(
                    Button::new("ai-advanced")
                        .ghost()
                        .icon(Icon::new(if self.show_advanced { IconName::ChevronDown } else { IconName::ChevronRight }))
                        .label(tr!("ai.advanced"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_advanced = !this.show_advanced;
                            cx.notify();
                        })),
                ),
            )
            .children(advanced)
            .child(
                h_flex()
                    .justify_between()
                    .pt_1()
                    .child(
                        Button::new("ai-provider-remove")
                            .ghost()
                            .icon(Icon::empty().path("icons/trash.svg"))
                            .label(tr!("ai.remove"))
                            .tooltip(tr!("ai.remove_tip"))
                            .on_click(cx.listener(|this, _, window, cx| this.remove_provider(window, cx))),
                    )
                    .child(
                        Button::new("ai-save")
                            .primary()
                            .label(tr!("ai.save"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_settings(cx);
                                this.ensure_models(window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_history(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = theme::palette(cx);
        let mut list = v_flex().gap_1().p_2();
        if self.history.is_empty() {
            list = list.child(
                div()
                    .text_size(theme::scaled(theme::TEXT_SM))
                    .text_color(p.muted_fg)
                    .child(tr!("ai.no_history")),
            );
        }
        for (i, c) in self.history.iter().enumerate() {
            let (open_id, del_id) = (c.id.clone(), c.id.clone());
            let when = chrono::DateTime::from_timestamp_millis(c.updated as i64)
                .map(|d| d.with_timezone(&chrono::Local).format("%d.%m %H:%M").to_string())
                .unwrap_or_default();
            let current = c.id == self.conv_id;
            list = list.child(
                h_flex()
                    .id(("ai-conv", i))
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(theme::scaled(theme::SPACE_SM))
                    .rounded(px(theme::RADIUS_XS))
                    .cursor_pointer()
                    .when(current, |d| d.bg(p.accent))
                    .hover(move |s| s.bg(p.tree_hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_conv(open_id.clone(), cx)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_size(theme::scaled(theme::TEXT_MD))
                                    .child(c.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(theme::scaled(theme::TEXT_XS))
                                    .text_color(p.muted_fg)
                                    .child(format!("{when} · {}", tr!("ai.messages", n = c.entries.len()))),
                            ),
                    )
                    .child(
                        Button::new(("ai-conv-del", i))
                            .ghost()
                            .icon(Icon::empty().path("icons/trash.svg"))
                            .tooltip(tr!("ai.delete"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.delete_conv(del_id.clone(), cx)
                            })),
                    ),
            );
        }
        div()
            .id("ai-history-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(list)
            .into_any_element()
    }

    /// The fold above an answer: "thinking… 12 s" while the model has not
    /// started the text, "Reasoning · 45 s" after. Opens only when there is
    /// reasoning to read.
    fn render_reasoning(
        &self,
        mi: usize,
        reasoning: Option<&Reasoning>,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let p = theme::palette(cx);
        let label = if self.thinking() && mi + 1 == self.entries.len() {
            thinking_label(self.asked.elapsed())
        } else {
            format!("{} · {}", tr!("ai.reasoning"), seconds(reasoning?.ms))
        };
        let Some(r) = reasoning else {
            return Some(
                div()
                    .text_size(theme::scaled(theme::TEXT_CHAT))
                    .text_color(p.muted_fg)
                    .child(label)
                    .into_any_element(),
            );
        };
        let fold = self.open_reasoning.get(&mi);
        let open = fold.is_some();
        Some(
            v_flex()
                .gap_1()
                .min_w_0()
                .child(
                    h_flex().child(
                        Button::new(SharedString::from(format!("ai-reasoning-{mi}")))
                            .ghost()
                            .icon(Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }))
                            .label(label)
                            .text_color(p.muted_fg)
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_reasoning(mi, cx))),
                    ),
                )
                .when_some(fold, |this, fold| {
                    this.child(
                        div()
                            .relative()
                            .w_full()
                            .min_w_0()
                            .ml_3()
                            .border_l_1()
                            .border_color(p.border)
                            .child(
                                div()
                                    .id(SharedString::from(format!("ai-reasoning-scroll-{mi}")))
                                    .max_h(px(REASONING_MAX_H))
                                    .overflow_y_scroll()
                                    .track_scroll(&fold.handle)
                                    .pl_3()
                                    // Room for the scrollbar.
                                    .pr_3()
                                    .text_size(theme::scaled(theme::TEXT_CHAT_CODE))
                                    .child(
                                        // The text view keeps the theme's color unless told.
                                        prose(
                                            format!("ai-reasoning-text-{}-{mi}", self.conv_id).into(),
                                            r.text.trim().to_string(),
                                        )
                                        .text_color(p.muted_fg),
                                    ),
                            )
                            // Overlay scrollbar, pinned (absolute-overlay gotcha).
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full()
                                    .child(Scrollbar::vertical(&fold.handle)),
                            ),
                    )
                })
                .into_any_element(),
        )
    }

    fn render_transcript(&self, connected: bool, busy: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = theme::palette(cx);
        let mono_block = |text: String, color: Hsla| {
            div()
                .p_2()
                .font_family(theme::MONO_FONT)
                .text_size(theme::scaled(theme::TEXT_CHAT_CODE))
                .text_color(color)
                .child(text)
        };

        // The right padding keeps buttons clear of the scrollbar.
        let mut list = v_flex().gap_3().p_2().pr_5();
        // An empty chat stays empty; only a missing connection is explained.
        if self.entries.is_empty() && !connected {
            list = list.child(
                div()
                    .text_size(theme::scaled(theme::TEXT_CHAT))
                    .text_color(p.muted_fg)
                    .child(tr!("ai.connect_hint")),
            );
        }
        let last_ix = self.entries.len().saturating_sub(1);
        for (mi, e) in self.entries.iter().enumerate() {
            match e {
                Entry::User { text } => {
                    list = list.child(
                        div().pl_6().child(
                            div()
                                .p_2()
                                .rounded(px(theme::RADIUS_SM))
                                .bg(p.accent)
                                .text_size(theme::scaled(theme::TEXT_CHAT))
                                .child(text.clone()),
                        ),
                    );
                }
                Entry::Assistant { text, stats, reasoning } => {
                    let mut body = v_flex()
                        .gap_1()
                        .min_w_0()
                        .p_2()
                        .children(self.render_reasoning(mi, reasoning.as_ref(), cx));
                    if text.is_empty() && reasoning.is_none() && self.streaming && mi == last_ix {
                        body = body.child(badge::badge(Status::Running, tr!("ai.thinking"), cx));
                    }
                    let pending = self.streaming && mi == last_ix;
                    for (si, block) in ai::blocks(text).into_iter().enumerate() {
                        let seg = match block {
                            Block::Text(seg) => {
                                body = body.child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .text_size(theme::scaled(theme::TEXT_CHAT))
                                        .child(prose(format!("ai-text-{}-{mi}-{si}", self.conv_id).into(), seg)),
                                );
                                continue;
                            }
                            Block::Chart { req, sql } => {
                                body = body.child(self.render_chart_block(mi, si, req, sql, connected, pending, cx));
                                continue;
                            }
                            Block::Open(targets) => {
                                body = body.child(self.render_open_block(mi, si, targets, connected, cx));
                                continue;
                            }
                            Block::Code(seg) => seg,
                        };
                        let (a, b, c) = (seg.clone(), seg.clone(), seg.clone());
                        let danger = ai::needs_confirmation(&seg);
                        body = body.child(
                            v_flex()
                                .rounded(px(theme::RADIUS_XS))
                                .border_1()
                                .border_color(if danger { p.destructive } else { p.border })
                                .bg(p.background)
                                .child(mono_block(seg, p.foreground))
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .px_1()
                                        .pb_1()
                                        .items_center()
                                        .justify_end()
                                        // Writes the AI wants to run wait for a
                                        // deliberate click (red Run button).
                                        .when(danger, |row| {
                                            row.child(badge::badge(Status::Warning, tr!("ai.needs_confirm"), cx).ml_1())
                                                .child(div().flex_1())
                                        })
                                        .child(
                                            Button::new(SharedString::from(format!("ai-copy-{mi}-{si}")))
                                                .ghost()
                                                .icon(Icon::new(IconName::Copy))
                                                .tooltip(tr!("ai.copy"))
                                                .on_click(move |_, _, cx| {
                                                    cx.write_to_clipboard(ClipboardItem::new_string(a.clone()))
                                                }),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!("ai-open-{mi}-{si}")))
                                                .outline()
                                                .label(tr!("ai.open_sql"))
                                                .disabled(!connected)
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.open_sql(b.clone(), window, cx)
                                                })),
                                        )
                                        .child({
                                            let run = Button::new(SharedString::from(format!("ai-run-{mi}-{si}")))
                                                .label(tr!("common.run"))
                                                .disabled(!connected || busy)
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.run_block(c.clone(), window, cx)
                                                }));
                                            if danger { run.danger() } else { run.primary() }
                                        }),
                                ),
                        );
                    }
                    if let Some(s) = stats {
                        body = body.child(
                            div()
                                .text_size(theme::scaled(theme::TEXT_SM))
                                .text_color(p.muted_fg)
                                .child(stats_line(s)),
                        );
                    }
                    list = list.child(body);
                }
                Entry::Exec { sql, ok, outcome } => {
                    let color = if *ok { p.conn_ok } else { p.conn_err };
                    list = list.child(
                        v_flex()
                            .rounded(px(theme::RADIUS_XS))
                            .border_1()
                            .border_color(color.opacity(0.5))
                            .bg(p.background)
                            .child(
                                h_flex().px_1().pt_1().child(badge::badge(
                                    if *ok { Status::Success } else { Status::Failed },
                                    if *ok { tr!("ai.executed") } else { tr!("ai.failed") },
                                    cx,
                                )),
                            )
                            .child(mono_block(clip_lines(sql, 4), p.muted_fg))
                            .child(mono_block(clip_lines(outcome, 10), if *ok { p.foreground } else { p.conn_err })),
                    );
                }
            }
        }

        // Retry / edit row under the finished turn.
        if !busy && self.entries.iter().any(|e| matches!(e, Entry::User { .. })) {
            list = list.child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new("ai-regenerate")
                            .ghost()
                            .icon(Icon::new(IconName::Redo2))
                            .label(tr!("ai.retry"))
                            .tooltip(tr!("ai.retry_tip"))
                            .on_click(cx.listener(|this, _, window, cx| this.regenerate(window, cx))),
                    )
                    .child(
                        Button::new("ai-edit-last")
                            .ghost()
                            .label(tr!("ai.edit"))
                            .tooltip(tr!("ai.edit_tip"))
                            .on_click(cx.listener(|this, _, window, cx| this.edit_last(window, cx))),
                    ),
            );
        }

        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("ai-transcript")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll.handle)
                    .child(list),
            )
            .when(self.scroll.is_away(), |this| {
                this.child(
                    h_flex()
                        .absolute()
                        .left_0()
                        .bottom(theme::scaled(theme::SPACE_MD))
                        .w_full()
                        .justify_center()
                        .child(
                            // Opaque: it floats over the text.
                            div().occlude().rounded(px(theme::RADIUS_SM)).border_1().border_color(p.border).bg(p.card).child(
                                Button::new("ai-to-latest")
                                    .ghost()
                                    .icon(Icon::new(IconName::ArrowDown))
                                    .label(tr!("ai.to_latest"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.scroll.to_bottom();
                                        cx.notify();
                                    })),
                            ),
                        ),
                )
            })
            // Overlay scrollbar, pinned (absolute-overlay gotcha).
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(Scrollbar::vertical(&self.scroll.handle).mode(ScrollbarMode::Always)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext};
    use gpui_component::Root;

    struct Probe(&'static str);

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(prose("prose".into(), self.0.into()))
        }
    }

    /// Draws `text` at the window's origin and clicks its first characters.
    fn click_start(text: &'static str, cx: &mut TestAppContext) -> Option<String> {
        cx.update(gpui_component::init);
        let window = cx.add_window(|window, cx| {
            let view = cx.new(|_| Probe(text));
            Root::new(view, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        cx.simulate_click(point(px(10.), px(10.)), Modifiers::default());
        cx.run_until_parked();
        cx.opened_url()
    }

    #[gpui::test]
    fn prose_renders_markdown_links(cx: &mut TestAppContext) {
        let text = "[documentation](https://example.com)\n\n## Title\n\n- **bold** `code`\n\n\
                    | a | b |\n|---|---|\n| 1 | 2 |\n\n![x](https://example.com/x.png)";
        assert_eq!(click_start(text, cx).as_deref(), Some("https://example.com"));
    }

    #[gpui::test]
    fn prose_does_not_open_local_links(cx: &mut TestAppContext) {
        assert_eq!(click_start("[documentation](file:///C:/x.exe)", cx), None);
    }

    /// Content of a settable height in a 100 px viewport.
    struct Growing {
        scroll: StickyScroll,
        height: f32,
    }

    impl Render for Growing {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.scroll.sync();
            div()
                .id("growing")
                .w(px(100.))
                .h(px(100.))
                .overflow_y_scroll()
                .track_scroll(&self.scroll.handle)
                .child(div().h(px(self.height)).w_full())
        }
    }

    #[gpui::test]
    fn the_end_is_followed_until_the_user_scrolls_up(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| Growing { scroll: StickyScroll::new(), height: 50. });
        let grow = |h: f32, cx: &mut VisualTestContext| {
            view.update(cx, |v, cx| {
                v.height = h;
                cx.notify();
            });
            cx.run_until_parked();
        };
        let wheel = |dy: f32, cx: &mut VisualTestContext| {
            cx.simulate_event(ScrollEvent {
                position: point(px(50.), px(50.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
                ..Default::default()
            });
            cx.run_until_parked();
        };
        let offset = |cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.scroll.handle.offset().y);
        let away = |cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.scroll.is_away());

        grow(500., cx);
        assert_eq!(offset(cx), px(-400.), "follows from the start");
        grow(900., cx);
        assert_eq!(offset(cx), px(-800.), "a jump larger than the zone too");

        wheel(5., cx);
        grow(1000., cx);
        assert_eq!(offset(cx), px(-795.), "even a small step up lets go");
        assert!(away(cx));

        wheel(-90., cx);
        grow(1100., cx);
        assert_eq!(offset(cx), px(-1000.), "back down to the last line: follows again");
        assert!(!away(cx));

        wheel(600., cx);
        assert!(away(cx));
        view.update(cx, |v, cx| {
            v.scroll.to_bottom();
            v.height = 1300.;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(offset(cx), px(-1200.), "sending returns to the end");

        view.update(cx, |v, cx| {
            v.scroll.hold();
            v.height = 1600.;
            cx.notify();
        });
        cx.run_until_parked();
        grow(1700., cx);
        assert_eq!(offset(cx), px(-1200.), "unfolding keeps the place");
        assert!(away(cx));
    }

    #[test]
    fn stats_read_like_the_language() {
        assert_eq!(separators("ru"), ("\u{a0}", ","));
        assert_eq!(separators("en"), (",", "."));
        let s = AnswerStats { prompt: None, completion: 7, estimated: true, ..Default::default() };
        assert_eq!(token_flow(&s), "≈7");
        let s = AnswerStats { prompt: Some(12), completion: 7, ..Default::default() };
        assert_eq!(token_flow(&s), "12 → 7");
    }

    #[test]
    fn context_parts_add_up_to_the_total() {
        let s = AnswerStats {
            prompt: Some(6659),
            cache_read: 2932,
            completion: 54,
            reasoning: 39,
            ..Default::default()
        };
        let values = |last: Option<&AnswerStats>, limit| {
            context_rows(last, limit, None).into_iter().map(|(_, v)| v.replace([',', '.', '\u{a0}'], "")).collect::<Vec<_>>()
        };
        assert_eq!(
            values(Some(&s), Some(1_048_576))[..7],
            ["1048576", "6713", "1%", "3727", "15", "39", "2932 / 0"]
        );
        // No `usage`: only the estimate of the answer is known.
        let s = AnswerStats { completion: 7, estimated: true, ..Default::default() };
        assert_eq!(values(Some(&s), None)[..7], ["—", "—", "—", "—", "≈7", "≈0", "—"]);
        assert!(values(None, None).iter().all(|v| v == "—"));
    }

    #[test]
    fn efforts_read_as_words() {
        assert_eq!(effort_label("xhigh").as_ref(), "Xhigh");
        assert_eq!(usage_percent(0, 100), 0);
        assert_eq!(usage_percent(1, 1_000_000), 1);
    }

    #[test]
    fn only_web_and_mail_links_are_safe() {
        assert!(is_safe_link("HTTPS://example.com") && is_safe_link("mailto:a@b.c"));
        for bad in ["file:///C:/x.exe", "\\\\host\\share", "ms-settings:", "x.exe", ""] {
            assert!(!is_safe_link(bad), "{bad}");
        }
    }
}
