//! AI providers Career Agent knows, and how to tell them apart from an API key.
//!
//! A key's prefix usually names its provider (nvapi-, sk-ant-, gsk_, AIza...). Some don't: plain "sk-" keys are used by
//! both OpenAI and DeepSeek, and a few providers' keys have no prefix at all. So detection gives an ordered list of
//! candidates and the app confirms by asking each candidate's /models with the key: the first that accepts it wins. A
//! key is only ever sent to the providers its shape points at.
use serde::Serialize;

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: &'static str,
    /// Where to create a key.
    pub key_url: &'static str,
    /// What its keys start with, for the key field's placeholder.
    pub key_hint: &'static str,
}

pub const PROVIDERS: &[Provider] = &[
    Provider { id: "nvidia", name: "NVIDIA NIM", base_url: "https://integrate.api.nvidia.com/v1", key_url: "https://build.nvidia.com", key_hint: "nvapi-…" },
    Provider { id: "openai", name: "OpenAI", base_url: "https://api.openai.com/v1", key_url: "https://platform.openai.com/api-keys", key_hint: "sk-proj-…" },
    Provider { id: "anthropic", name: "Anthropic", base_url: "https://api.anthropic.com/v1", key_url: "https://console.anthropic.com/settings/keys", key_hint: "sk-ant-…" },
    Provider { id: "gemini", name: "Google Gemini", base_url: "https://generativelanguage.googleapis.com/v1beta/openai", key_url: "https://aistudio.google.com/apikey", key_hint: "AIza…" },
    Provider { id: "openrouter", name: "OpenRouter", base_url: "https://openrouter.ai/api/v1", key_url: "https://openrouter.ai/keys", key_hint: "sk-or-…" },
    Provider { id: "groq", name: "Groq", base_url: "https://api.groq.com/openai/v1", key_url: "https://console.groq.com/keys", key_hint: "gsk_…" },
    Provider { id: "xai", name: "xAI", base_url: "https://api.x.ai/v1", key_url: "https://console.x.ai", key_hint: "xai-…" },
    Provider { id: "deepseek", name: "DeepSeek", base_url: "https://api.deepseek.com/v1", key_url: "https://platform.deepseek.com/api_keys", key_hint: "sk-…" },
    Provider { id: "mistral", name: "Mistral", base_url: "https://api.mistral.ai/v1", key_url: "https://console.mistral.ai/api-keys", key_hint: "32 letters and digits" },
    Provider { id: "together", name: "Together AI", base_url: "https://api.together.xyz/v1", key_url: "https://api.together.ai/settings/api-keys", key_hint: "tgp_v1_…" },
    Provider { id: "fireworks", name: "Fireworks", base_url: "https://api.fireworks.ai/inference/v1", key_url: "https://fireworks.ai/account/api-keys", key_hint: "fw_…" },
    Provider { id: "cerebras", name: "Cerebras", base_url: "https://api.cerebras.ai/v1", key_url: "https://cloud.cerebras.ai", key_hint: "csk-…" },
    Provider { id: "huggingface", name: "Hugging Face", base_url: "https://router.huggingface.co/v1", key_url: "https://huggingface.co/settings/tokens", key_hint: "hf_…" },
    Provider { id: "perplexity", name: "Perplexity", base_url: "https://api.perplexity.ai", key_url: "https://www.perplexity.ai/settings/api", key_hint: "pplx-…" },
];

pub fn by_id(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

/// The provider whose address this is, if it's one we know.
pub fn by_base_url(url: &str) -> Option<&'static Provider> {
    let u = url.trim().trim_end_matches('/').to_lowercase();
    PROVIDERS.iter().find(|p| p.base_url == u)
}

/// The providers this key could belong to, most likely first. Empty when nothing about the key points anywhere.
pub fn candidates(key: &str) -> Vec<&'static Provider> {
    let k = key.trim();
    let p = |id: &str| by_id(id).unwrap();
    let prefixed: &[(&str, &str)] = &[
        ("nvapi-", "nvidia"), ("sk-ant-", "anthropic"), ("sk-or-", "openrouter"), ("gsk_", "groq"), ("AIza", "gemini"),
        ("xai-", "xai"), ("tgp_", "together"), ("fw_", "fireworks"), ("csk-", "cerebras"), ("hf_", "huggingface"), ("pplx-", "perplexity"),
        ("sk-proj-", "openai"), ("sk-svcacct-", "openai"), ("sk-admin-", "openai"),
    ];
    for (pre, id) in prefixed {
        if k.starts_with(pre) {
            return vec![p(id)];
        }
    }
    if let Some(rest) = k.strip_prefix("sk-") {
        // DeepSeek keys are "sk-" and 32 hex digits; older OpenAI keys are "sk-" and 48 letters and digits.
        let hex32 = rest.len() == 32 && rest.chars().all(|c| c.is_ascii_hexdigit());
        return if hex32 { vec![p("deepseek"), p("openai")] } else { vec![p("openai"), p("deepseek")] };
    }
    let alnum = k.chars().all(|c| c.is_ascii_alphanumeric());
    if alnum && k.len() == 32 {
        return vec![p("mistral")];
    }
    if k.len() == 64 && k.chars().all(|c| c.is_ascii_hexdigit()) {
        // Together's older keys.
        return vec![p("together")];
    }
    vec![]
}

/// Model names that work well for Career Agent's structured resume and job work, best first, matched as substrings
/// across providers. Fast, capable, not "reasoning" models (they're slow and expensive for ranking many jobs).
pub const GOOD_MODELS: &[&str] = &[
    // NVIDIA NIM
    "meta/llama-3.3-70b-instruct", "nvidia/llama-3.1-nemotron-70b-instruct", "meta/llama-3.1-70b-instruct", "qwen/qwen2.5-72b-instruct",
    // OpenAI
    "gpt-5-mini", "gpt-4.1-mini", "gpt-4o-mini", "gpt-4.1", "gpt-4o",
    // Anthropic
    "claude-haiku", "claude-3-5-haiku", "claude-sonnet",
    // Google
    "gemini-2.5-flash", "gemini-2.0-flash", "gemini-flash",
    // Groq, OpenRouter, Together, Fireworks, Cerebras
    "llama-3.3-70b-versatile", "llama-3.3-70b", "meta-llama/llama-3.3-70b-instruct",
    // DeepSeek, Mistral, xAI
    "deepseek-chat", "mistral-small-latest", "mistral-medium-latest", "grok-3-mini",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(k: &str) -> Vec<&'static str> {
        candidates(k).iter().map(|p| p.id).collect()
    }

    #[test]
    fn keys_point_at_their_provider() {
        assert_eq!(ids("nvapi-abcDEF123"), ["nvidia"]);
        assert_eq!(ids("sk-ant-api03-xyz"), ["anthropic"]);
        assert_eq!(ids("sk-or-v1-abc"), ["openrouter"]);
        assert_eq!(ids("sk-proj-abcdef"), ["openai"]);
        assert_eq!(ids("gsk_abc"), ["groq"]);
        assert_eq!(ids("AIzaSyA-abc"), ["gemini"]);
        assert_eq!(ids("xai-abc"), ["xai"]);
        assert_eq!(ids("  nvapi-abc \n"), ["nvidia"], "pasted whitespace is ignored");
        // Ambiguous "sk-": both are tried, the likelier first.
        assert_eq!(ids(&format!("sk-{}", "a1".repeat(16))), ["deepseek", "openai"]);
        assert_eq!(ids(&format!("sk-{}", "Ab9".repeat(16))), ["openai", "deepseek"]);
        assert_eq!(ids(&"A1b2".repeat(8)), ["mistral"]);
        assert!(ids("hello").is_empty());
    }

    #[test]
    fn model_lists_in_every_shape_and_a_sensible_pick_per_provider() {
        use crate::ai::{model_ids, recommend_model};
        let openai = model_ids(&serde_json::json!({"data": [{"id": "gpt-4.1-mini-2025-04-14"}, {"id": "gpt-4.1-mini"}, {"id": "text-embedding-3-small"}, {"id": "o3"}, {"id": "gpt-4o"}]}));
        assert_eq!(recommend_model(&openai).as_deref(), Some("gpt-4.1-mini"));
        let gemini = model_ids(&serde_json::json!({"data": [{"id": "models/gemini-2.5-flash"}, {"id": "models/gemini-2.5-pro"}, {"id": "models/text-embedding-004"}]}));
        assert_eq!(gemini[0], "gemini-2.5-flash", "Gemini's models/ prefix is dropped");
        assert_eq!(recommend_model(&gemini).as_deref(), Some("gemini-2.5-flash"));
        let together = model_ids(&serde_json::json!([{"id": "meta-llama/Llama-3.3-70B-Instruct-Turbo"}, {"id": "BAAI/bge-large-en-v1.5"}]));
        assert_eq!(recommend_model(&together).as_deref(), Some("meta-llama/Llama-3.3-70B-Instruct-Turbo"));
        let anthropic = model_ids(&serde_json::json!({"data": [{"id": "claude-sonnet-4-5"}, {"id": "claude-haiku-4-5"}]}));
        assert_eq!(recommend_model(&anthropic).as_deref(), Some("claude-haiku-4-5"));
        let groq = vec!["llama-3.3-70b-versatile".to_string(), "whisper-large-v3".to_string()];
        assert_eq!(recommend_model(&groq).as_deref(), Some("llama-3.3-70b-versatile"));
    }

    #[test]
    fn known_addresses_map_back_to_providers() {
        assert_eq!(by_base_url("https://api.openai.com/v1/").map(|p| p.id), Some("openai"));
        assert_eq!(by_base_url("https://integrate.api.nvidia.com/v1").map(|p| p.id), Some("nvidia"));
        assert!(by_base_url("http://localhost:11434/v1").is_none());
    }
}
