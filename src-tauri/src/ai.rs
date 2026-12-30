//! OpenAI-compatible chat client. Works with NVIDIA NIM and any provider that speaks
//! the /chat/completions API (OpenAI, OpenRouter, Groq, Together, Ollama, LM Studio).
use crate::db::{self, Db};
use crate::error::{AppError, Result, msg};
use crate::model::AiSettings;
use crate::secrets;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::time::Duration;

pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        // No total timeout: AI answers stream in and can take minutes. A silent connection is cut after 60 s.
        .read_timeout(Duration::from_secs(60))
        .connect_timeout(Duration::from_secs(15))
        .user_agent(concat!("CareerAgent/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("http client")
}

/// Reads the key on a blocking thread. macOS may show a Keychain prompt; the app keeps running meanwhile.
pub async fn key_async() -> Result<String> {
    tokio::task::spawn_blocking(key).await.map_err(|_| msg("Reading the key failed."))?
}

pub fn key() -> Result<String> {
    secrets::get(secrets::AI_KEY)?.filter(|k| !k.trim().is_empty()).ok_or(AppError::NoKey)
}

fn endpoint(cfg: &AiSettings, path: &str) -> String {
    format!("{}/{}", cfg.base_url.trim_end_matches('/'), path)
}

/// Adds the key the way the provider expects. Anthropic's OpenAI-compatible API takes the usual bearer key for chat,
/// but its model list wants its own headers, so send both.
fn auth(req: reqwest::RequestBuilder, cfg: &AiSettings, key: &str) -> reqwest::RequestBuilder {
    let req = req.bearer_auth(key);
    if cfg.base_url.contains("api.anthropic.com") {
        req.header("x-api-key", key).header("anthropic-version", "2023-06-01")
    } else {
        req
    }
}

/// Model ids from a /models answer: OpenAI's {"data": [...]}, a bare list (Together), or Gemini's "models/..." names.
pub fn model_ids(v: &Value) -> Vec<String> {
    let list = v["data"].as_array().or_else(|| v.as_array()).or_else(|| v["models"].as_array());
    let mut ids: Vec<String> = list
        .map(|a| a.iter().filter_map(|m| m["id"].as_str().or_else(|| m["name"].as_str()).or_else(|| m.as_str()).map(|s| s.trim_start_matches("models/").to_string())).collect())
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    ids
}

/// Lists the models the key can use. Used by "Test connection".
pub async fn list_models(http: &reqwest::Client, cfg: &AiSettings, key: &str) -> Result<Vec<String>> {
    let res = auth(http.get(endpoint(cfg, "models")), cfg, key).send().await?;
    let status = res.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(msg("The provider rejected this key. Check it and try again."));
    }
    if !status.is_success() {
        return Err(msg(format!("The provider answered with status {status}.")));
    }
    let v: Value = res.json().await?;
    Ok(model_ids(&v))
}

pub async fn tokens_this_month(db: &Db) -> Result<i64> {
    let start = chrono::Utc::now().format("%Y-%m-01").to_string();
    let n: Option<i64> = sqlx::query_scalar(
        "SELECT SUM(prompt_tokens + completion_tokens) FROM ai_usage WHERE ts >= ?",
    )
    .bind(start)
    .fetch_one(db)
    .await?;
    Ok(n.unwrap_or(0))
}

/// At most two AI requests run at once, and background ranking may use only one of them,
/// so anything the user clicks always gets a slot right away.
static ALL_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
static BACKGROUND_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

pub fn is_background(task: &str) -> bool {
    task == "match"
}

/// What a model turned out not to accept, learned from the provider's own error messages and remembered per model
/// (in memory and on disk), so the next request is right the first time.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Quirks {
    /// "max_tokens", "max_completion_tokens" or "none".
    pub token_param: Option<String>,
    pub no_temperature: bool,
    pub no_stream_options: bool,
    /// The model thinks before answering and once used its whole answer on that: ask it to think less and give
    /// it room. Learned from an empty answer, remembered per model.
    #[serde(default)]
    pub thinks: bool,
    /// The provider refuses these thinking controls; leave them out.
    #[serde(default)]
    pub no_reasoning_effort: bool,
    #[serde(default)]
    pub no_template_kwargs: bool,
}

const QUIRKS_KEY: &str = "ai_model_quirks";
static QUIRKS: std::sync::LazyLock<std::sync::Mutex<Option<std::collections::HashMap<String, Quirks>>>> = std::sync::LazyLock::new(|| std::sync::Mutex::new(None));

fn quirk_key(cfg: &AiSettings) -> String {
    format!("{}|{}", cfg.base_url.trim_end_matches('/'), cfg.model)
}

async fn quirks_for(db: &Db, cfg: &AiSettings) -> Quirks {
    let loaded = QUIRKS.lock().ok().and_then(|g| g.clone());
    let map = match loaded {
        Some(m) => m,
        None => {
            let m: std::collections::HashMap<String, Quirks> = db::get(db, QUIRKS_KEY).await.ok().flatten().unwrap_or_default();
            if let Ok(mut g) = QUIRKS.lock() {
                *g = Some(m.clone());
            }
            m
        }
    };
    map.get(&quirk_key(cfg)).cloned().unwrap_or_default()
}

async fn remember_quirks(db: &Db, cfg: &AiSettings, q: &Quirks) {
    let snapshot = {
        let Ok(mut g) = QUIRKS.lock() else { return };
        let m = g.get_or_insert_with(Default::default);
        m.insert(quirk_key(cfg), q.clone());
        m.clone()
    };
    let _ = db::set(db, QUIRKS_KEY, &snapshot).await;
}

/// Which parameter carries the answer-length limit for this request.
pub fn token_param(cfg: &AiSettings, q: &Quirks) -> String {
    match cfg.token_param.as_str() {
        "max_tokens" | "max_completion_tokens" | "none" => cfg.token_param.clone(),
        _ => q.token_param.clone().unwrap_or_else(|| "max_tokens".into()),
    }
}

/// The chat request body, shaped to what this model accepts.
pub fn request_body(cfg: &AiSettings, q: &Quirks, system: &str, user: &str, max_tokens: u32) -> Value {
    // A thinking model: switch thinking off where the model has a switch ("/no_think" for Nemotron and Qwen, the
    // chat template flag for vLLM and NVIDIA NIM, low effort for OpenAI-style APIs), and leave room for whatever
    // thinking it still does before the answer.
    let system = if q.thinks { format!("/no_think\n{system}") } else { system.to_string() };
    let max_tokens = if q.thinks { (max_tokens * 4).clamp(4096, 16000) } else { max_tokens };
    let mut body = json!({
        "model": cfg.model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ],
        "stream": true,
    });
    if q.thinks && !q.no_reasoning_effort {
        body["reasoning_effort"] = json!("low");
    }
    if q.thinks && !q.no_template_kwargs {
        body["chat_template_kwargs"] = json!({"enable_thinking": false, "thinking": false});
    }
    if !q.no_temperature {
        body["temperature"] = json!(0.1);
    }
    if !q.no_stream_options {
        body["stream_options"] = json!({"include_usage": true});
    }
    match token_param(cfg, q).as_str() {
        "none" => {}
        p => body[p] = json!(max_tokens),
    }
    body
}

/// Reads a provider's "unsupported parameter" error and adjusts. Returns false when there's nothing to adjust, so the
/// error is shown as it is. A limit chosen by hand in Settings is never changed.
pub fn adapt(cfg: &AiSettings, q: &mut Quirks, error: &str) -> bool {
    let e = error.to_lowercase();
    let unsupported = ["unsupported", "not supported", "unrecognized", "unknown", "not allowed", "extra inputs", "invalid", "does not support", "isn't supported"].iter().any(|w| e.contains(w));
    if !unsupported {
        return false;
    }
    let auto = !matches!(cfg.token_param.as_str(), "max_tokens" | "max_completion_tokens" | "none");
    let current = token_param(cfg, q);
    if auto && e.contains("max_completion_tokens") && current != "max_completion_tokens" && (e.contains("max_tokens") || e.contains("use")) {
        q.token_param = Some("max_completion_tokens".into());
        return true;
    }
    if auto && current == "max_completion_tokens" && e.contains("max_completion_tokens") {
        q.token_param = Some("max_tokens".into());
        return true;
    }
    if auto && current == "max_tokens" && e.contains("max_tokens") {
        q.token_param = Some("none".into());
        return true;
    }
    if e.contains("temperature") && !q.no_temperature {
        q.no_temperature = true;
        return true;
    }
    if e.contains("stream_options") && !q.no_stream_options {
        q.no_stream_options = true;
        return true;
    }
    if e.contains("reasoning_effort") && !q.no_reasoning_effort {
        q.no_reasoning_effort = true;
        return true;
    }
    if (e.contains("chat_template_kwargs") || e.contains("enable_thinking")) && !q.no_template_kwargs {
        q.no_template_kwargs = true;
        return true;
    }
    false
}

pub struct Ai<'a> {
    pub db: &'a Db,
    pub http: &'a reqwest::Client,
    pub cfg: AiSettings,
    pub key: String,
}

impl<'a> Ai<'a> {
    /// Streams the answer so long replies never hit a timeout, and reports how many characters have arrived.
    pub async fn chat_stream(&self, task: &str, system: &str, user: &str, max_tokens: u32, on_progress: &(dyn Fn(usize) + Send + Sync)) -> Result<String> {
        if self.cfg.monthly_token_limit > 0
            && tokens_this_month(self.db).await? as u64 >= self.cfg.monthly_token_limit
        {
            return Err(AppError::Limit);
        }
        let _bg = if is_background(task) { Some(BACKGROUND_SLOT.acquire().await.map_err(|_| msg("AI queue closed"))?) } else { None };
        let _slot = ALL_SLOTS.acquire().await.map_err(|_| msg("AI queue closed"))?;
        let started = std::time::Instant::now();
        let mut quirks = quirks_for(self.db, &self.cfg).await;
        let mut attempt = 0;
        let mut adapted = 0;
        let mut res = loop {
            let body = request_body(&self.cfg, &quirks, system, user, max_tokens);
            let res = auth(self.http.post(endpoint(&self.cfg, "chat/completions")), &self.cfg, &self.key).json(&body).send().await
                .map_err(|e| msg(format!("Could not reach the AI provider: {}", friendly(&e))))?;
            // Rate limits and provider hiccups: wait as long as the provider asks (or back off), then retry.
            if (res.status().as_u16() == 429 || res.status().is_server_error()) && attempt < 5 {
                attempt += 1;
                let wait = res.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(5u64 * 2u64.pow(attempt - 1)).min(60);
                tracing::warn!(task, status = res.status().as_u16(), wait, attempt, "provider busy, retrying");
                tokio::time::sleep(Duration::from_secs(wait)).await;
                continue;
            }
            // A parameter this model doesn't take (max_tokens on newer OpenAI models, temperature on reasoning
            // models): adjust to what the error asks for, remember it for this model, and send again.
            if res.status().as_u16() == 400 && adapted < 4 {
                let text = res.text().await.unwrap_or_default();
                if adapt(&self.cfg, &mut quirks, &text) {
                    adapted += 1;
                    tracing::info!(task, model = %self.cfg.model, ?quirks, "adjusted the request to what the model accepts");
                    remember_quirks(self.db, &self.cfg, &quirks).await;
                    continue;
                }
                return Err(msg(format!("AI provider error 400 Bad Request: {}", text.chars().take(240).collect::<String>())));
            }
            break res;
        };
        let status = res.status();
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(msg("The AI provider rejected your key. Update it in Settings."));
        }
        if status.as_u16() == 404 {
            return Err(msg(format!("The provider does not offer the model \"{}\". Pick another model in Settings.", self.cfg.model)));
        }
        if !status.is_success() {
            let text = res.text().await.unwrap_or_default();
            if status.as_u16() == 429 {
                return Err(msg("Your AI provider's rate limit was reached. The agent will try again on the next scan."));
            }
            return Err(msg(format!("AI provider error {status}: {}", text.chars().take(200).collect::<String>())));
        }
        let mut content = String::new();
        let mut reasoning = 0usize;
        let mut buf = String::new();
        let (mut pt, mut ct) = (None, None);
        let mut done = false;
        while !done {
            let chunk = res.chunk().await.map_err(|e| msg(format!("The AI provider stopped responding: {}", friendly(&e))))?;
            let Some(chunk) = chunk else { break };
            buf.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(nl) = buf.find('\n') {
                let line: String = buf.drain(..=nl).collect();
                let line = line.trim();
                let Some(data) = line.strip_prefix("data:") else { continue };
                let data = data.trim();
                if data == "[DONE]" {
                    done = true;
                    break;
                }
                let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
                let delta = &v["choices"][0]["delta"];
                // Reasoning models stream their thinking separately. It is shown as progress but never parsed.
                for field in ["reasoning_content", "reasoning"] {
                    if let Some(r) = delta[field].as_str() {
                        reasoning += r.len();
                        on_progress(content.len() + reasoning);
                    }
                }
                if let Some(piece) = delta["content"].as_str() {
                    content.push_str(piece);
                    on_progress(content.len() + reasoning);
                } else if let Some(full) = v["choices"][0]["message"]["content"].as_str() {
                    content.push_str(full);
                }
                if let Some(u) = v["usage"].as_object() {
                    pt = u.get("prompt_tokens").and_then(|x| x.as_i64());
                    ct = u.get("completion_tokens").and_then(|x| x.as_i64());
                }
            }
        }
        // Some providers ignore "stream" and send one JSON body.
        if content.is_empty() && !buf.trim().is_empty() {
            if let Ok(v) = serde_json::from_str::<Value>(buf.trim()) {
                content = v["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_string();
                pt = v["usage"]["prompt_tokens"].as_i64();
                ct = v["usage"]["completion_tokens"].as_i64();
            }
        }
        if content.trim().is_empty() && reasoning > 0 && !quirks.thinks {
            // It thought until it ran out of room. Learn that about this model and ask once more, with thinking
            // switched off where possible and room to spare.
            tracing::info!(task, model = %self.cfg.model, reasoning_chars = reasoning, "thinking model: asking again with thinking off and more room");
            quirks.thinks = true;
            remember_quirks(self.db, &self.cfg, &quirks).await;
            drop(_slot);
            drop(_bg);
            return Box::pin(self.chat_stream(task, system, user, max_tokens, on_progress)).await;
        }
        if content.trim().is_empty() {
            tracing::warn!(task, model = %self.cfg.model, reasoning_chars = reasoning, "empty answer");
            return Err(msg(if reasoning > 0 {
                "This model kept thinking and gave no answer, even with thinking turned down. Pick another model in Settings."
            } else {
                "The AI provider sent an empty answer. Try again, or pick another model in Settings."
            }));
        }
        let pt = pt.unwrap_or((system.len() + user.len()) as i64 / 4);
        let ct = ct.unwrap_or(content.len() as i64 / 4);
        tracing::info!(task, model = %self.cfg.model, ms = started.elapsed().as_millis() as u64, prompt_tokens = pt, completion_tokens = ct, reasoning_chars = reasoning, "ai call finished");
        sqlx::query("INSERT INTO ai_usage (ts, task, prompt_tokens, completion_tokens) VALUES (?, ?, ?, ?)")
            .bind(db::now())
            .bind(task)
            .bind(pt)
            .bind(ct)
            .execute(self.db)
            .await?;
        Ok(content)
    }

    /// Asks for JSON, validates it against `T`, and retries once with the parse error.
    pub async fn chat_json<T: DeserializeOwned>(&self, task: &str, system: &str, user: &str, max_tokens: u32) -> Result<T> {
        self.chat_json_progress(task, system, user, max_tokens, &|_| {}).await
    }

    pub async fn chat_json_progress<T: DeserializeOwned>(&self, task: &str, system: &str, user: &str, max_tokens: u32, on_progress: &(dyn Fn(usize) + Send + Sync)) -> Result<T> {
        let sys = format!("{system}\nReply with one JSON object only. No prose, no code fences.");
        let first = self.chat_stream(task, &sys, user, max_tokens, on_progress).await?;
        match parse_json::<T>(&first) {
            Ok(v) => Ok(v),
            Err(e) => {
                let retry = format!("{user}\n\nYour previous reply could not be parsed ({e}). Reply again with only the JSON object.");
                let preview: String = first.chars().take(160).collect::<String>().replace('\n', " ");
                tracing::warn!(task, model = %self.cfg.model, "AI reply was not valid JSON, retrying: {e}. Reply began: {preview}");
                let second = self.chat_stream(task, &sys, &retry, max_tokens, on_progress).await?;
                parse_json::<T>(&second).map_err(|_| {
                    msg(format!("The model \"{}\" did not answer in the format Career Agent needs. Choose a chat model such as meta/llama-3.3-70b-instruct in Settings.", self.cfg.model))
                })
            }
        }
    }
}

fn friendly(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "no response for 60 seconds".into()
    } else if e.is_connect() {
        "no connection. Check your internet".into()
    } else {
        e.to_string()
    }
}

/// Models that cannot hold a conversation (translation, embeddings, speech, vision, safety filters).
pub fn is_chat_model(id: &str) -> bool {
    const NOT_CHAT: &[&str] = &[
        "translate", "embed", "rerank", "retriever", "guard", "safety", "riva", "parakeet", "canary", "whisper", "asr", "tts",
        "fastpitch", "vision", "vlm", "neva", "vila", "kosmos", "paligemma", "deplot", "clip", "ocr", "detector", "reward",
        "cosmos", "sdxl", "flux", "stable-diffusion", "diffusion", "audio", "speech", "content-safety", "topic-control",
        "starcoder", "codellama", "codegemma", "coder", "gliner", "pii", "calibration", "decider",
    ];
    let l = id.to_lowercase();
    !NOT_CHAT.iter().any(|w| l.contains(w))
}

/// Picks the best chat model the key offers for structured resume and job work.
pub fn recommend_model(available: &[String]) -> Option<String> {
    // The best match by provider-agnostic preference: exact names first, then names containing a preferred one.
    let usable: Vec<&String> = available.iter().filter(|a| is_chat_model(a) && !a.to_lowercase().contains("reasoning") && !a.to_lowercase().contains("thinking")).collect();
    for p in crate::providers::GOOD_MODELS {
        if let Some(m) = usable.iter().find(|a| a.as_str() == *p) {
            return Some(m.to_string());
        }
    }
    for p in crate::providers::GOOD_MODELS {
        // Shortest match: "gpt-4.1-mini" over "gpt-4.1-mini-2025-04-14".
        if let Some(m) = usable.iter().filter(|a| a.to_lowercase().contains(p)).min_by_key(|a| a.len()) {
            return Some(m.to_string());
        }
    }
    let chat: Vec<&String> = available.iter().filter(|a| is_chat_model(a)).collect();
    let fast = |a: &&&String| !a.to_lowercase().contains("reasoning");
    let pick = |pat: &str| chat.iter().filter(fast).find(|a| a.to_lowercase().contains(pat)).map(|s| s.to_string());
    pick("llama-3.3-70b")
        .or_else(|| pick("70b-instruct"))
        .or_else(|| pick("lightning"))
        .or_else(|| pick("flash"))
        .or_else(|| pick("-it"))
        .or_else(|| pick("instruct"))
        .or_else(|| chat.first().map(|s| s.to_string()))
}

/// Removes reasoning text some models put before the answer.
fn strip_thinking(s: &str) -> &str {
    match s.rfind("</think>") {
        Some(i) => &s[i + "</think>".len()..],
        None => s,
    }
}

pub fn parse_json<T: DeserializeOwned>(s: &str) -> std::result::Result<T, serde_json::Error> {
    let s = strip_thinking(s);
    let start = s.find('{').unwrap_or(0);
    let end = s.rfind('}').map(|i| i + 1).unwrap_or(s.len());
    let slice = if start < end { &s[start..end] } else { s };
    // Models often write null for unknown fields; drop nulls so serde defaults apply.
    let mut v: Value = serde_json::from_str(slice)?;
    strip_nulls(&mut v);
    serde_json::from_value(v)
}

fn strip_nulls(v: &mut Value) {
    match v {
        Value::Object(map) => {
            map.retain(|_, x| !x.is_null());
            map.values_mut().for_each(strip_nulls);
        }
        Value::Array(items) => {
            items.retain(|x| !x.is_null());
            items.iter_mut().for_each(strip_nulls);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn adapts_to_what_the_model_accepts() {
        let cfg = AiSettings { model: "gpt-5-mini".into(), ..Default::default() };
        let mut q = Quirks::default();
        let b = request_body(&cfg, &q, "s", "u", 900);
        assert_eq!((b["max_tokens"].as_u64(), b["temperature"].is_null()), (Some(900), false));
        // OpenAI's own words for newer models.
        assert!(adapt(&cfg, &mut q, r#"{"error":{"message":"Unsupported parameter: 'max_tokens' is not supported with this model. Use 'max_completion_tokens' instead.","type":"invalid_request_error","param":"max_tokens","code":"unsupported_parameter"}}"#));
        let b = request_body(&cfg, &q, "s", "u", 900);
        assert!(b["max_tokens"].is_null());
        assert_eq!(b["max_completion_tokens"].as_u64(), Some(900));
        assert!(adapt(&cfg, &mut q, r#"{"error":{"message":"Unsupported value: 'temperature' does not support 0.1 with this model. Only the default (1) value is supported.","param":"temperature","code":"unsupported_value"}}"#));
        assert!(request_body(&cfg, &q, "s", "u", 900)["temperature"].is_null());
        // An error that isn't about parameters is left alone.
        assert!(!adapt(&cfg, &mut q, "The model `gpt-9` does not exist"));
        // A provider that takes no limit at all ends at sending none.
        let mut q2 = Quirks::default();
        assert!(adapt(&cfg, &mut q2, "Extra inputs are not permitted: max_tokens"));
        assert!(request_body(&cfg, &q2, "s", "u", 900).as_object().unwrap().keys().all(|k| !k.contains("max")));
    }

    #[test]
    fn a_limit_chosen_in_settings_is_used_as_is() {
        for (p, key) in [("max_completion_tokens", Some("max_completion_tokens")), ("max_tokens", Some("max_tokens")), ("none", None)] {
            let cfg = AiSettings { token_param: p.into(), ..Default::default() };
            let mut q = Quirks::default();
            let b = request_body(&cfg, &q, "s", "u", 500);
            let keys: Vec<&String> = b.as_object().unwrap().keys().filter(|k| k.starts_with("max")).collect();
            assert_eq!(keys.first().map(|k| k.as_str()), key);
            // And the error doesn't override the user's choice.
            assert!(!adapt(&cfg, &mut q, "Unsupported parameter: 'max_tokens' is not supported with this model. Use 'max_completion_tokens' instead.") || p == "none");
        }
    }

    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A tiny OpenAI-compatible server. `stream` sends SSE chunks slowly; otherwise one JSON body.
    async fn fake_provider(stream: bool) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let _ = sock.read(&mut buf).await;
            if stream {
                sock.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n").await.unwrap();
                for piece in ["{\\\"sco", "re\\\": 9", "1}"] {
                    let line = format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{piece}\"}}}}]}}\n\n");
                    sock.write_all(line.as_bytes()).await.unwrap();
                    tokio::time::sleep(Duration::from_millis(150)).await;
                }
                sock.write_all(b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":5}}\n\ndata: [DONE]\n\n").await.unwrap();
            } else {
                let body = r#"{"choices":[{"message":{"content":"{\"score\": 77}"}}],"usage":{"prompt_tokens":3,"completion_tokens":4}}"#;
                let head = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                sock.write_all(head.as_bytes()).await.unwrap();
                sock.write_all(body.as_bytes()).await.unwrap();
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn picks_a_chat_model() {
        let list: Vec<String> = ["nvidia/riva-translate-4b-instruct-v2", "nvidia/nv-embedqa-e5-v5", "meta/llama-3.1-8b-instruct", "meta/llama-3.3-70b-instruct"].iter().map(|s| s.to_string()).collect();
        assert_eq!(recommend_model(&list).as_deref(), Some("meta/llama-3.3-70b-instruct"));
        let list: Vec<String> = ["nvidia/riva-translate-4b-instruct-v2", "some/new-chat-instruct"].iter().map(|s| s.to_string()).collect();
        assert_eq!(recommend_model(&list).as_deref(), Some("some/new-chat-instruct"));
        let list: Vec<String> = ["bigcode/starcoder2-15b", "fastino/gliner2-pii", "google/gemma-3-12b-it", "nvidia/nemotron-3-nano-omni-30b-a3b-reasoning", "nvidia/nemotron-3.5-lightning-30b-a3b"].iter().map(|s| s.to_string()).collect();
        assert_eq!(recommend_model(&list).as_deref(), Some("nvidia/nemotron-3.5-lightning-30b-a3b"));
        assert!(!is_chat_model("nvidia/riva-translate-4b-instruct-v2"));
    }

    #[test]
    fn nulls_become_defaults() {
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct E { location: String, bullets: Vec<String> }
        #[derive(serde::Deserialize)]
        struct W { experience: Vec<E> }
        let w: W = parse_json(r#"{"experience":[{"location":null,"bullets":["a",null]}]}"#).unwrap();
        assert_eq!(w.experience[0].location, "");
        assert_eq!(w.experience[0].bullets, vec!["a".to_string()]);
    }

    #[test]
    fn thinking_models_are_asked_to_think_less() {
        let cfg = AiSettings { model: "nvidia/nemotron-3.5-lightning-30b-a3b".into(), ..Default::default() };
        let mut q = Quirks { thinks: true, ..Default::default() };
        let b = request_body(&cfg, &q, "Fill the form.", "Q", 1000);
        assert!(b["messages"][0]["content"].as_str().unwrap().starts_with("/no_think\n"));
        assert_eq!(b["reasoning_effort"], "low");
        assert_eq!(b["chat_template_kwargs"]["enable_thinking"], false);
        let room = b.get("max_tokens").or(b.get("max_completion_tokens")).and_then(|v| v.as_u64()).unwrap_or(0);
        assert!(room == 0 || room >= 4000, "thinking models get room: {room}");
        // A provider that refuses a control: it's dropped, the other one stays.
        assert!(adapt(&cfg, &mut q, "Unrecognized request argument supplied: reasoning_effort"));
        let b = request_body(&cfg, &q, "Fill the form.", "Q", 1000);
        assert!(b.get("reasoning_effort").is_none() && b.get("chat_template_kwargs").is_some());
        // Ordinary models are unchanged.
        let plain = request_body(&cfg, &Quirks::default(), "Fill the form.", "Q", 1000);
        assert_eq!(plain["messages"][0]["content"], "Fill the form.");
        assert!(plain.get("reasoning_effort").is_none());
    }

    #[test]
    fn strips_reasoning() {
        #[derive(serde::Deserialize)]
        struct T { a: i32 }
        let t: T = parse_json("<think>maybe {a: 2}?</think>\n{\"a\": 1}").unwrap();
        assert_eq!(t.a, 1);
    }

    #[derive(serde::Deserialize)]
    struct Score {
        score: i32,
    }

    #[tokio::test]
    async fn streams_and_records_usage() {
        let db = crate::db::open_memory().await.unwrap();
        let http = http_client();
        let cfg = AiSettings { base_url: fake_provider(true).await, ..Default::default() };
        let ai = Ai { db: &db, http: &http, cfg, key: "k".into() };
        let seen = std::sync::atomic::AtomicUsize::new(0);
        let s: Score = ai.chat_json_progress("t", "sys", "user", 50, &|n| { seen.store(n, std::sync::atomic::Ordering::Relaxed); }).await.unwrap();
        assert_eq!(s.score, 91);
        assert!(seen.load(std::sync::atomic::Ordering::Relaxed) > 0);
        assert_eq!(tokens_this_month(&db).await.unwrap(), 17);
    }

    #[tokio::test]
    async fn accepts_non_streaming_providers() {
        let db = crate::db::open_memory().await.unwrap();
        let http = http_client();
        let cfg = AiSettings { base_url: fake_provider(false).await, ..Default::default() };
        let ai = Ai { db: &db, http: &http, cfg, key: "k".into() };
        let s: Score = ai.chat_json("t", "sys", "user", 50).await.unwrap();
        assert_eq!(s.score, 77);
    }
    #[derive(serde::Deserialize)]
    struct T {
        score: i32,
    }
    #[test]
    fn parses_fenced_json() {
        let t: T = parse_json("```json\n{\"score\": 91}\n```").unwrap();
        assert_eq!(t.score, 91);
        let t: T = parse_json("Sure! {\"score\": 7} hope this helps").unwrap();
        assert_eq!(t.score, 7);
    }
}
