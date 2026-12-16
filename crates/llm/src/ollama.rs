//! Ollama provider for local models (`POST {base}/api/chat` with `"stream": true`).
//!
//! Ollama streams newline-delimited JSON: one object per line, each with
//! `message.content` holding the next piece of text, and a last object with `"done": true`.
//! A failure arrives as a line with an `error` field. No API key: Ollama runs on this machine
//! (default `http://localhost:11434`).

use std::time::Instant;

use futures::StreamExt;
use serde::Deserialize;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::http;
use crate::provider::{CompletionRequest, Delta, DeltaStream, Provider};
use crate::scrub::{ScrubbedRequest, Scrubber};
use crate::LlmError;

const NAME: &str = "ollama";
const DEFAULT_BASE_URL: &str = "http://localhost:11434";

/// Streams completions from a local Ollama server.
#[derive(Clone)]
pub struct OllamaProvider {
    client: reqwest::Client,
    base_url: String,
    scrubber: Scrubber,
}

impl OllamaProvider {
    /// A provider for `http://localhost:11434`.
    pub fn new() -> Result<Self, LlmError> {
        Ok(Self {
            client: http::client(NAME)?,
            base_url: DEFAULT_BASE_URL.to_owned(),
            scrubber: Scrubber::default(),
        })
    }

    /// Points the provider at another server (another port, or a mock in tests).
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// Adds an extra scrub step. [`prism_privacy::scrub`] always runs first and cannot be
    /// turned off; this only lets tests check what reaches the wire.
    pub fn with_scrubber(mut self, scrubber: Scrubber) -> Self {
        self.scrubber = scrubber;
        self
    }

    fn body(model: &str, request: &ScrubbedRequest) -> serde_json::Value {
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
            "messages": system.chain(rest).collect::<Vec<_>>(),
            "stream": true,
            // Ollama's name for the token limit.
            "options": { "num_predict": request.max_tokens },
        })
    }
}

/// The fields we read from one NDJSON line. Unknown fields are ignored.
#[derive(Deserialize)]
struct Line {
    message: Option<LineMessage>,
    #[serde(default)]
    done: bool,
    /// Ollama's error text. We only check that it is there: it is free text and may echo
    /// the prompt, so it never goes into our error.
    error: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct LineMessage {
    content: Option<String>,
}

/// Parses one NDJSON line. `Ok(None)` for blank lines.
fn parse_line(line: &[u8]) -> Result<Option<Line>, LlmError> {
    if line.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    serde_json::from_slice(line)
        .map(Some)
        .map_err(|_| LlmError::Malformed {
            provider: NAME,
            reason: "line is not valid JSON",
        })
}

impl Provider for OllamaProvider {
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
            tracing::debug!(provider = NAME, model = %model, messages = scrubbed.messages.len(), "llm request started");

            let builder = this
                .client
                .post(format!("{}/api/chat", this.base_url.trim_end_matches('/')))
                .json(&Self::body(&model, &scrubbed));
            let response = http::send(NAME, builder, &cancel).await?;

            // Network chunks do not line up with NDJSON lines, so buffer bytes and split on
            // '\n'. Any trailing bytes without a newline are parsed once the body ends.
            let mut chunks = response.bytes_stream().fuse();
            let mut buffer: Vec<u8> = Vec::new();
            let mut deltas = 0usize;
            let mut finished = false;
            'read: loop {
                let chunk = http::next_or_cancel(&mut chunks, &cancel).await?;
                let at_end = chunk.is_none();
                if let Some(chunk) = chunk {
                    let chunk = chunk.map_err(|e| http::network_error(NAME, &e))?;
                    buffer.extend_from_slice(&chunk);
                } else {
                    buffer.push(b'\n');
                }
                while let Some(newline) = buffer.iter().position(|&b| b == b'\n') {
                    // One network chunk can hold many lines: check for cancel before each.
                    if cancel.is_cancelled() {
                        Err(LlmError::Cancelled)?;
                    }
                    let line: Vec<u8> = buffer.drain(..=newline).collect();
                    let Some(line) = parse_line(&line)? else { continue };
                    if line.error.is_some() {
                        // Unlike Anthropic and OpenRouter, Ollama's error line has no
                        // machine-readable type or code, only free text (which may quote
                        // the prompt). So we report the fixed kind "error" and drop the text.
                        Err(LlmError::Api { provider: NAME, kind: "error".to_owned() })?;
                    }
                    if let Some(text) = line.message.and_then(|m| m.content).filter(|t| !t.is_empty()) {
                        deltas += 1;
                        yield Delta::new(text);
                    }
                    if line.done {
                        finished = true;
                        break 'read;
                    }
                }
                if at_end {
                    break;
                }
            }
            if !finished {
                Err(LlmError::Incomplete { provider: NAME })?;
            }
            tracing::debug!(provider = NAME, deltas, elapsed_ms = started.elapsed().as_millis() as u64, "llm request finished");
        })
    }
}
