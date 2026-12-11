//! AI assistant (Stage 6): a streaming chat client for **OpenAI-compatible**
//! servers only — Ollama, LM Studio, llama.cpp `server`, vLLM, LocalAI, or
//! any hosted endpoint speaking `/v1/chat/completions`. No vendor SDKs.
//!
//! Pure parts (SSE parsing, schema context, SQL block extraction) are unit
//! tested here; network calls run on the tokio sidecar and report back
//! through runtime-agnostic channels, like `SessionHandle`.
//!
//! Providers: the user keeps a list of endpoints (`Provider`), each started
//! from a [`PRESETS`] entry (OpenRouter, Groq, OpenAI, …, Ollama, LM Studio,
//! or a custom URL) and picks the active one. They all speak the same
//! OpenAI protocol — a preset is only a base URL and a label.
//!
//! Persistence: `ai.json` (providers, active id, mode) in the platform
//! config dir; each provider's API key lives in the OS keyring only
//! (`ai:<provider id>::api_key`). The pre-provider format (one `base_url`
//! + `model`) is migrated on load.
//!
//! Models: `GET /models` also tells, where the server says so, a model's
//! name, context window and reasoning levels ([`ModelInfo`]); the chosen
//! model's entry is kept in `ai.json`. The reasoning effort is sent only
//! when the user picked one, and a server that refuses it is reported, not
//! silently overruled.
//!
//! Token statistics: every request asks for `usage`
//! (`stream_options.include_usage`, dropped when the server rejects it) and
//! [`Meter`] times the stream on the tokio side. An answer's [`AnswerStats`]
//! are kept with it in `ai_history.json`; without `usage` the completion is
//! estimated from the number of deltas.
//!
//! Reasoning: models that stream it (`reasoning_content` / `reasoning`) send
//! it before the answer. It is passed on as [`AiEvent::Reasoning`] and kept
//! with the answer ([`Reasoning`]), but never sent back to the model.
//!
//! Privacy: only the schema (names and types) is sent — never row data.

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

use crate::core::chart::ChartRequest;
use crate::core::error::DbError;
use crate::core::model::{DbType, Engine, QueryPage, SchemaMeta, TableMeta, first_keyword};
use crate::core::{runtime, storage};

const FILE: &str = "ai.json";
const HISTORY_FILE: &str = "ai_history.json";
/// Conversations kept in the history list.
const MAX_HISTORY: usize = 50;
/// Statements the assistant may run in a row in Auto mode before it must
/// hand control back to the user.
pub const MAX_AUTO_STEPS: usize = 6;
/// Result rows shown to the model per executed statement.
const RESULT_ROWS_FOR_MODEL: usize = 20;
const KEY_ID: &str = "ai";
const KEY_SUFFIX: &str = "::api_key";
/// Upper bound for the schema description in the system prompt (chars);
/// small local models have small context windows.
const SCHEMA_BUDGET: usize = 12_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiConfig {
    /// e.g. `http://localhost:11434/v1` (Ollama) or `http://localhost:1234/v1` (LM Studio).
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    pub mode: AiMode,
    /// Never serialized — keyring only.
    #[serde(skip)]
    pub api_key: String,
    /// One of [`EFFORTS`]; empty = the model's default.
    #[serde(skip)]
    pub effort: String,
    /// What the server told about `model`.
    #[serde(skip)]
    pub info: Option<ModelInfo>,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            base_url: "http://localhost:11434/v1".into(),
            model: String::new(),
            mode: AiMode::Manual,
            api_key: String::new(),
            effort: String::new(),
            info: None,
        }
    }
}

impl AiConfig {
    /// The model's name for people: the server's ("Meta: Muse Ember" →
    /// "Muse Ember"), or the id without its vendor.
    pub fn model_label(&self) -> &str {
        match self.info.as_ref().and_then(|i| i.name.as_deref()) {
            Some(name) => name.split_once(": ").map_or(name, |(_, n)| n),
            None => self.model.rsplit('/').next().unwrap_or(&self.model),
        }
    }

    /// Add the chosen reasoning effort to a request body.
    fn apply_effort(&self, body: &mut serde_json::Value) {
        if self.effort.is_empty() {
            return;
        }
        if self.base_url.contains("openrouter.ai") {
            body["reasoning"] = serde_json::json!({ "effort": self.effort });
        } else {
            body["reasoning_effort"] = self.effort.as_str().into();
        }
    }

    /// `<base>/<path>` with exactly one slash; a bare host gets `/v1`.
    fn endpoint(&self, path: &str) -> String {
        let mut base = self.base_url.trim().trim_end_matches('/').to_string();
        let after_scheme = base.split_once("://").map(|(_, r)| r).unwrap_or(&base);
        if !after_scheme.contains('/') {
            base.push_str("/v1");
        }
        format!("{base}/{path}")
    }
}

// ---------------- models ----------------

/// Reasoning levels of the OpenAI protocol, weakest first.
pub const EFFORTS: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh", "max"];

/// One entry of `GET /models`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelInfo {
    pub id: String,
    pub name: Option<String>,
    /// Context window in tokens.
    pub context: Option<u64>,
    /// The [`EFFORTS`] it accepts (empty: no such control); `None` when the
    /// server does not say.
    pub efforts: Option<Vec<String>>,
}

impl ModelInfo {
    fn parse(m: &serde_json::Value) -> Option<Self> {
        // OpenRouter / Together, Groq, vLLM, Mistral, llama.cpp.
        const CONTEXT: &[&str] = &[
            "/context_length",
            "/context_window",
            "/max_model_len",
            "/max_context_length",
            "/meta/n_ctx",
            "/meta/n_ctx_train",
        ];
        // OpenRouter: `reasoning` is there for reasoning models only, and
        // `supported_efforts: null` means every level.
        let efforts = match m.get("reasoning").filter(|r| r.is_object()) {
            Some(r) => Some(match r.get("supported_efforts") {
                Some(serde_json::Value::Array(a)) => EFFORTS
                    .iter()
                    .filter(|e| a.iter().any(|v| v.as_str() == Some(**e)))
                    .map(|e| e.to_string())
                    .collect(),
                Some(_) => all_efforts(),
                None => Vec::new(),
            }),
            None => m.get("supported_parameters").map(|_| Vec::new()),
        };
        Some(Self {
            id: m.get("id")?.as_str()?.to_string(),
            name: m.get("name").and_then(|n| n.as_str()).filter(|n| !n.is_empty()).map(str::to_string),
            context: CONTEXT.iter().find_map(|p| m.pointer(p)?.as_u64()).filter(|n| *n > 0),
            efforts,
        })
    }
}

/// The levels offered when the server does not list them. "none" is left
/// out: many models cannot turn reasoning off.
fn all_efforts() -> Vec<String> {
    EFFORTS.iter().filter(|e| **e != "none").map(|e| e.to_string()).collect()
}

// ---------------- providers ----------------

/// A ready-made endpoint the user can add with one click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderPreset {
    pub name: &'static str,
    pub base_url: &'static str,
    /// Hosted services need a key; local servers usually don't.
    pub needs_key: bool,
}

pub const PRESETS: &[ProviderPreset] = &[
    ProviderPreset { name: "OpenRouter", base_url: "https://openrouter.ai/api/v1", needs_key: true },
    ProviderPreset { name: "Groq", base_url: "https://api.groq.com/openai/v1", needs_key: true },
    ProviderPreset { name: "OpenAI", base_url: "https://api.openai.com/v1", needs_key: true },
    ProviderPreset {
        name: "Gemini",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        needs_key: true,
    },
    ProviderPreset { name: "DeepSeek", base_url: "https://api.deepseek.com/v1", needs_key: true },
    ProviderPreset { name: "Mistral", base_url: "https://api.mistral.ai/v1", needs_key: true },
    ProviderPreset { name: "Together", base_url: "https://api.together.xyz/v1", needs_key: true },
    ProviderPreset { name: "Cerebras", base_url: "https://api.cerebras.ai/v1", needs_key: true },
    ProviderPreset { name: "xAI", base_url: "https://api.x.ai/v1", needs_key: true },
    ProviderPreset { name: "Ollama", base_url: "http://localhost:11434/v1", needs_key: false },
    ProviderPreset { name: "LM Studio", base_url: "http://localhost:1234/v1", needs_key: false },
    ProviderPreset { name: "Custom", base_url: "", needs_key: false },
];

/// One configured endpoint. The key is never serialized — keyring only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    /// One of [`EFFORTS`]; empty = the model's default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub effort: String,
    /// What the server told about `model` (see [`Provider::learn`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<ModelInfo>,
    #[serde(skip)]
    pub api_key: String,
}

impl Provider {
    /// A new provider from a preset; `taken` names get a numeric suffix
    /// ("Groq 2") so two keys for one service stay distinguishable.
    pub fn from_preset(p: &ProviderPreset, taken: &[Provider]) -> Self {
        let mut name = p.name.to_string();
        let mut n = 2;
        while taken.iter().any(|t| t.name == name) {
            name = format!("{} {n}", p.name);
            n += 1;
        }
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            base_url: p.base_url.to_string(),
            model: String::new(),
            effort: String::new(),
            info: None,
            api_key: String::new(),
        }
    }

    /// Match `info` to the current model, from the server's list when it is
    /// loaded, and forget an effort this model does not accept.
    pub fn learn(&mut self, models: &[ModelInfo]) {
        if let Some(m) = models.iter().find(|m| m.id == self.model) {
            self.info = Some(m.clone());
        } else if self.info.as_ref().is_some_and(|i| i.id != self.model) {
            self.info = None;
        }
        if !self.effort.is_empty() && !self.efforts().contains(&self.effort) {
            self.effort.clear();
        }
    }

    /// The reasoning levels to offer for the current model.
    pub fn efforts(&self) -> Vec<String> {
        self.info.as_ref().and_then(|i| i.efforts.clone()).unwrap_or_else(all_efforts)
    }

    fn key_id(&self) -> String {
        format!("{KEY_ID}:{}", self.id)
    }
}

/// Everything in `ai.json`: the providers, which one is active, the mode.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AiSettings {
    #[serde(default)]
    pub providers: Vec<Provider>,
    #[serde(default)]
    pub active: String,
    #[serde(default)]
    pub mode: AiMode,
}

impl AiSettings {
    pub fn active(&self) -> Option<&Provider> {
        self.providers
            .iter()
            .find(|p| p.id == self.active)
            .or_else(|| self.providers.first())
    }

    pub fn active_mut(&mut self) -> Option<&mut Provider> {
        let ix = self
            .providers
            .iter()
            .position(|p| p.id == self.active)
            .or((!self.providers.is_empty()).then_some(0))?;
        self.providers.get_mut(ix)
    }

    /// The request config of the active provider (empty when none).
    pub fn config(&self) -> AiConfig {
        match self.active() {
            Some(p) => AiConfig {
                base_url: p.base_url.clone(),
                model: p.model.clone(),
                mode: self.mode,
                api_key: p.api_key.clone(),
                effort: p.effort.clone(),
                info: p.info.clone(),
            },
            None => AiConfig { base_url: String::new(), mode: self.mode, ..AiConfig::default() },
        }
    }

    /// Parse `ai.json`, accepting the pre-provider shape
    /// (`{ base_url, model, mode }`) as a single provider. Returns whether
    /// the legacy shape was seen (the caller then moves its key).
    fn parse(json: &str) -> (Self, bool) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return (Self::default(), false);
        };
        if v.get("providers").is_some() {
            return (serde_json::from_value(v).unwrap_or_default(), false);
        }
        let Ok(old) = serde_json::from_value::<AiConfig>(v) else {
            return (Self::default(), false);
        };
        let name = PRESETS
            .iter()
            .find(|p| !p.base_url.is_empty() && same_url(p.base_url, &old.base_url))
            .map(|p| p.name)
            .unwrap_or("Custom");
        let p = Provider {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            base_url: old.base_url,
            model: old.model,
            effort: String::new(),
            info: None,
            api_key: String::new(),
        };
        (Self { active: p.id.clone(), providers: vec![p], mode: old.mode }, true)
    }
}

fn same_url(a: &str, b: &str) -> bool {
    a.trim().trim_end_matches('/').eq_ignore_ascii_case(b.trim().trim_end_matches('/'))
}

pub fn load_settings() -> AiSettings {
    let json = storage::config_dir().and_then(|d| std::fs::read_to_string(d.join(FILE)).ok());
    let (mut s, legacy) = json.map(|j| AiSettings::parse(&j)).unwrap_or_default();
    if legacy {
        // The old single key moves to the provider's own keyring entry.
        if let Some(p) = s.providers.first_mut() {
            p.api_key = storage::load_secret(KEY_ID, KEY_SUFFIX).unwrap_or_default();
            save_key(p);
        }
        save_settings(&s);
        storage::delete_secret(KEY_ID, KEY_SUFFIX);
        return s;
    }
    for p in &mut s.providers {
        p.api_key = storage::load_secret(&p.key_id(), KEY_SUFFIX).unwrap_or_default();
    }
    s
}

/// Write `ai.json` (keys are not part of it — see [`save_key`]).
pub fn save_settings(s: &AiSettings) {
    let Some(dir) = storage::config_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(s) {
        if let Err(e) = std::fs::write(dir.join(FILE), json) {
            eprintln!("DataBridge: cannot write {FILE}: {e}");
        }
    }
}

/// Store (or clear) one provider's API key in the keyring.
pub fn save_key(p: &Provider) {
    if p.api_key.trim().is_empty() {
        // Only touch the keyring when something is stored (a missing
        // entry would log a "not found" on every save).
        if storage::load_secret(&p.key_id(), KEY_SUFFIX).is_some() {
            storage::delete_secret(&p.key_id(), KEY_SUFFIX);
        }
    } else {
        storage::save_secret(&p.key_id(), KEY_SUFFIX, p.api_key.trim());
    }
}

/// Forget a removed provider's key.
pub fn forget_provider(p: &Provider) {
    storage::delete_secret(&p.key_id(), KEY_SUFFIX);
}

/// Manual: SQL in answers runs only on the user's Run click.
/// Auto: the assistant runs its statements itself and sees the results
/// (up to [`MAX_AUTO_STEPS`]); destructive ones still wait for a click.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiMode {
    #[default]
    Manual,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
}

/// One streamed event. The stream always ends with `Done` or `Error`.
#[derive(Debug, Clone, PartialEq)]
pub enum AiEvent {
    Delta(String),
    /// A piece of the model's reasoning, usually before the first `Delta`.
    Reasoning(String),
    /// Tokens and speed of the answer, right before the final event (also
    /// before an `Error` that interrupted an answer).
    Usage(AnswerStats),
    Done,
    Error(String),
}

fn client() -> Result<reqwest::Client, DbError> {
    runtime::http_client()
}

fn authed(req: reqwest::RequestBuilder, cfg: &AiConfig) -> reqwest::RequestBuilder {
    if cfg.api_key.trim().is_empty() {
        req
    } else {
        req.bearer_auth(cfg.api_key.trim())
    }
}

fn http_error(status: reqwest::StatusCode, body: &str) -> String {
    // OpenAI-style `{"error":{"message":…}}` or Ollama's `{"error":"…"}`.
    let msg = serde_json::from_str::<serde_json::Value>(body).ok().and_then(|v| {
        let e = v.get("error")?;
        e.get("message")
            .and_then(|m| m.as_str())
            .or_else(|| e.as_str())
            .map(str::to_string)
    });
    format!("HTTP {status}: {}", msg.unwrap_or_else(|| body.chars().take(300).collect()))
}

/// `GET /models`, sorted by id (for the picker and [`Provider::learn`]).
pub fn list_models(cfg: AiConfig) -> oneshot::Receiver<Result<Vec<ModelInfo>, DbError>> {
    runtime::spawn(async move {
        let client = client()?;
        let resp = authed(client.get(cfg.endpoint("models")), &cfg)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| DbError::with_source(format!("cannot reach {}: {e}", cfg.base_url), e))?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(DbError::new(http_error(status, &body)));
        }
        Ok(parse_models(&body))
    })
}

fn parse_models(body: &str) -> Vec<ModelInfo> {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let mut models: Vec<ModelInfo> = v
        .get("data")
        .and_then(|d| d.as_array())
        .map(|a| a.iter().filter_map(ModelInfo::parse).collect())
        .unwrap_or_default();
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models
}

/// Stream a chat completion. Dropping the receiver cancels the request
/// (the sidecar task notices the closed channel on the next chunk).
pub fn stream_chat(cfg: AiConfig, messages: Vec<ChatMessage>) -> mpsc::UnboundedReceiver<AiEvent> {
    let (tx, rx) = mpsc::unbounded_channel();
    runtime::handle().spawn(async move {
        let mut meter = Meter::new(Instant::now());
        let end = match run_stream(&cfg, messages, &tx, &mut meter).await {
            Ok(()) => AiEvent::Done,
            Err(e) => AiEvent::Error(e.message().to_string()),
        };
        if let Some(mut stats) = meter.stats(Instant::now()) {
            stats.model = cfg.model_label().to_string();
            let _ = tx.send(AiEvent::Usage(stats));
        }
        let _ = tx.send(end);
    });
    rx
}

async fn run_stream(
    cfg: &AiConfig,
    messages: Vec<ChatMessage>,
    tx: &mpsc::UnboundedSender<AiEvent>,
    meter: &mut Meter,
) -> Result<(), DbError> {
    if cfg.model.trim().is_empty() {
        return Err(DbError::new("choose a model in the AI settings first"));
    }
    let client = client()?;
    let mut body = serde_json::json!({
        "model": cfg.model.trim(),
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
        "temperature": 0.2,
    });
    cfg.apply_effort(&mut body);
    let mut resp = loop {
        *meter = Meter::new(Instant::now());
        let resp = authed(client.post(cfg.endpoint("chat/completions")), cfg)
            .json(&body)
            .send()
            .await
            .map_err(|e| DbError::with_source(format!("cannot reach {}: {e}", cfg.base_url), e))?;
        let status = resp.status();
        if status.is_success() {
            break resp;
        }
        let text = resp.text().await.unwrap_or_default();
        if drop_rejected_field(status, &text, &mut body) {
            continue;
        }
        let mut msg = http_error(status, &text);
        if status == reqwest::StatusCode::UNAUTHORIZED && cfg.api_key.trim().is_empty() {
            msg.push_str(" — this provider needs an API key (AI settings)");
        }
        return Err(DbError::new(msg));
    };
    let mut sse = SseParser::default();
    loop {
        let chunk = resp
            .chunk()
            .await
            .map_err(|e| DbError::with_source(format!("stream interrupted: {e}"), e))?;
        let Some(chunk) = chunk else { return Ok(()) };
        for item in sse.feed(&chunk) {
            match item {
                SseItem::Delta(s) => {
                    meter.token(Instant::now(), false);
                    if tx.send(AiEvent::Delta(s)).is_err() {
                        return Ok(()); // receiver dropped: cancelled
                    }
                }
                SseItem::Reasoning(s) => {
                    meter.token(Instant::now(), true);
                    if tx.send(AiEvent::Reasoning(s)).is_err() {
                        return Ok(());
                    }
                }
                SseItem::Usage(u) => meter.usage = Some(u),
                SseItem::Done => return Ok(()),
                SseItem::Error(e) => return Err(DbError::new(e)),
            }
        }
    }
}

/// The server refused an optional request field: remove it from `body` and
/// report that the request is worth repeating (once per field).
/// - `stream_options`: older OpenAI-compatible servers;
/// - `temperature`: reasoning models (OpenAI o-series, gpt-5…) accept only
///   the default.
fn drop_rejected_field(status: reqwest::StatusCode, error: &str, body: &mut serde_json::Value) -> bool {
    use reqwest::StatusCode;
    if !matches!(status, StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY) {
        return false;
    }
    let Some(body) = body.as_object_mut() else { return false };
    [("stream_options", "stream_options"), ("include_usage", "stream_options"), ("temperature", "temperature")]
        .iter()
        .any(|(mention, field)| error.contains(mention) && body.remove(*field).is_some())
}

// ---------------- token statistics ----------------

/// What one answer cost and how fast it came.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AnswerStats {
    /// `AiConfig::model_label` of the model that answered.
    pub model: String,
    /// Tokens of the request, cached ones included; unknown when the server
    /// sent no `usage`.
    pub prompt: Option<u64>,
    /// The parts of `prompt` read from and written to the server's cache.
    pub cache_read: u64,
    pub cache_write: u64,
    /// Tokens of the answer, reasoning included.
    pub completion: u64,
    /// The part of `completion` spent on reasoning.
    pub reasoning: u64,
    /// `completion` is the number of deltas, not the server's count.
    pub estimated: bool,
    /// Request → first token (reasoning counts, when it is streamed).
    pub first_ms: Option<u64>,
    /// Request → end of the answer.
    pub total_ms: Option<u64>,
    /// Tokens per second between the first and the last token; `None` when
    /// the answer came at once.
    pub speed: Option<f32>,
}

impl AnswerStats {
    /// Context the conversation takes after this answer.
    pub fn context(&self) -> Option<u64> {
        Some(self.prompt? + self.completion)
    }
}

/// The newest answer's statistics.
pub fn last_stats(entries: &[Entry]) -> Option<&AnswerStats> {
    entries.iter().rev().find_map(|e| match e {
        Entry::Assistant { stats, .. } => stats.as_ref(),
        _ => None,
    })
}

/// Prompt and completion tokens summed over the answers of a transcript; `None` without any statistics.
/// `estimated` when any part of the sum is estimated or unknown.
pub fn total_stats(entries: &[Entry]) -> Option<AnswerStats> {
    let mut sum: Option<AnswerStats> = None;
    for e in entries {
        let Entry::Assistant { stats: Some(s), .. } = e else { continue };
        let t = sum.get_or_insert_default();
        if let Some(p) = s.prompt {
            *t.prompt.get_or_insert(0) += p;
        }
        t.completion += s.completion;
        t.estimated |= s.estimated || s.prompt.is_none();
    }
    sum
}

/// The `usage` object of a chunk.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Usage {
    prompt: Option<u64>,
    cache_read: u64,
    cache_write: u64,
    completion: u64,
    reasoning: u64,
}

impl Usage {
    fn parse(chunk: &serde_json::Value) -> Option<Self> {
        let u = chunk.get("usage")?;
        let n = |path: &str| u.pointer(path).and_then(|n| n.as_u64());
        let (prompt, completion) = (n("/prompt_tokens"), n("/completion_tokens"));
        if prompt.is_none() && completion.is_none() {
            return None;
        }
        let completion = completion.unwrap_or(0);
        // xAI and Gemini leave reasoning out of `completion_tokens`; only
        // the total has it.
        let hidden = match (prompt, n("/total_tokens")) {
            (Some(p), Some(total)) => total.saturating_sub(p + completion),
            _ => 0,
        };
        Some(Usage {
            prompt,
            cache_read: n("/prompt_tokens_details/cached_tokens")
                .or(n("/prompt_cache_hit_tokens")) // DeepSeek
                .unwrap_or(0),
            cache_write: n("/prompt_tokens_details/cache_write_tokens").unwrap_or(0),
            completion: completion + hidden,
            reasoning: n("/completion_tokens_details/reasoning_tokens").unwrap_or(0).max(hidden),
        })
    }
}

/// Clock and token counter of one request.
struct Meter {
    sent: Instant,
    /// Arrival of the first and the latest token.
    span: Option<(Instant, Instant)>,
    deltas: u64,
    reasoning_deltas: u64,
    usage: Option<Usage>,
}

impl Meter {
    /// Shorter answers came in one burst: a speed would be noise.
    const MIN_SPAN: Duration = Duration::from_millis(100);

    fn new(sent: Instant) -> Self {
        Self { sent, span: None, deltas: 0, reasoning_deltas: 0, usage: None }
    }

    fn token(&mut self, now: Instant, reasoning: bool) {
        self.span = Some((self.span.map_or(now, |(first, _)| first), now));
        self.deltas += 1;
        self.reasoning_deltas += reasoning as u64;
    }

    /// The answer ended `now`.
    fn stats(&self, now: Instant) -> Option<AnswerStats> {
        if self.span.is_none() && self.usage.is_none() {
            return None;
        }
        // Some servers send a `usage` of zeros.
        let counted = self.usage.filter(|u| u.completion > 0 || self.deltas == 0);
        let (completion, reasoning) =
            counted.map_or((self.deltas, self.reasoning_deltas), |u| (u.completion, u.reasoning));
        // Reasoning that was not streamed happened before the first token.
        let timed = if self.reasoning_deltas == 0 { completion.saturating_sub(reasoning) } else { completion };
        let speed = self
            .span
            .map(|(first, last)| last - first)
            .filter(|d| *d >= Self::MIN_SPAN)
            .map(|d| timed as f32 / d.as_secs_f32());
        let usage = self.usage.unwrap_or_default();
        Some(AnswerStats {
            model: String::new(),
            prompt: usage.prompt.filter(|n| *n > 0),
            cache_read: usage.cache_read,
            cache_write: usage.cache_write,
            completion,
            reasoning,
            estimated: counted.is_none(),
            first_ms: self.span.map(|(first, _)| (first - self.sent).as_millis() as u64),
            total_ms: Some((now - self.sent).as_millis() as u64),
            speed,
        })
    }
}

// ---------------- SSE ----------------

#[derive(Debug, PartialEq)]
enum SseItem {
    Delta(String),
    Reasoning(String),
    Usage(Usage),
    Done,
    Error(String),
}

/// Incremental `text/event-stream` parser for chat-completion chunks.
/// Bytes are buffered until a full line arrives (UTF-8 may split mid-chunk).
#[derive(Default)]
struct SseParser {
    buf: Vec<u8>,
}

impl SseParser {
    fn feed(&mut self, bytes: &[u8]) -> Vec<SseItem> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(nl) = self.buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=nl).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim();
            let Some(data) = line.strip_prefix("data:") else { continue };
            let data = data.trim();
            if data == "[DONE]" {
                out.push(SseItem::Done);
                continue;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(data) else { continue };
            if let Some(e) = v.get("error") {
                let msg = e
                    .get("message")
                    .and_then(|m| m.as_str())
                    .or_else(|| e.as_str())
                    .unwrap_or("server error");
                out.push(SseItem::Error(msg.to_string()));
                continue;
            }
            let delta = |key: &str| {
                v.pointer("/choices/0/delta")
                    .and_then(|d| d.get(key))
                    .and_then(|s| s.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            };
            // Two names for the same text; some servers send both.
            if let Some(s) = delta("reasoning_content").or_else(|| delta("reasoning")) {
                out.push(SseItem::Reasoning(s));
            }
            if let Some(s) = delta("content") {
                out.push(SseItem::Delta(s));
            }
            // Usually its own last chunk with no choices.
            if let Some(u) = Usage::parse(&v) {
                out.push(SseItem::Usage(u));
            }
        }
        out
    }
}

// ---------------- prompt context ----------------

/// System prompt: role, dialect, and a compact schema listing
/// (`schema.table(col type PK, …)`), truncated to `SCHEMA_BUDGET`.
pub fn system_prompt(dialect: Option<DbType>, schemas: &[SchemaMeta]) -> String {
    let mut s = String::from(
        "You are the SQL assistant inside DataBridge, a desktop database client. \
         Reply in the language of the last user message. Answer concisely. Put every SQL statement in a ```sql fenced block. \
         Use only tables and columns that exist in the schema below; if something \
         is missing, say so instead of inventing it. Prefer read-only queries and \
         warn before any statement that modifies or drops data. Write exactly \
         one statement per ```sql block, valid for the dialect below. One answer \
         may hold several ```sql blocks: they run in order and you get every \
         result back, so put all statements of a multi-part request into one \
         answer instead of one per reply. Messages \
         starting with [ok] or [error] are results of statements you proposed; \
         use them to continue or to fix the statement.\n\
         \n\
         You can also show things in the app instead of only describing them:\n\
         - A chart: a fenced block whose info string is \
         `chart <bar|line|area|pie> x=<column> y=<column>[,<column>] [agg=sum|avg|min|max|count] [top=<n>] [title=\"…\"]` \
         and whose body is ONE read-only query returning those columns \
         (aggregate in the query; bar/pie draw one series). DataBridge runs it \
         and draws the chart in the chat; you do not see the rows. Use a chart \
         whenever the user asks to show, plot, visualize or compare numbers.\n\
         - Workspace tabs: a block with the info string `open`, one line per tab: \
         `table <schema>.<name>` opens its rows, `diagram <schema>` its relationship diagram. \
         Use it when the user asks to open or show a table or the structure.\n",
    );
    match dialect {
        Some(t) => {
            if t == t.base() {
                let _ = writeln!(s, "Database dialect: {}.", t.label());
            } else {
                // A wire-compatible product: its own SQL, the base's protocol.
                let _ = writeln!(
                    s,
                    "Database dialect: {} (compatible with {}; use {}'s own SQL where it differs).",
                    t.label(),
                    t.base().label(),
                    t.label()
                );
            }
            if t.engine() == Engine::Mongo {
                s.push_str(
                    "This is MongoDB, not SQL: write mongosh commands instead of SQL \
                     (`use <db>`, db.<collection>.find({…}).sort({…}).limit(n), aggregate([…]), \
                     countDocuments, distinct, insertOne/insertMany, updateOne/updateMany, \
                     deleteOne/deleteMany, createCollection, getCollectionNames). One command \
                     per fenced block. The schema lists database.collection(field type) \
                     from sampled documents.\n",
                );
            }
            if t.engine() == Engine::Cassandra {
                s.push_str(
                    "This is CQL (Cassandra Query Language), not SQL: no JOINs, subqueries or                      OFFSET; WHERE must restrict the partition key (or add ALLOW FILTERING,                      slow on big tables); ORDER BY only on clustering columns within one                      partition; GROUP BY only on primary key columns. Qualify tables as                      keyspace.table. One statement per fenced block.
",
                );
            }
            if t.engine() == Engine::Redis {
                s.push_str(
                    "This is a Redis key-value store, not SQL: write redis-cli commands, one per \
                     line (`SELECT <n>` switches the database; SCAN 0 MATCH <pattern> COUNT 100, \
                     TYPE, GET, HGETALL, LRANGE, SMEMBERS, ZRANGE … WITHSCORES, SET, HSET, DEL, \
                     EXPIRE). Never KEYS, FLUSHDB or FLUSHALL unless asked. The schema lists \
                     databases (db0, db1, …) and key patterns (`*`, `prefix:*`).\n",
                );
            }
        }
        None => s.push_str("No database is connected.\n"),
    }
    if schemas.is_empty() {
        return s;
    }
    s.push_str("\nSchema:\n");
    let mut truncated = false;
    'outer: for sch in schemas {
        for t in sch.tables.iter().chain(sch.views.iter()) {
            let mut line = format!("{}.{}(", sch.name, t.name);
            for (i, c) in t.columns.iter().enumerate() {
                if i > 0 {
                    line.push_str(", ");
                }
                let _ = write!(line, "{} {}", c.name, c.type_);
                if c.primary_key {
                    line.push_str(" PK");
                }
            }
            line.push_str(")\n");
            if s.len() + line.len() > SCHEMA_BUDGET {
                truncated = true;
                break 'outer;
            }
            s.push_str(&line);
        }
    }
    if truncated {
        s.push_str("… (schema truncated)\n");
    }
    s
}

/// One piece of an assistant message.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// Prose between fences.
    Text(String),
    /// A statement to run (```sql, mongosh, or an untagged fence).
    Code(String),
    /// ```` ```chart bar x=… y=… ```` — a read-only query drawn as a chart
    /// in the chat (the rows never go back to the model).
    Chart { req: ChartRequest, sql: String },
    /// ```` ```open ```` — workspace tabs to show the user, one per line.
    Open(Vec<OpenTarget>),
}

/// A tab the assistant asks to open (```` ```open ```` lines).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenTarget {
    /// `table <schema>.<name>` (also `view …`, `collection …`): the
    /// records grid. Without a schema every schema is searched.
    Table { schema: Option<String>, name: String },
    /// `diagram <schema>`: the relationships canvas (default schema when
    /// omitted).
    Diagram { schema: Option<String> },
}

impl OpenTarget {
    /// One line of an ```` ```open ```` block; `None` for anything else.
    pub fn parse(line: &str) -> Option<Self> {
        let clean: String = line
            .trim()
            .trim_start_matches(['-', '*'])
            .chars()
            .filter(|c| !matches!(c, '"' | '`' | '[' | ']'))
            .collect();
        let (verb, rest) = clean.trim().split_once(char::is_whitespace).unwrap_or((clean.trim(), ""));
        let rest = rest.trim().trim_end_matches(';').trim();
        let opt = |s: &str| Some(s.to_string()).filter(|s| !s.is_empty());
        match verb.to_ascii_lowercase().as_str() {
            "table" | "view" | "collection" | "records" if !rest.is_empty() => {
                Some(match rest.split_once('.') {
                    Some((schema, name)) if !name.is_empty() => {
                        OpenTarget::Table { schema: opt(schema), name: name.to_string() }
                    }
                    _ => OpenTarget::Table { schema: None, name: rest.to_string() },
                })
            }
            "diagram" | "er" | "relationships" => Some(OpenTarget::Diagram { schema: opt(rest) }),
            _ => None,
        }
    }
}

/// Split a message into prose and fenced blocks, classified by the
/// fence's info string. An unterminated trailing fence (still streaming)
/// counts as a block.
pub fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    // The open fence's info string while inside one.
    let mut fence: Option<String> = None;
    let mut cur = String::new();
    let flush = |out: &mut Vec<Block>, fence: &Option<String>, cur: &mut String| {
        let body = cur.trim_end().to_string();
        cur.clear();
        if body.trim().is_empty() {
            return;
        }
        let Some(info) = fence else {
            out.push(Block::Text(body));
            return;
        };
        let (lang, rest) = info.split_once(char::is_whitespace).unwrap_or((info.as_str(), ""));
        match lang.to_ascii_lowercase().as_str() {
            "chart" => out.push(Block::Chart { req: ChartRequest::parse(rest), sql: body.trim().to_string() }),
            "open" => out.push(Block::Open(body.lines().filter_map(OpenTarget::parse).collect())),
            _ => out.push(Block::Code(body)),
        }
    };
    for line in text.lines() {
        if let Some(info) = line.trim_start().strip_prefix("```") {
            flush(&mut out, &fence, &mut cur);
            fence = match fence {
                Some(_) => None,
                None => Some(info.trim().to_string()),
            };
            continue;
        }
        cur.push_str(line);
        cur.push('\n');
    }
    flush(&mut out, &fence, &mut cur);
    out
}

/// A statement safe to run without asking (chart queries): one
/// SELECT-like statement with no write keyword anywhere (data-modifying
/// CTEs, `EXPLAIN ANALYZE DELETE`), or a mongosh read.
pub fn is_read_only(sql: &str) -> bool {
    let stmts = split_statements(sql);
    let [stmt] = stmts.as_slice() else { return false };
    let lower = stmt.to_ascii_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric() && c != '_').collect();
    match first_keyword(stmt).as_str() {
        "db" => {
            let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
            [".find(", ".aggregate(", ".countdocuments(", ".distinct(", ".count("]
                .iter()
                .any(|m| compact.contains(m))
                && !["insert", "update", "delete", "remove", "drop", "create", "rename", "replace", "$out", "$merge", "bulkwrite", "findoneand"]
                    .iter()
                    .any(|w| compact.contains(w))
        }
        "select" | "with" | "show" | "explain" | "table" | "values" | "describe" | "desc" => !words
            .iter()
            .any(|w| matches!(*w, "insert" | "update" | "delete" | "drop" | "truncate" | "alter" | "merge" | "into" | "create" | "grant")),
        _ => false,
    }
}

/// The table an [`OpenTarget::Table`] names: exact schema when given,
/// else the first schema that has it (tables before views; names match
/// case-insensitively).
pub fn find_table(schemas: &[SchemaMeta], schema: Option<&str>, name: &str) -> Option<Arc<TableMeta>> {
    schemas
        .iter()
        .filter(|s| schema.is_none_or(|w| s.name.eq_ignore_ascii_case(w)))
        .flat_map(|s| s.tables.iter().chain(s.views.iter()))
        .find(|t| t.name.eq_ignore_ascii_case(name))
        .cloned()
}

// ---------------- conversations ----------------

/// What a model thought before its answer, when the server streams it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Reasoning {
    pub text: String,
    /// Request → last piece of reasoning.
    pub ms: u64,
}

impl Reasoning {
    /// Add a streamed piece to an answer's reasoning; the request was sent
    /// at `sent`.
    pub fn push(slot: &mut Option<Self>, piece: &str, sent: Instant) {
        let r = slot.get_or_insert_default();
        r.text.push_str(piece);
        r.ms = sent.elapsed().as_millis() as u64;
    }
}

/// One transcript entry. `Exec` records a statement the user or the
/// assistant ran and its outcome; it reaches the model as a user message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Entry {
    User { text: String },
    Assistant {
        text: String,
        /// Absent in older files and for answers that were stopped.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stats: Option<AnswerStats>,
        /// Shown to the user only (`to_wire` leaves it out).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoning: Option<Reasoning>,
    },
    Exec { sql: String, ok: bool, outcome: String },
}

impl Entry {
    pub fn to_wire(&self) -> ChatMessage {
        match self {
            Entry::User { text } => ChatMessage { role: Role::User, content: text.clone() },
            Entry::Assistant { text, .. } => ChatMessage { role: Role::Assistant, content: text.clone() },
            Entry::Exec { sql, ok, outcome } => ChatMessage {
                role: Role::User,
                content: format!(
                    "[{}] executed:\n```sql\n{sql}\n```\n{outcome}",
                    if *ok { "ok" } else { "error" }
                ),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    /// Unix milliseconds of the last change — newest first.
    pub updated: u64,
    pub entries: Vec<Entry>,
}

impl Conversation {
    /// The first user message, shortened — the history list label.
    pub fn derive_title(entries: &[Entry]) -> String {
        let first = entries.iter().find_map(|e| match e {
            Entry::User { text } => Some(text.as_str()),
            _ => None,
        });
        let t = first.unwrap_or("New chat").split_whitespace().collect::<Vec<_>>().join(" ");
        if t.chars().count() > 60 {
            format!("{}…", t.chars().take(60).collect::<String>())
        } else {
            t
        }
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn load_history() -> Vec<Conversation> {
    let mut list: Vec<Conversation> = storage::config_dir()
        .and_then(|d| std::fs::read_to_string(d.join(HISTORY_FILE)).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    list.sort_by(|a, b| b.updated.cmp(&a.updated));
    list
}

pub fn save_history(list: &[Conversation]) {
    let Some(dir) = storage::config_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let keep = &list[..list.len().min(MAX_HISTORY)];
    match serde_json::to_string(keep) {
        Ok(json) => {
            if let Err(e) = std::fs::write(dir.join(HISTORY_FILE), json) {
                eprintln!("DataBridge: cannot write {HISTORY_FILE}: {e}");
            }
        }
        Err(e) => eprintln!("DataBridge: cannot encode the AI history: {e}"),
    }
}

/// Insert or replace `conv` (by id) at the front of `list`.
pub fn upsert(list: &mut Vec<Conversation>, conv: Conversation) {
    list.retain(|c| c.id != conv.id);
    list.insert(0, conv);
    list.truncate(MAX_HISTORY);
}

// ---------------- execution ----------------

/// Split a script on `;` outside quotes and comments
/// (`model::statement_ranges`); empty pieces are dropped.
pub fn split_statements(sql: &str) -> Vec<String> {
    crate::core::model::statement_ranges(sql)
        .into_iter()
        .map(|r| sql[r].to_string())
        .collect()
}

/// Statements Auto mode never runs on its own: dropping/truncating
/// objects, `ALTER … DROP`, and UPDATE/DELETE without a WHERE clause.
/// Every statement of a multi-statement block is checked — a trailing
/// `DROP` must not hide behind a harmless first keyword.
pub fn needs_confirmation(sql: &str) -> bool {
    split_statements(sql).iter().any(|stmt| {
        let lower = stmt.to_ascii_lowercase();
        let has_word = |w: &str| {
            lower
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|x| x == w)
        };
        match first_keyword(stmt).as_str() {
            "drop" | "truncate" => true,
            "delete" | "update" => !has_word("where"),
            "alter" => has_word("drop"),
            // mongosh: drops, and bulk writes with an empty filter.
            "db" => {
                let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
                [".drop(", ".dropdatabase(", ".dropindex(", ".renamecollection("]
                    .iter()
                    .any(|m| compact.contains(m))
                    || ["deletemany(", "updatemany(", "remove("].iter().any(|m| {
                        compact.contains(&format!("{m})")) || compact.contains(&format!("{m}{{}}"))
                    })
            }
            _ => false,
        }
    })
}

/// Small models ignore "reply in the user's language" in the system
/// prompt; a short note on the latest user turn works far better.
/// Only Cyrillic is detected for now (Latin is the models' default
/// language anyway).
pub fn language_hint(text: &str) -> Option<&'static str> {
    let cyr = text.chars().filter(|c| ('\u{0400}'..='\u{04FF}').contains(c)).count();
    // A few Cyrillic letters are enough: questions often embed SQL.
    (cyr >= 3).then_some("(Отвечай на русском языке.)")
}

/// Normalized statement text for comparing attempts (whitespace, case,
/// trailing `;` ignored).
fn norm_sql(sql: &str) -> String {
    sql.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(';')
        .trim()
        .to_lowercase()
}

/// Auto-mode loop guard: `sql` already failed earlier in this transcript,
/// so running it again cannot make progress.
pub fn repeats_failure(entries: &[Entry], sql: &str) -> bool {
    let n = norm_sql(sql);
    entries
        .iter()
        .any(|e| matches!(e, Entry::Exec { sql, ok: false, .. } if norm_sql(sql) == n))
}

/// The statement blocks of an answer, in order.
/// Chart and open blocks are not statements: the chat handles them.
pub fn sql_of(text: &str) -> Vec<String> {
    blocks(text)
        .into_iter()
        .filter_map(|b| match b {
            Block::Code(s) => Some(s),
            _ => None,
        })
        .collect()
}

/// A statement outcome as `(ok, text)`: a compact TSV preview for result
/// sets (capped for small context windows), the affected-row count for
/// everything else, the server message for errors.
pub fn describe_outcome(res: &Result<QueryPage, DbError>) -> (bool, String) {
    match res {
        Err(e) => (false, e.message().to_string()),
        Ok(p) if p.columns.is_empty() => (
            true,
            format!("{} row(s) affected · {} ms", p.rows_affected, p.elapsed_ms),
        ),
        Ok(p) => {
            let mut out = String::new();
            let _ = writeln!(
                out,
                "{} row(s){} · {} ms",
                p.rows.len(),
                if p.truncated { " (truncated)" } else { "" },
                p.elapsed_ms
            );
            let head: Vec<&str> = p.columns.iter().map(|c| c.name.as_str()).collect();
            out.push_str(&head.join("\t"));
            out.push('\n');
            for r in p.rows.iter().take(RESULT_ROWS_FOR_MODEL) {
                let cells: Vec<String> = r
                    .iter()
                    .map(|v| {
                        let s = v.display();
                        if s.chars().count() > 80 {
                            format!("{}…", s.chars().take(80).collect::<String>())
                        } else {
                            s
                        }
                    })
                    .collect();
                out.push_str(&cells.join("\t"));
                out.push('\n');
            }
            if p.rows.len() > RESULT_ROWS_FOR_MODEL {
                let _ = writeln!(out, "… {} more row(s)", p.rows.len() - RESULT_ROWS_FOR_MODEL);
            }
            (true, out.trim_end().to_string())
        }
    }
}

// ---------------- one round ----------------
// Shared by the chat panel (`ui::ai_chat`) and the headless `--ai` mode
// (`ai_cli`), so both drive the model exactly the same way.

/// The messages for the next answer: the system prompt (dialect and
/// schema), the transcript, and the language nudge on the newest user
/// message when it is the last one.
pub fn wire(dialect: Option<DbType>, schemas: &[SchemaMeta], entries: &[Entry]) -> Vec<ChatMessage> {
    let mut wire = vec![ChatMessage { role: Role::System, content: system_prompt(dialect, schemas) }];
    wire.extend(entries.iter().map(Entry::to_wire));
    let hint = entries.iter().rev().find_map(|e| match e {
        Entry::User { text } => language_hint(text),
        _ => None,
    });
    if let (Some(hint), Some(last)) = (hint, wire.last_mut()) {
        if last.role == Role::User {
            last.content.push_str("\n\n");
            last.content.push_str(hint);
        }
    }
    wire
}

/// Why an Auto round did not run everything the last answer proposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoHold {
    /// [`MAX_AUTO_STEPS`] rounds since the user's message: nothing runs.
    StepLimit,
    /// A statement [`needs_confirmation`]: the ones before it run, it and
    /// the rest wait for the user.
    Destructive,
    /// A statement already failed in this transcript: nothing runs.
    Repeat,
}

/// What Auto mode does after an answer: run `run` (in order, stopping at
/// the first error) and report `hold`, if any.
#[derive(Debug, Default, PartialEq)]
pub struct AutoPlan {
    pub run: Vec<String>,
    pub hold: Option<AutoHold>,
}

/// The Auto-mode decision for the last answer of `entries`, after
/// `steps_done` rounds since the user's last message.
pub fn plan_auto(entries: &[Entry], steps_done: usize) -> AutoPlan {
    let sqls = match entries.last() {
        Some(Entry::Assistant { text, .. }) => sql_of(text),
        _ => Vec::new(),
    };
    if sqls.is_empty() {
        return AutoPlan::default();
    }
    if steps_done >= MAX_AUTO_STEPS {
        return AutoPlan { run: Vec::new(), hold: Some(AutoHold::StepLimit) };
    }
    let safe: Vec<String> = sqls.iter().take_while(|s| !needs_confirmation(s)).cloned().collect();
    if safe.iter().any(|q| repeats_failure(entries, q)) {
        return AutoPlan { run: Vec::new(), hold: Some(AutoHold::Repeat) };
    }
    let hold = (safe.len() < sqls.len()).then_some(AutoHold::Destructive);
    AutoPlan { run: safe, hold }
}

/// Save `conv` to the history file. The file is re-read first, so
/// conversations written meanwhile by another process (a second window,
/// `--ai`) survive. Returns the list as saved.
pub fn store_conversation(conv: Conversation) -> Vec<Conversation> {
    let mut list = load_history();
    upsert(&mut list, conv);
    save_history(&list);
    list
}

/// Remove a conversation from the history file (re-read first, like
/// [`store_conversation`]). Returns the list as saved.
pub fn delete_conversation(id: &str) -> Vec<Conversation> {
    let mut list = load_history();
    list.retain(|c| c.id != id);
    save_history(&list);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_normalizes_slashes_and_v1() {
        let mut c = AiConfig::default();
        c.base_url = "http://localhost:1234/v1/".into();
        assert_eq!(c.endpoint("models"), "http://localhost:1234/v1/models");
        c.base_url = "http://localhost:11434".into();
        assert_eq!(c.endpoint("chat/completions"), "http://localhost:11434/v1/chat/completions");
        c.base_url = "https://example.com/openai/v1".into();
        assert_eq!(c.endpoint("models"), "https://example.com/openai/v1/models");
    }

    #[test]
    fn legacy_ai_json_becomes_one_provider() {
        let (s, legacy) = AiSettings::parse(
            r#"{"base_url":"https://api.groq.com/openai/v1/","model":"llama-3.3-70b","mode":"auto"}"#,
        );
        assert!(legacy);
        assert_eq!(s.providers.len(), 1);
        assert_eq!(s.providers[0].name, "Groq");
        assert_eq!(s.mode, AiMode::Auto);
        let c = s.config();
        assert_eq!(c.model, "llama-3.3-70b");
        assert_eq!(c.endpoint("models"), "https://api.groq.com/openai/v1/models");
    }

    #[test]
    fn providers_round_trip_without_keys() {
        let mut a = Provider::from_preset(&PRESETS[0], &[]);
        a.api_key = "secret".into();
        let b = Provider::from_preset(&PRESETS[0], std::slice::from_ref(&a));
        assert_eq!(b.name, "OpenRouter 2");
        let s = AiSettings { active: b.id.clone(), providers: vec![a, b.clone()], mode: AiMode::Manual };
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("secret"));
        let (back, legacy) = AiSettings::parse(&json);
        assert!(!legacy);
        assert_eq!(back.active().unwrap().id, b.id);
        // An unknown active id falls back to the first provider.
        let s = AiSettings { active: "gone".into(), ..back };
        assert_eq!(s.active().unwrap().name, "OpenRouter");
        assert_eq!(AiSettings::default().config().base_url, "");
    }

    #[test]
    fn sse_parses_split_chunks_and_done() {
        let mut p = SseParser::default();
        let a = p.feed(b"data: {\"choices\":[{\"delta\":{\"content\":\"Hel");
        assert!(a.is_empty());
        let b = p.feed(b"lo\"}}]}\n\ndata: {\"choices\":[{\"delta\":{}}]}\n\ndata: [DONE]\n\n");
        assert_eq!(b, vec![SseItem::Delta("Hello".into()), SseItem::Done]);
    }

    #[test]
    fn sse_handles_utf8_split_and_errors() {
        let mut p = SseParser::default();
        let s = "data: {\"choices\":[{\"delta\":{\"content\":\"привет\"}}]}\n".as_bytes();
        let (x, y) = s.split_at(48);
        assert!(p.feed(x).is_empty());
        assert_eq!(p.feed(y), vec![SseItem::Delta("привет".into())]);
        assert_eq!(
            p.feed(b"data: {\"error\":{\"message\":\"model not found\"}}\n"),
            vec![SseItem::Error("model not found".into())]
        );
    }

    #[test]
    fn models_are_sorted_ids() {
        let body = r#"{"object":"list","data":[{"id":"qwen2.5-coder:7b"},{"id":"llama3.2"}]}"#;
        let ids: Vec<String> = parse_models(body).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["llama3.2", "qwen2.5-coder:7b"]);
    }

    #[test]
    fn models_tell_context_name_and_efforts() {
        let models = parse_models(
            r#"{"data":[
                {"id":"a/muse:free","name":"Meta: Muse (free)","context_length":1048576,"supported_parameters":[],
                 "reasoning":{"supported_efforts":["max","high","low"]}},
                {"id":"b/any","supported_parameters":[],"reasoning":{"supported_efforts":null}},
                {"id":"c/plain","supported_parameters":["temperature"]},
                {"id":"d","max_model_len":32768}]}"#,
        );
        let mut p = Provider::from_preset(&PRESETS[0], &[]);
        let mut pick = |id: &str, effort: &str| {
            p.model = id.into();
            p.effort = effort.into();
            p.learn(&models);
            (p.efforts(), p.effort.clone(), p.info.as_ref().and_then(|i| i.context))
        };
        let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(pick("a/muse:free", "low"), (own(&["low", "high", "max"]), "low".into(), Some(1048576)));
        assert_eq!(pick("a/muse:free", "medium").1, "", "unsupported effort is forgotten");
        assert_eq!(pick("b/any", "").0, all_efforts());
        assert_eq!(pick("c/plain", "high"), (Vec::new(), String::new(), None));
        assert_eq!(pick("d", "high"), (all_efforts(), "high".into(), Some(32768)));
        assert_eq!(pick("typed-by-hand", "high"), (all_efforts(), "high".into(), None));

        p.model = "a/muse:free".into();
        p.learn(&models);
        let mut s = AiSettings { active: p.id.clone(), providers: vec![p], mode: AiMode::Manual };
        assert_eq!(s.config().model_label(), "Muse (free)");
        s.providers[0].info = None;
        assert_eq!(s.config().model_label(), "muse:free");
    }

    #[test]
    fn effort_is_sent_the_way_the_server_reads_it() {
        let body = |base_url: &str, effort: &str| {
            let mut b = serde_json::json!({});
            AiConfig { base_url: base_url.into(), effort: effort.into(), ..Default::default() }.apply_effort(&mut b);
            b
        };
        assert_eq!(body("https://openrouter.ai/api/v1", ""), serde_json::json!({}));
        assert_eq!(
            body("https://openrouter.ai/api/v1", "low"),
            serde_json::json!({ "reasoning": { "effort": "low" } })
        );
        assert_eq!(body("https://api.openai.com/v1", "max"), serde_json::json!({ "reasoning_effort": "max" }));
    }

    #[test]
    fn usage_reads_cache_and_reasoning_outside_the_completion() {
        let parse = |s: &str| Usage::parse(&serde_json::from_str(s).unwrap()).unwrap();
        let u = parse(
            r#"{"usage":{"prompt_tokens":6659,"completion_tokens":54,"total_tokens":6713,
                "prompt_tokens_details":{"cached_tokens":2932,"cache_write_tokens":7},
                "completion_tokens_details":{"reasoning_tokens":39}}}"#,
        );
        assert_eq!((u.cache_read, u.cache_write, u.completion, u.reasoning), (2932, 7, 54, 39));
        let u = parse(
            r#"{"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":35,
                "completion_tokens_details":{"reasoning_tokens":20}}}"#,
        );
        assert_eq!((u.completion, u.reasoning), (25, 20));
    }

    #[test]
    fn splits_prose_code_charts_and_opens() {
        let b = blocks("Here:
```sql
SELECT 1;
```
Done.
```chart line x=day y=revenue title=\"Daily revenue\"
SELECT day, sum(total) AS revenue FROM orders GROUP BY day
```
```open
table public.orders
- diagram `public`
nonsense
```
```
SELECT 2");
        assert_eq!(b[0], Block::Text("Here:".into()));
        assert_eq!(b[1], Block::Code("SELECT 1;".into()));
        assert_eq!(b[2], Block::Text("Done.".into()));
        let Block::Chart { req, sql } = &b[3] else { panic!("{:?}", b[3]) };
        assert_eq!(req.kind, Some(crate::core::chart::ChartKind::Line));
        assert_eq!(req.ys, ["revenue"]);
        assert_eq!(req.title.as_deref(), Some("Daily revenue"));
        assert!(sql.starts_with("SELECT day"));
        assert_eq!(
            b[4],
            Block::Open(vec![
                OpenTarget::Table { schema: Some("public".into()), name: "orders".into() },
                OpenTarget::Diagram { schema: Some("public".into()) },
            ])
        );
        assert_eq!(b[5], Block::Code("SELECT 2".into()));
        assert_eq!(sql_of(&format!("```chart
SELECT 1
```
```sql
SELECT 2
```")), ["SELECT 2"]);
    }

    #[test]
    fn open_targets_and_table_lookup() {
        assert_eq!(OpenTarget::parse("collection shop.orders"), Some(OpenTarget::Table { schema: Some("shop".into()), name: "orders".into() }));
        assert_eq!(OpenTarget::parse("table users;"), Some(OpenTarget::Table { schema: None, name: "users".into() }));
        assert_eq!(OpenTarget::parse("diagram"), Some(OpenTarget::Diagram { schema: None }));
        assert_eq!(OpenTarget::parse("table"), None);
        let t = |schema: &str, name: &str| {
            Arc::new(TableMeta {
                name: name.into(),
                schema: schema.into(),
                kind: crate::core::model::NodeKind::Table,
                columns: Vec::new(),
                row_count: 0,
            })
        };
        let schemas = vec![
            SchemaMeta { name: "a".into(), tables: vec![t("a", "x")], views: vec![], functions: vec![] },
            SchemaMeta { name: "b".into(), tables: vec![t("b", "Orders")], views: vec![], functions: vec![] },
        ];
        assert_eq!(find_table(&schemas, None, "orders").unwrap().schema, "b");
        assert!(find_table(&schemas, Some("a"), "orders").is_none());
        assert!(find_table(&schemas, Some("B"), "ORDERS").is_some());
    }

    #[test]
    fn read_only_detection() {
        assert!(is_read_only("SELECT status, count(*) FROM orders GROUP BY 1"));
        assert!(is_read_only("WITH t AS (SELECT 1) SELECT * FROM t;"));
        assert!(!is_read_only("WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d"));
        assert!(!is_read_only("SELECT 1; SELECT 2"));
        assert!(!is_read_only("UPDATE t SET a = 1 WHERE id = 2"));
        assert!(is_read_only("db.orders.aggregate([{ $group: { _id: '$status', n: { $sum: 1 } } }])"));
        assert!(!is_read_only("db.orders.aggregate([{ $out: 'copy' }])"));
        assert!(!is_read_only("db.orders.insertOne({ a: 1 })"));
    }

    #[test]
    fn http_error_reads_both_shapes() {
        let s = reqwest::StatusCode::NOT_FOUND;
        assert!(http_error(s, r#"{"error":{"message":"no model"}}"#).ends_with("no model"));
        assert!(http_error(s, r#"{"error":"boom"}"#).ends_with("boom"));
    }

    #[test]
    fn confirmation_rules() {
        assert!(needs_confirmation("DROP TABLE t"));
        assert!(needs_confirmation("delete from orders"));
        assert!(!needs_confirmation("DELETE FROM orders WHERE id = 1"));
        assert!(needs_confirmation("UPDATE t SET a = 1"));
        assert!(needs_confirmation("ALTER TABLE t DROP COLUMN a"));
        assert!(!needs_confirmation("INSERT INTO t VALUES (1)"));
        assert!(!needs_confirmation("SELECT * FROM where_log"));
        assert!(needs_confirmation("db.orders.drop()"));
        assert!(needs_confirmation("db.orders.deleteMany({ })"));
        assert!(!needs_confirmation("db.orders.deleteMany({ status: 'old' })"));
        assert!(!needs_confirmation("db.orders.find({}).limit(5)"));
    }

    #[test]
    fn exec_entry_reaches_the_model_as_user_text() {
        let e = Entry::Exec { sql: "SELECT 1".into(), ok: false, outcome: "no such table: dual".into() };
        let w = e.to_wire();
        assert_eq!(w.role, Role::User);
        assert!(w.content.starts_with("[error]") && w.content.contains("no such table"));
    }

    #[test]
    fn sse_reads_usage_and_reasoning() {
        let mut p = SseParser::default();
        let got = p.feed(
            br#"data: {"choices":[{"delta":{"reasoning_content":"hm"}}],"usage":null}
data: {"choices":[{"delta":{"content":"","reasoning":"so","reasoning_content":"so"}}]}
data: {"choices":[{"delta":{"content":"Hi","reasoning":"."}}]}
data: {"choices":[],"usage":{"prompt_tokens":1240,"completion_tokens":860,"completion_tokens_details":{"reasoning_tokens":300}}}
data: [DONE]
"#,
        );
        let usage = Usage { prompt: Some(1240), completion: 860, reasoning: 300, ..Default::default() };
        assert_eq!(
            got,
            vec![
                SseItem::Reasoning("hm".into()),
                SseItem::Reasoning("so".into()),
                SseItem::Reasoning(".".into()),
                SseItem::Delta("Hi".into()),
                SseItem::Usage(usage),
                SseItem::Done
            ]
        );
    }

    #[test]
    fn meter_counts_speed_and_estimates_without_usage() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let mut m = Meter::new(t0);
        assert_eq!(m.stats(t0), None);
        for ms in [3000, 4000, 5000] {
            m.token(at(ms), false);
        }
        let s = m.stats(at(6000)).unwrap();
        assert_eq!((s.prompt, s.completion, s.estimated, s.first_ms), (None, 3, true, Some(3000)));
        assert_eq!((s.speed, s.total_ms, s.context()), (Some(1.5), Some(6000), None));

        // Hidden reasoning ran before the first token: not part of the speed.
        m.usage = Some(Usage { prompt: Some(10), completion: 100, reasoning: 20, ..Default::default() });
        let s = m.stats(at(6000)).unwrap();
        assert_eq!((s.prompt, s.completion, s.estimated, s.speed), (Some(10), 100, false, Some(40.)));

        // A single burst has no speed.
        let mut m = Meter::new(t0);
        m.token(at(500), false);
        assert_eq!(m.stats(at(6000)).unwrap().speed, None);
    }

    #[test]
    fn totals_add_up_and_stay_marked_as_estimates() {
        let answer = |prompt, completion, estimated| Entry::Assistant {
            text: "x".into(),
            stats: Some(AnswerStats { prompt, completion, estimated, speed: Some(9.), ..Default::default() }),
            reasoning: None,
        };
        assert_eq!(total_stats(&[Entry::User { text: "q".into() }]), None);
        let t = total_stats(&[answer(Some(10), 5, false), answer(Some(20), 7, false)]).unwrap();
        assert_eq!((t.prompt, t.completion, t.estimated, t.speed), (Some(30), 12, false, None));
        let t = total_stats(&[answer(Some(10), 5, false), answer(None, 7, true)]).unwrap();
        assert_eq!((t.prompt, t.completion, t.estimated), (Some(10), 12, true));
    }

    #[test]
    fn old_history_without_stats_loads() {
        let e: Entry = serde_json::from_str(r#"{"kind":"assistant","text":"hi"}"#).unwrap();
        assert_eq!(e, Entry::Assistant { text: "hi".into(), stats: None, reasoning: None });
    }

    #[test]
    fn reasoning_is_kept_but_not_sent_back() {
        let mut reasoning = None;
        for piece in ["the user ", "wants orders"] {
            Reasoning::push(&mut reasoning, piece, Instant::now());
        }
        assert_eq!(reasoning.as_ref().unwrap().text, "the user wants orders");
        let w = Entry::Assistant { text: "ok".into(), stats: None, reasoning }.to_wire();
        assert_eq!(w.content, "ok");
    }

    /// A server that refuses `stream_options` gets the request again without it.
    #[test]
    fn stream_retries_without_stream_options() {
        use std::io::{BufRead, BufReader, Read, Write};
        runtime::init();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}/v1", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let replies = [
                ("400 Bad Request", r#"{"error":{"message":"Unknown field: stream_options"}}"#),
                ("200 OK", "data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\ndata: [DONE]\n\n"),
            ];
            replies.map(|(status, reply)| {
                let (mut sock, _) = listener.accept().unwrap();
                let mut r = BufReader::new(sock.try_clone().unwrap());
                let mut len = 0;
                loop {
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = n.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                write!(
                    sock,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
                serde_json::from_slice::<serde_json::Value>(&body).unwrap()
            })
        });
        let cfg = AiConfig { base_url, model: "m".into(), ..Default::default() };
        let mut rx = stream_chat(cfg, Vec::new());
        assert_eq!(rx.blocking_recv(), Some(AiEvent::Delta("Hi".into())));
        assert!(matches!(
            rx.blocking_recv(),
            Some(AiEvent::Usage(AnswerStats { completion: 1, estimated: true, .. }))
        ));
        assert_eq!(rx.blocking_recv(), Some(AiEvent::Done));
        let [first, second] = server.join().unwrap();
        assert_eq!(first["stream_options"]["include_usage"], true);
        assert!(second.get("stream_options").is_none() && second.get("temperature").is_some());
    }

    #[test]
    fn history_round_trips_and_titles() {
        let entries = vec![
            Entry::User { text: "create   20\norders please".into() },
            Entry::Assistant {
                text: "```sql\nSELECT 1\n```".into(),
                stats: Some(AnswerStats { prompt: Some(1240), completion: 860, speed: Some(42.5), ..Default::default() }),
                reasoning: Some(Reasoning { text: "one query".into(), ms: 4200 }),
            },
            Entry::Exec { sql: "SELECT 1".into(), ok: true, outcome: "1 row(s)".into() },
        ];
        let c = Conversation { id: "a".into(), title: Conversation::derive_title(&entries), updated: 1, entries };
        assert_eq!(c.title, "create 20 orders please");
        let json = serde_json::to_string(&vec![c.clone()]).unwrap();
        let back: Vec<Conversation> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, vec![c.clone()]);
        let mut list = vec![c.clone()];
        upsert(&mut list, Conversation { updated: 2, ..c });
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].updated, 2);
    }

    #[test]
    fn describes_result_sets_and_errors() {
        use crate::core::model::{ColumnKind, ColumnMeta, Value};
        let col = |n: &str| ColumnMeta {
            name: n.into(),
            type_: "int".into(),
            nullable: true,
            primary_key: false,
            auto_increment: false,
            has_default: false,
            kind: ColumnKind::Text,
        };
        let page = QueryPage {
            columns: vec![col("id"), col("n")],
            rows: (0..25).map(|i| vec![Value::Int(i), Value::Null]).collect(),
            rows_affected: 0,
            truncated: false,
            elapsed_ms: 3,
        };
        let (ok, t) = describe_outcome(&Ok(page));
        assert!(ok);
        assert!(t.starts_with("25 row(s)"));
        assert!(t.contains("id\tn\n0\tnull"));
        assert!(t.ends_with("… 5 more row(s)"));
        let (ok, t) = describe_outcome(&Err(DbError::new("query failed: boom")));
        assert!(!ok && t.ends_with("boom"));
    }

    #[test]
    fn detects_repeated_failures() {
        let entries = vec![Entry::Exec {
            sql: "SELECT rnd()
FROM t;".into(),
            ok: false,
            outcome: "no such function: rnd".into(),
        }];
        assert!(repeats_failure(&entries, "select  rnd() from t"));
        assert!(!repeats_failure(&entries, "SELECT random() FROM t"));
    }

    #[test]
    fn trailing_drop_in_a_block_needs_confirmation() {
        let block = "CREATE TEMPORARY TABLE temp_dual AS SELECT 1;\n\nINSERT INTO orders SELECT * FROM temp_dual;\nDROP TABLE temp_dual;";
        assert!(needs_confirmation(block));
        assert_eq!(split_statements(block).len(), 3);
        assert_eq!(
            split_statements("INSERT INTO t VALUES ('a;b'); -- x;\nSELECT 1"),
            vec!["INSERT INTO t VALUES ('a;b')", "-- x;\nSELECT 1"]
        );
    }

    #[test]
    fn repeat_guard_matches_the_logged_session() {
        let sql = "CREATE TEMPORARY TABLE temp_dual AS SELECT employee_id FROM dual;\n\nDROP TABLE temp_dual;";
        let entries = vec![Entry::Exec { sql: sql.into(), ok: false, outcome: "no such table: dual".into() }];
        assert!(repeats_failure(&entries, sql));
    }

    #[test]
    fn russian_gets_a_language_hint() {
        assert!(language_hint("создай 20 заказов").is_some());
        assert!(language_hint("create 20 orders").is_none());
        assert!(language_hint("SELECT * FROM orders — почему пусто?").is_some());
    }

    fn answer(sqls: &[&str]) -> Entry {
        let text = sqls.iter().map(|s| format!("```sql\n{s}\n```\n")).collect::<String>();
        Entry::Assistant { text, stats: None, reasoning: None }
    }

    #[test]
    fn auto_plan_runs_up_to_the_first_destructive_statement() {
        let e = vec![answer(&["SELECT 1", "DELETE FROM t", "SELECT 2"])];
        let p = plan_auto(&e, 0);
        assert_eq!(p.run, vec!["SELECT 1"]);
        assert_eq!(p.hold, Some(AutoHold::Destructive));
        assert_eq!(plan_auto(&[answer(&["DROP TABLE t"])], 0).run, Vec::<String>::new());
    }

    #[test]
    fn auto_plan_stops_on_step_limit_repeats_and_plain_text() {
        let e = vec![answer(&["SELECT 1"])];
        assert_eq!(plan_auto(&e, MAX_AUTO_STEPS).hold, Some(AutoHold::StepLimit));
        assert_eq!(plan_auto(&[Entry::Assistant { text: "hi".into(), stats: None, reasoning: None }], 0), AutoPlan::default());
        let e = vec![
            Entry::Exec { sql: "SELECT 1;".into(), ok: false, outcome: "boom".into() },
            answer(&["select   1"]),
        ];
        let p = plan_auto(&e, 1);
        assert!(p.run.is_empty());
        assert_eq!(p.hold, Some(AutoHold::Repeat));
    }

    #[test]
    fn prompt_allows_several_statements_per_answer() {
        // Without it models send one query per reply and spend an Auto
        // round on each (12 day-3 queries hit MAX_AUTO_STEPS halfway).
        assert!(system_prompt(None, &[]).contains("several ```sql blocks"));
    }

    #[test]
    fn wire_nudges_only_a_trailing_user_message() {
        let user = Entry::User { text: "покажи товары".into() };
        let w = wire(None, &[], &[user.clone()]);
        assert_eq!(w[0].role, Role::System);
        assert!(w[1].content.ends_with("(Отвечай на русском языке.)"));
        let w = wire(None, &[], &[user, Entry::Assistant { text: "ok".into(), stats: None, reasoning: None }]);
        assert!(!w.iter().any(|m| m.content.contains("Отвечай")));
    }
}
