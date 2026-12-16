//! Anthropic Messages API provider (`POST /v1/messages` with `"stream": true`).
//!
//! The response is server-sent events. Per the streaming docs
//! (<https://platform.claude.com/docs/en/build-with-claude/streaming>) the flow is
//! `message_start`, then per content block `content_block_start`, `content_block_delta`*,
//! `content_block_stop`, then `message_delta`, then `message_stop`. `ping` events may appear
//! anywhere, and an `error` event (e.g. `overloaded_error`) may arrive mid-stream. We keep
//! `text_delta`s, stop at `message_stop`, and ignore every other event type, including ones
//! added later (the versioning policy says new event types may appear).

use std::sync::Arc;
use std::time::Instant;

use eventsource_stream::Eventsource;
use prism_store::secrets::SecretStore;
use serde::Deserialize;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::error::sanitize_kind;
use crate::http;
use crate::provider::{CompletionRequest, Delta, DeltaStream, Provider};
use crate::scrub::{ScrubbedRequest, Scrubber};
use crate::LlmError;

/// Keychain entry that holds the Anthropic API key.
pub const ANTHROPIC_API_KEY_SECRET: &str = "anthropic_api_key";

const NAME: &str = "anthropic";
const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
/// Value of the required `anthropic-version` header (latest per the API versions page).
const API_VERSION: &str = "2026-10-21";

/// Streams completions from the Anthropic Messages API.
#[derive(Clone)]
pub struct AnthropicProvider {
    client: reqwest::Client,
    base_url: String,
    secrets: Arc<dyn SecretStore>,
    secret_key: String,
    scrubber: Scrubber,
}

impl AnthropicProvider {
    /// A provider for `https://api.anthropic.com` that reads its key from
    /// [`ANTHROPIC_API_KEY_SECRET`] in `secrets`.
    pub fn new(secrets: Arc<dyn SecretStore>) -> Result<Self, LlmError> {
        Ok(Self {
            client: http::client(NAME)?,
            base_url: DEFAULT_BASE_URL.to_owned(),
            secrets,
            secret_key: ANTHROPIC_API_KEY_SECRET.to_owned(),
            scrubber: Scrubber::default(),
        })
    }

    /// Points the provider at another server (a proxy, or a mock in tests).
    ///
    /// The URL must be `https`, or `http` to a loopback host, since the API key and the
    /// prompt are sent to it. Anything else is [`LlmError::InvalidBaseUrl`].
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Result<Self, LlmError> {
        self.base_url = http::validate_base_url(NAME, &base_url.into())?;
        Ok(self)
    }

    /// Adds an extra scrub step. [`prism_privacy::scrub`] always runs first and cannot be
    /// turned off; this only lets tests check what reaches the wire.
    pub fn with_scrubber(mut self, scrubber: Scrubber) -> Self {
        self.scrubber = scrubber;
        self
    }

    fn body(model: &str, request: &ScrubbedRequest) -> serde_json::Value {
        let messages: Vec<_> = request
            .messages
            .iter()
            .map(|(role, content)| json!({ "role": role.as_str(), "content": content }))
            .collect();
        let mut body = json!({
            "model": model,
            "max_tokens": request.max_tokens,
            "messages": messages,
            "stream": true,
        });
        if let Some(system) = &request.system {
            body["system"] = json!(system);
        }
        body
    }
}

/// The fields we read from one SSE `data:` payload. Unknown fields are ignored.
#[derive(Deserialize)]
struct StreamEvent {
    #[serde(rename = "type")]
    kind: String,
    delta: Option<EventDelta>,
    error: Option<EventError>,
}

#[derive(Deserialize)]
struct EventDelta {
    #[serde(rename = "type")]
    kind: Option<String>,
    text: Option<String>,
}

#[derive(Deserialize)]
struct EventError {
    #[serde(rename = "type")]
    kind: String,
}

impl Provider for AnthropicProvider {
    fn name(&self) -> &'static str {
        NAME
    }

    fn stream(
        &self,
        model: &str,
        request: CompletionRequest,
        cancel: CancellationToken,
    ) -> DeltaStream {
        let this = self.clone();
        let model = model.to_owned();
        Box::pin(async_stream::try_stream! {
            let started = Instant::now();
            // Scrub before anything is serialized (hard rule 5).
            let scrubbed = ScrubbedRequest::new(&request, &this.scrubber);
            let key = http::api_key(NAME, &this.secrets, &this.secret_key)?;
            tracing::debug!(provider = NAME, model = %model, messages = scrubbed.messages.len(), "llm request started");

            let builder = this
                .client
                .post(format!("{}/v1/messages", this.base_url.trim_end_matches('/')))
                .header("x-api-key", key.expose())
                .header("anthropic-version", API_VERSION)
                .header("content-type", "application/json")
                .json(&Self::body(&model, &scrubbed));
            let response = http::send(NAME, builder, &cancel).await?;

            let mut events = response.bytes_stream().eventsource();
            let mut deltas = 0usize;
            let mut finished = false;
            while let Some(event) = http::next_or_cancel(&mut events, &cancel).await? {
                let event = event.map_err(|_| LlmError::Network {
                    provider: NAME,
                    reason: "connection lost while reading",
                })?;
                let parsed: StreamEvent = serde_json::from_str(&event.data).map_err(|_| {
                    LlmError::Malformed { provider: NAME, reason: "event is not valid JSON" }
                })?;
                match parsed.kind.as_str() {
                    "content_block_delta" => {
                        let text = parsed
                            .delta
                            .filter(|d| d.kind.as_deref() == Some("text_delta"))
                            .and_then(|d| d.text);
                        if let Some(text) = text {
                            deltas += 1;
                            yield Delta::new(text);
                        }
                    }
                    "message_stop" => {
                        finished = true;
                        break;
                    }
                    "error" => {
                        let kind = parsed.error.map(|e| e.kind).unwrap_or_default();
                        Err(LlmError::Api { provider: NAME, kind: sanitize_kind(&kind) })?;
                    }
                    // message_start, content_block_start/stop, message_delta, ping, and any
                    // event type added later carry no text for us.
                    _ => {}
                }
            }
            if !finished {
                Err(LlmError::Incomplete { provider: NAME })?;
            }
            tracing::debug!(provider = NAME, deltas, elapsed_ms = started.elapsed().as_millis() as u64, "llm request finished");
        })
    }
}
