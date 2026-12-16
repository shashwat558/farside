//! Generic OpenAI-compatible provider (`POST {base}/chat/completions` with `"stream": true`).
//!
//! OpenRouter speaks this protocol, and so do many other hosts, so this one type covers them
//! all with a configurable base URL. The response is server-sent events whose `data:` is a
//! chat completion chunk (`choices[0].delta.content` holds the text), ending with
//! `data: [DONE]`. A mid-stream failure arrives as a chunk with an `error` object.
//! SSE comment lines (OpenRouter sends `: OPENROUTER PROCESSING` keep-alives) are dropped by
//! the SSE parser.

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

/// Keychain entry that holds the OpenRouter API key.
pub const OPENROUTER_API_KEY_SECRET: &str = "openrouter_api_key";

const OPENROUTER_BASE_URL: &str = "https://openrouter.ai/api/v1";

/// Streams completions from any OpenAI-compatible `/chat/completions` endpoint.
#[derive(Clone)]
pub struct OpenAiCompatibleProvider {
    name: &'static str,
    client: reqwest::Client,
    base_url: String,
    secrets: Arc<dyn SecretStore>,
    secret_key: String,
    scrubber: Scrubber,
}

impl OpenAiCompatibleProvider {
    /// A provider called `name` that posts to `{base_url}/chat/completions` with a bearer
    /// token read from `secret_key` in `secrets`. `base_url` is checked as in
    /// [`Self::with_base_url`].
    pub fn new(
        name: &'static str,
        base_url: impl Into<String>,
        secrets: Arc<dyn SecretStore>,
        secret_key: impl Into<String>,
    ) -> Result<Self, LlmError> {
        Ok(Self {
            name,
            client: http::client(name)?,
            base_url: http::validate_base_url(name, &base_url.into())?,
            secrets,
            secret_key: secret_key.into(),
            scrubber: Scrubber::default(),
        })
    }

    /// OpenRouter (`https://openrouter.ai/api/v1`), key from [`OPENROUTER_API_KEY_SECRET`].
    pub fn openrouter(secrets: Arc<dyn SecretStore>) -> Result<Self, LlmError> {
        Self::new(
            "openrouter",
            OPENROUTER_BASE_URL,
            secrets,
            OPENROUTER_API_KEY_SECRET,
        )
    }

    /// Points the provider at another server (a proxy, or a mock in tests).
    ///
    /// The URL must be `https`, or `http` to a loopback host, since the API key and the
    /// prompt are sent to it. Anything else is [`LlmError::InvalidBaseUrl`].
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Result<Self, LlmError> {
        self.base_url = http::validate_base_url(self.name, &base_url.into())?;
        Ok(self)
    }

    /// Adds an extra scrub step. [`prism_privacy::scrub`] always runs first and cannot be
    /// turned off; this only lets tests check what reaches the wire.
    pub fn with_scrubber(mut self, scrubber: Scrubber) -> Self {
        self.scrubber = scrubber;
        self
    }

    fn body(model: &str, request: &ScrubbedRequest) -> serde_json::Value {
        // The OpenAI format has no separate system field: it is the first message.
        let system = request
            .system
            .iter()
            .map(|s| json!({ "role": "system", "content": s }));
        let rest = request
            .messages
            .iter()
            .map(|(role, content)| json!({ "role": role.as_str(), "content": content }));
        json!({
            "model": model,
            "max_tokens": request.max_tokens,
            "messages": system.chain(rest).collect::<Vec<_>>(),
            "stream": true,
        })
    }
}

/// The fields we read from one chunk. Unknown fields are ignored.
#[derive(Deserialize)]
struct Chunk {
    #[serde(default)]
    choices: Vec<Choice>,
    error: Option<ChunkError>,
}

#[derive(Deserialize)]
struct Choice {
    delta: Option<ChoiceDelta>,
}

#[derive(Deserialize)]
struct ChoiceDelta {
    content: Option<String>,
}

#[derive(Deserialize)]
struct ChunkError {
    /// OpenRouter sends a numeric code, OpenAI a string one.
    code: Option<serde_json::Value>,
}

impl Provider for OpenAiCompatibleProvider {
    fn name(&self) -> &'static str {
        self.name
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
            let name = this.name;
            let started = Instant::now();
            // Scrub before anything is serialized (hard rule 5).
            let scrubbed = ScrubbedRequest::new(&request, &this.scrubber);
            let key = http::api_key(name, &this.secrets, &this.secret_key)?;
            tracing::debug!(provider = name, model = %model, messages = scrubbed.messages.len(), "llm request started");

            let builder = this
                .client
                .post(format!("{}/chat/completions", this.base_url.trim_end_matches('/')))
                .bearer_auth(key.expose())
                .json(&Self::body(&model, &scrubbed));
            let response = http::send(name, builder, &cancel).await?;

            let mut events = response.bytes_stream().eventsource();
            let mut deltas = 0usize;
            let mut finished = false;
            while let Some(event) = http::next_or_cancel(&mut events, &cancel).await? {
                let event = event.map_err(|_| LlmError::Network {
                    provider: name,
                    reason: "connection lost while reading",
                })?;
                if event.data.trim() == "[DONE]" {
                    finished = true;
                    break;
                }
                let chunk: Chunk = serde_json::from_str(&event.data).map_err(|_| {
                    LlmError::Malformed { provider: name, reason: "chunk is not valid JSON" }
                })?;
                if let Some(error) = chunk.error {
                    let kind = match error.code {
                        Some(serde_json::Value::String(s)) => s,
                        Some(serde_json::Value::Number(n)) => n.to_string(),
                        _ => String::new(),
                    };
                    Err(LlmError::Api { provider: name, kind: sanitize_kind(&kind) })?;
                }
                let text = chunk
                    .choices
                    .into_iter()
                    .next()
                    .and_then(|c| c.delta)
                    .and_then(|d| d.content)
                    .filter(|t| !t.is_empty());
                if let Some(text) = text {
                    deltas += 1;
                    yield Delta::new(text);
                }
            }
            if !finished {
                Err(LlmError::Incomplete { provider: name })?;
            }
            tracing::debug!(provider = name, deltas, elapsed_ms = started.elapsed().as_millis() as u64, "llm request finished");
        })
    }
}
