//! Anthropic Messages API backend.
//!
//! Implements the LlmBackend trait for Anthropic's Claude models.
//! Used for BYOK (Bring Your Own Key) scenarios where users provide
//! their own API key through the frontend.

use async_trait::async_trait;
use futures::StreamExt;
use reqwest::{header, Client, StatusCode};
use serde::{Deserialize, Serialize};

use super::claude_family::{self, ClaudeFamily, ResolvedModel};
use super::traits::*;

const BASE_URL: &str = "https://api.anthropic.com";
const API_VERSION: &str = "2026-10-21";

/// Tokens allowed for thinking on top of the reply the caller asked for.
///
/// Current Claude models think before they answer, and that counts toward
/// `max_tokens`. Callers size `max_tokens` for the visible reply, so without this
/// a short limit can be spent before any text is written.
const THINKING_ALLOWANCE: u32 = 16_000;

/// Which model a backend sends its requests to.
enum ModelChoice {
    /// The newest active model of a family, looked up at request time.
    Family(ClaudeFamily),
    /// One model, named by the caller.
    Pinned(String),
}

/// Anthropic Messages API backend.
///
/// Supports Claude Sonnet, Opus, and Haiku models. The family constructors follow
/// the family's newest release, so they name no model that could be retired.
/// Primarily used for BYOK where user-provided API keys
/// are forwarded from the Angular frontend via doorway.
pub struct AnthropicBackend {
    client: Client,
    base_url: String,
    api_key: String,
    model: ModelChoice,
    capabilities: ModelCapabilities,
}

impl AnthropicBackend {
    /// Create a backend for one named model.
    ///
    /// That model will be retired one day. Prefer [`AnthropicBackend::latest`]
    /// unless the release itself matters.
    pub fn new(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        Self::with_model(api_key, ModelChoice::Pinned(model.into()))
    }

    /// Create a backend that follows the newest model of a family.
    pub fn latest(api_key: impl Into<String>, family: ClaudeFamily) -> Self {
        Self::with_model(api_key, ModelChoice::Family(family))
    }

    fn with_model(api_key: impl Into<String>, model: ModelChoice) -> Self {
        let mut headers = header::HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/json"),
        );

        let client = Client::builder()
            .default_headers(headers)
            .build()
            .expect("Failed to create HTTP client");

        Self {
            client,
            base_url: BASE_URL.to_string(),
            api_key: api_key.into(),
            model,
            // Fixed before any model is resolved, so these are floors that every
            // current Claude model meets, not the limits of one release.
            capabilities: ModelCapabilities {
                context_window: 200_000,
                max_output_tokens: 8192,
                supports_streaming: true,
                supports_json_mode: true,
                supports_function_calling: true,
            },
        }
    }

    /// Create a backend for the newest Claude Sonnet.
    pub fn claude_sonnet(api_key: impl Into<String>) -> Self {
        Self::latest(api_key, ClaudeFamily::Sonnet)
    }

    /// Create a backend for the newest Claude Opus.
    pub fn claude_opus(api_key: impl Into<String>) -> Self {
        Self::latest(api_key, ClaudeFamily::Opus)
    }

    /// Create a backend for the newest Claude Haiku.
    pub fn claude_haiku(api_key: impl Into<String>) -> Self {
        Self::latest(api_key, ClaudeFamily::Haiku)
    }

    /// Set custom capabilities.
    pub fn with_capabilities(mut self, capabilities: ModelCapabilities) -> Self {
        self.capabilities = capabilities;
        self
    }

    #[cfg(test)]
    fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    async fn resolve_model(&self) -> Result<ResolvedModel, LlmError> {
        match &self.model {
            ModelChoice::Pinned(id) => Ok(ResolvedModel::pinned(id)),
            ModelChoice::Family(family) => {
                claude_family::resolve(
                    &self.client,
                    &self.base_url,
                    API_VERSION,
                    &self.api_key,
                    *family,
                )
                .await
            }
        }
    }

    /// Build the request body.
    ///
    /// `request.temperature` is not sent: this API version rejects sampling
    /// parameters on every model.
    fn build_request(
        &self,
        model: ResolvedModel,
        request: &CompletionRequest,
        stream: bool,
    ) -> MessagesRequest {
        let wanted = request
            .max_tokens
            .unwrap_or(2048)
            .saturating_add(THINKING_ALLOWANCE);

        MessagesRequest {
            model: model.id,
            max_tokens: model.max_tokens.map_or(wanted, |max| wanted.min(max)),
            system: request.system_prompt.clone(),
            messages: self.build_messages(request),
            // Stated because the default differs between releases.
            output_config: model
                .medium_effort
                .then_some(OutputConfig { effort: "medium" }),
            stop_sequences: request.stop_sequences.clone(),
            stream,
        }
    }

    /// Resolve the model, send the request, and turn an error status into an error.
    async fn send(
        &self,
        request: &CompletionRequest,
        stream: bool,
    ) -> Result<reqwest::Response, LlmError> {
        let model = self.resolve_model().await?;
        let response = self
            .client
            .post(format!("{}/v1/messages", self.base_url))
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", API_VERSION)
            .json(&self.build_request(model, request, stream))
            .send()
            .await
            .map_err(|e| LlmError::NetworkError(e.to_string()))?;

        // The model was withdrawn after it was looked up.
        if response.status() == StatusCode::NOT_FOUND {
            if let ModelChoice::Family(family) = &self.model {
                claude_family::forget(&self.base_url, &self.api_key, *family);
            }
        }

        check_status(response).await
    }

    /// Build API messages from a CompletionRequest.
    /// System prompt is handled separately (top-level field in Anthropic API).
    fn build_messages(&self, request: &CompletionRequest) -> Vec<ApiMessage> {
        request
            .messages
            .iter()
            .filter(|m| m.role != MessageRole::System)
            .map(|m| ApiMessage {
                role: match m.role {
                    MessageRole::User | MessageRole::System => "user",
                    MessageRole::Assistant => "assistant",
                }
                .to_string(),
                content: m.content.clone(),
            })
            .collect()
    }

    /// Process SSE byte stream into TokenStream chunks.
    async fn process_sse_stream(
        mut bytes_stream: impl futures::Stream<Item = Result<bytes::Bytes, reqwest::Error>>
            + Unpin
            + Send,
        sender: crate::stream::TokenStreamSender,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let mut buffer = String::new();
        let mut finish_reason = FinishReason::Stop;

        'outer: while let Some(chunk_result) = bytes_stream.next().await {
            let chunk = chunk_result?;
            buffer.push_str(&String::from_utf8_lossy(&chunk));

            // Process complete lines
            while let Some(newline_pos) = buffer.find('\n') {
                let line = buffer[..newline_pos].trim_end().to_string();
                buffer = buffer[newline_pos + 1..].to_string();

                if let Some(data) = line.strip_prefix("data: ") {
                    if data == "[DONE]" {
                        break 'outer;
                    }

                    let value: serde_json::Value = match serde_json::from_str(data) {
                        Ok(v) => v,
                        Err(_) => continue,
                    };

                    let event_type = value.get("type").and_then(|t| t.as_str()).unwrap_or("");

                    match event_type {
                        "content_block_delta" => {
                            if let Ok(delta) = serde_json::from_value::<SseContentBlockDelta>(value)
                            {
                                if delta.delta.delta_type == "text_delta"
                                    && !delta.delta.text.is_empty()
                                {
                                    let _ = sender.send(delta.delta.text).await;
                                }
                            }
                        }
                        "message_delta" => {
                            if let Ok(msg_delta) = serde_json::from_value::<SseMessageDelta>(value)
                            {
                                finish_reason =
                                    finish_reason_for(msg_delta.delta.stop_reason.as_deref());
                            }
                        }
                        "message_stop" => {
                            break 'outer;
                        }
                        _ => {
                            // Ignore: message_start, content_block_start,
                            // content_block_stop, ping
                        }
                    }
                }
            }
        }

        let _ = sender.finish("", finish_reason).await;
        Ok(())
    }
}

fn finish_reason_for(stop_reason: Option<&str>) -> FinishReason {
    match stop_reason {
        Some("max_tokens" | "model_context_window_exceeded") => FinishReason::Length,
        Some("refusal") => FinishReason::ContentFilter,
        _ => FinishReason::Stop,
    }
}

/// Pass a successful response through and turn any other into an [`LlmError`].
pub(super) async fn check_status(
    response: reqwest::Response,
) -> Result<reqwest::Response, LlmError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(LlmError::RateLimited {
            retry_after_ms: None,
        });
    }
    let body = response.text().await.unwrap_or_default();
    Err(LlmError::RequestFailed(format!("HTTP {status}: {body}")))
}

// ============================================================================
// Wire types for Anthropic Messages API
// ============================================================================

#[derive(Debug, Serialize)]
struct MessagesRequest {
    model: String,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    messages: Vec<ApiMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_config: Option<OutputConfig>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    stop_sequences: Vec<String>,
    stream: bool,
}

#[derive(Debug, Serialize)]
struct OutputConfig {
    effort: &'static str,
}

#[derive(Debug, Serialize)]
struct ApiMessage {
    role: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct MessagesResponse {
    content: Vec<ContentBlock>,
    usage: ApiUsage,
    stop_reason: Option<String>,
    stop_details: Option<StopDetails>,
}

#[derive(Debug, Deserialize)]
struct StopDetails {
    category: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ContentBlock {
    #[serde(rename = "type")]
    block_type: String,
    text: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ApiUsage {
    input_tokens: u32,
    output_tokens: u32,
}

// SSE event types for streaming

#[derive(Debug, Deserialize)]
struct SseContentBlockDelta {
    delta: TextDelta,
}

#[derive(Debug, Deserialize)]
struct TextDelta {
    #[serde(rename = "type")]
    delta_type: String,
    #[serde(default)]
    text: String,
}

#[derive(Debug, Deserialize)]
struct SseMessageDelta {
    delta: MessageDeltaBody,
    #[allow(
        dead_code,
        reason = "needed for the wire shape of the SSE message_delta event; may be used for cost tracking later"
    )]
    usage: Option<DeltaUsage>,
}

#[derive(Debug, Deserialize)]
struct MessageDeltaBody {
    stop_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[allow(
    dead_code,
    reason = "serde wire type: its fields are filled by deserialization and nothing reads them yet"
)]
struct DeltaUsage {
    output_tokens: u32,
}

// ============================================================================
// LlmBackend implementation
// ============================================================================

#[async_trait]
impl LlmBackend for AnthropicBackend {
    fn id(&self) -> &str {
        match &self.model {
            ModelChoice::Family(family) => family.label(),
            ModelChoice::Pinned(id) => id,
        }
    }

    async fn is_available(&self) -> bool {
        // Anthropic doesn't have a lightweight health endpoint.
        // A non-empty API key is our best availability signal.
        !self.api_key.is_empty()
    }

    async fn complete(&self, request: CompletionRequest) -> Result<CompletionResponse, LlmError> {
        let response = self.send(&request, false).await?;

        let data: MessagesResponse = response
            .json()
            .await
            .map_err(|e| LlmError::ParseError(e.to_string()))?;

        let finish_reason = finish_reason_for(data.stop_reason.as_deref());
        if finish_reason == FinishReason::ContentFilter {
            let category = data.stop_details.and_then(|d| d.category);
            return Err(LlmError::ContentFiltered {
                reason: category.unwrap_or_else(|| "refused by the model".to_string()),
            });
        }

        let content = data
            .content
            .into_iter()
            .filter_map(|b| if b.block_type == "text" { b.text } else { None })
            .collect::<Vec<_>>()
            .join("");

        Ok(CompletionResponse {
            content,
            finish_reason,
            usage: Usage {
                prompt_tokens: data.usage.input_tokens,
                completion_tokens: data.usage.output_tokens,
            },
        })
    }

    async fn complete_stream(
        &self,
        request: CompletionRequest,
    ) -> Result<crate::stream::TokenStream, LlmError> {
        let response = self.send(&request, true).await?;

        let (sender, stream) = crate::stream::TokenStream::channel(64);

        let bytes_stream = response.bytes_stream();
        tokio::spawn(async move {
            if let Err(e) = Self::process_sse_stream(bytes_stream, sender).await {
                tracing::warn!("Anthropic SSE stream error: {}", e);
            }
        });

        Ok(stream)
    }

    fn capabilities(&self) -> &ModelCapabilities {
        &self.capabilities
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use wiremock::matchers::{body_partial_json, header, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn listed(id: &str, line: Option<&str>, lifecycle: &str, created: &str) -> serde_json::Value {
        serde_json::json!({
            "type": "model",
            "id": id,
            "line": line,
            "lifecycle": lifecycle,
            "created_at": created,
            "max_tokens": 128_000,
            "capabilities": {"effort": {"supported": true, "medium": {"supported": true}}},
        })
    }

    async fn serve_models(server: &MockServer, times: u64, models: Vec<serde_json::Value>) {
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .and(query_param("lifecycle[]", "active"))
            .and(header("anthropic-version", API_VERSION))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"data": models})),
            )
            .expect(times)
            .mount(server)
            .await;
    }

    fn reply(stop_reason: &str, text: &str) -> serde_json::Value {
        serde_json::json!({
            "content": [
                {"type": "thinking", "thinking": "", "signature": "s"},
                {"type": "text", "text": text},
            ],
            "usage": {"input_tokens": 1, "output_tokens": 1},
            "stop_reason": stop_reason,
        })
    }

    #[tokio::test]
    async fn family_follows_the_newest_active_release_and_is_looked_up_once() {
        let server = MockServer::start().await;
        // Out of order on purpose, with newer entries that must not be chosen.
        serve_models(
            &server,
            1,
            vec![
                listed(
                    "sonnet-old",
                    Some("sonnet"),
                    "active",
                    "2026-01-01T00:00:00Z",
                ),
                listed(
                    "sonnet-new",
                    Some("sonnet"),
                    "active",
                    "2027-01-01T00:00:00Z",
                ),
                listed(
                    "sonnet-gone",
                    Some("sonnet"),
                    "retired",
                    "2028-01-01T00:00:00Z",
                ),
                listed("opus-new", Some("opus"), "active", "2028-01-01T00:00:00Z"),
                listed("no-line", None, "active", "2028-01-01T00:00:00Z"),
            ],
        )
        .await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .and(body_partial_json(serde_json::json!({
                "model": "sonnet-new",
                "max_tokens": 512 + THINKING_ALLOWANCE,
                "output_config": {"effort": "medium"},
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(reply("end_turn", "hi")))
            .expect(2)
            .mount(&server)
            .await;

        // A new backend per call, as the wisdom gate and BYOK requests do.
        for _ in 0..2 {
            let response = AnthropicBackend::claude_sonnet("key")
                .with_base_url(server.uri())
                .complete(CompletionRequest::user("hello").with_max_tokens(512))
                .await
                .unwrap();
            assert_eq!(response.content, "hi");
        }
    }

    #[tokio::test]
    async fn a_withdrawn_model_is_looked_up_again() {
        let server = MockServer::start().await;
        serve_models(
            &server,
            2,
            vec![listed(
                "opus",
                Some("opus"),
                "active",
                "2026-01-01T00:00:00Z",
            )],
        )
        .await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;

        let backend = AnthropicBackend::claude_opus("key").with_base_url(server.uri());
        for _ in 0..2 {
            let result = backend.complete(CompletionRequest::user("hello")).await;
            assert!(matches!(result, Err(LlmError::RequestFailed(_))));
        }
    }

    #[tokio::test]
    async fn a_family_with_no_active_model_is_an_error() {
        let server = MockServer::start().await;
        serve_models(&server, 1, vec![]).await;

        let result = AnthropicBackend::claude_haiku("key")
            .with_base_url(server.uri())
            .complete(CompletionRequest::user("hello"))
            .await;
        assert!(matches!(result, Err(LlmError::Unavailable(_))));
    }

    #[tokio::test]
    async fn a_refusal_is_an_error() {
        let server = MockServer::start().await;
        let mut body = reply("refusal", "partial");
        body["stop_details"] = serde_json::json!({"type": "refusal", "category": "cyber"});
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;

        let result = AnthropicBackend::new("key", "model")
            .with_base_url(server.uri())
            .complete(CompletionRequest::user("hello"))
            .await;
        assert!(matches!(result, Err(LlmError::ContentFiltered { reason }) if reason == "cyber"));
    }

    #[test]
    fn stop_reasons_map_to_finish_reasons() {
        assert_eq!(finish_reason_for(Some("end_turn")), FinishReason::Stop);
        assert_eq!(finish_reason_for(Some("max_tokens")), FinishReason::Length);
        assert_eq!(
            finish_reason_for(Some("refusal")),
            FinishReason::ContentFilter
        );
    }

    #[test]
    fn temperature_is_dropped_and_max_tokens_respects_the_model() {
        let backend = AnthropicBackend::new("key", "model");
        let model = ResolvedModel {
            max_tokens: Some(8_000),
            ..ResolvedModel::pinned("model")
        };
        let request = CompletionRequest::user("hello").with_temperature(0.3);

        let json = serde_json::to_value(backend.build_request(model, &request, false)).unwrap();
        assert_eq!(json["max_tokens"], 8_000);
        assert!(json.get("temperature").is_none());
        assert!(json.get("output_config").is_none());
    }

    #[test]
    fn family_backends_report_the_family() {
        assert_eq!(AnthropicBackend::claude_opus("k").id(), "claude-opus");
        assert_eq!(AnthropicBackend::claude_sonnet("k").id(), "claude-sonnet");
        assert_eq!(AnthropicBackend::claude_haiku("k").id(), "claude-haiku");
    }

    #[test]
    fn test_custom_model() {
        let backend = AnthropicBackend::new("key", "claude-custom-model");
        assert_eq!(backend.id(), "claude-custom-model");
    }

    #[tokio::test]
    async fn test_available_with_key() {
        let backend = AnthropicBackend::new("valid-key", "model");
        assert!(backend.is_available().await);
    }

    #[tokio::test]
    async fn test_unavailable_without_key() {
        let backend = AnthropicBackend::new("", "model");
        assert!(!backend.is_available().await);
    }

    #[test]
    fn test_request_serialization() {
        let request = MessagesRequest {
            model: "model".to_string(),
            max_tokens: 1024,
            system: Some("You are helpful.".to_string()),
            messages: vec![ApiMessage {
                role: "user".to_string(),
                content: "Hello".to_string(),
            }],
            output_config: None,
            stop_sequences: vec![],
            stream: false,
        };

        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["model"], "model");
        assert_eq!(json["max_tokens"], 1024);
        assert_eq!(json["system"], "You are helpful.");
        assert_eq!(json["messages"][0]["role"], "user");
        assert_eq!(json["stream"], false);
        // stop_sequences should be skipped (empty vec)
        assert!(json.get("stop_sequences").is_none());
    }

    #[test]
    fn test_request_without_optional_fields() {
        let request = MessagesRequest {
            model: "model".to_string(),
            max_tokens: 1024,
            system: None,
            messages: vec![],
            output_config: None,
            stop_sequences: vec![],
            stream: false,
        };

        let json = serde_json::to_value(&request).unwrap();
        assert!(json.get("system").is_none());
        assert!(json.get("output_config").is_none());
    }

    #[test]
    fn test_response_deserialization() {
        let json = r#"{
            "content": [{"type": "text", "text": "Hello, world!"}],
            "usage": {"input_tokens": 10, "output_tokens": 5},
            "stop_reason": "end_turn"
        }"#;

        let response: MessagesResponse = serde_json::from_str(json).unwrap();
        assert_eq!(response.content.len(), 1);
        assert_eq!(response.content[0].text.as_deref(), Some("Hello, world!"));
        assert_eq!(response.usage.input_tokens, 10);
        assert_eq!(response.usage.output_tokens, 5);
        assert_eq!(response.stop_reason.as_deref(), Some("end_turn"));
    }

    #[test]
    fn test_sse_content_block_delta_deserialization() {
        let json = r#"{
            "type": "content_block_delta",
            "index": 0,
            "delta": {"type": "text_delta", "text": "Hello"}
        }"#;

        let value: serde_json::Value = serde_json::from_str(json).unwrap();
        let delta: SseContentBlockDelta = serde_json::from_value(value).unwrap();
        assert_eq!(delta.delta.text, "Hello");
        assert_eq!(delta.delta.delta_type, "text_delta");
    }

    #[test]
    fn test_sse_message_delta_deserialization() {
        let json = r#"{
            "type": "message_delta",
            "delta": {"stop_reason": "end_turn"},
            "usage": {"output_tokens": 42}
        }"#;

        let value: serde_json::Value = serde_json::from_str(json).unwrap();
        let delta: SseMessageDelta = serde_json::from_value(value).unwrap();
        assert_eq!(delta.delta.stop_reason.as_deref(), Some("end_turn"));
        assert_eq!(delta.usage.unwrap().output_tokens, 42);
    }

    #[test]
    fn test_build_messages_filters_system() {
        let backend = AnthropicBackend::new("key", "model");
        let request = CompletionRequest {
            system_prompt: Some("System prompt".to_string()),
            messages: vec![
                Message::system("Should be filtered"),
                Message::user("Hello"),
                Message::assistant("Hi there"),
            ],
            ..Default::default()
        };

        let messages = backend.build_messages(&request);
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, "user");
        assert_eq!(messages[1].role, "assistant");
    }

    #[test]
    fn test_with_capabilities() {
        let caps = ModelCapabilities {
            context_window: 100_000,
            max_output_tokens: 4096,
            supports_streaming: false,
            supports_json_mode: false,
            supports_function_calling: false,
        };

        let backend = AnthropicBackend::new("key", "model").with_capabilities(caps);
        assert_eq!(backend.capabilities().context_window, 100_000);
        assert!(!backend.capabilities().supports_streaming);
    }
}
