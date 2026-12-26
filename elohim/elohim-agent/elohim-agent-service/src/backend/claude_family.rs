//! Resolves a Claude model family to the newest model a key can use.
//!
//! Every Claude model ID names one release, and each release is retired in time.
//! Anthropic offers no ID that follows a family, so naming a model in code means
//! the calls start failing on its retirement day. The Models API reports each
//! model's `line`, so the backend asks it instead.

use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::Deserialize;

use super::traits::LlmError;

/// How long a resolved model is reused before the Models API is asked again.
const CACHE_TTL: Duration = Duration::from_secs(60 * 60);

/// A line of Claude models, independent of any release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClaudeFamily {
    Opus,
    Sonnet,
    Haiku,
}

impl ClaudeFamily {
    /// The value the Models API reports in `line`.
    fn line(self) -> &'static str {
        match self {
            Self::Opus => "opus",
            Self::Sonnet => "sonnet",
            Self::Haiku => "haiku",
        }
    }

    /// Name for logs and messages. Not a model ID: the API does not accept it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Opus => "claude-opus",
            Self::Sonnet => "claude-sonnet",
            Self::Haiku => "claude-haiku",
        }
    }
}

/// The model a request is sent to, with the facts that shape the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolvedModel {
    pub id: String,
    /// The largest `max_tokens` the model accepts, when known.
    pub max_tokens: Option<u32>,
    /// Whether the model is known to accept `effort: "medium"`.
    pub medium_effort: bool,
}

impl ResolvedModel {
    /// A model the caller named, about which nothing else is known.
    pub fn pinned(id: &str) -> Self {
        Self {
            id: id.to_string(),
            max_tokens: None,
            medium_effort: false,
        }
    }
}

#[derive(Debug, Deserialize)]
struct ModelList {
    data: Vec<ModelInfo>,
}

#[derive(Debug, Deserialize)]
struct ModelInfo {
    id: String,
    line: Option<String>,
    lifecycle: String,
    created_at: DateTime<Utc>,
    max_tokens: Option<u32>,
    capabilities: Option<Capabilities>,
}

#[derive(Debug, Deserialize)]
struct Capabilities {
    effort: Option<Effort>,
}

#[derive(Debug, Deserialize)]
struct Effort {
    medium: Option<Support>,
}

#[derive(Debug, Deserialize)]
struct Support {
    supported: bool,
}

/// Models differ by organization, so entries are kept per key. The key itself is
/// a user's secret and is held only as a hash seeded for this process.
type CacheKey = (u64, ClaudeFamily, String);

static CACHE: LazyLock<Mutex<HashMap<CacheKey, (Instant, ResolvedModel)>>> =
    LazyLock::new(Mutex::default);
static KEY_HASHER: LazyLock<RandomState> = LazyLock::new(RandomState::new);

fn cache_key(base_url: &str, api_key: &str, family: ClaudeFamily) -> CacheKey {
    (KEY_HASHER.hash_one(api_key), family, base_url.to_string())
}

/// Find the newest active model in `family` that `api_key` can use.
pub(super) async fn resolve(
    client: &Client,
    base_url: &str,
    api_version: &str,
    api_key: &str,
    family: ClaudeFamily,
) -> Result<ResolvedModel, LlmError> {
    let key = cache_key(base_url, api_key, family);
    if let Some((at, model)) = CACHE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
    {
        if at.elapsed() < CACHE_TTL {
            return Ok(model.clone());
        }
    }

    let response = client
        .get(format!("{base_url}/v1/models"))
        .query(&[("lifecycle[]", "active"), ("limit", "1000")])
        .header("x-api-key", api_key)
        .header("anthropic-version", api_version)
        .send()
        .await
        .map_err(|e| LlmError::NetworkError(e.to_string()))?;
    let list: ModelList = super::anthropic::check_status(response)
        .await?
        .json()
        .await
        .map_err(|e| LlmError::ParseError(e.to_string()))?;

    let model = newest_active(list.data, family).ok_or_else(|| {
        LlmError::Unavailable(format!(
            "this API key has no active {} model",
            family.label()
        ))
    })?;
    tracing::info!(family = family.label(), model = %model.id, "Resolved Claude model");

    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    cache.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
    cache.insert(key, (Instant::now(), model.clone()));
    Ok(model)
}

/// Drop a resolved model so that the next request looks it up again.
pub(super) fn forget(base_url: &str, api_key: &str, family: ClaudeFamily) {
    CACHE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&cache_key(base_url, api_key, family));
}

fn newest_active(models: Vec<ModelInfo>, family: ClaudeFamily) -> Option<ResolvedModel> {
    models
        .into_iter()
        .filter(|m| m.lifecycle == "active" && m.line.as_deref() == Some(family.line()))
        .max_by_key(|m| m.created_at)
        .map(|m| ResolvedModel {
            id: m.id,
            max_tokens: m.max_tokens,
            medium_effort: m
                .capabilities
                .and_then(|c| c.effort)
                .and_then(|e| e.medium)
                .is_some_and(|s| s.supported),
        })
}
