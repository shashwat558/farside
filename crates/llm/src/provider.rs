//! The [`Provider`] trait and the request and delta types it uses.

use std::pin::Pin;

use futures::Stream;
use prism_core::Redacted;
use tokio_util::sync::CancellationToken;

use crate::LlmError;

/// Who wrote a message in the conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

impl Role {
    /// The role name every supported API uses on the wire.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Assistant => "assistant",
        }
    }
}

/// One message in the conversation. The content is user text, so it is [`Redacted`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub content: Redacted<String>,
}

impl Message {
    /// A message from the user.
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: Redacted::new(content.into()),
        }
    }

    /// A message from the model (for multi-turn context).
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: Redacted::new(content.into()),
        }
    }
}

/// A completion request, independent of provider and model.
///
/// The model id comes from the tier config, so it is passed to [`Provider::stream`] instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionRequest {
    /// Optional system prompt (usually a rendered file from `prompts/`).
    pub system: Option<Redacted<String>>,
    /// The conversation so far, oldest first.
    pub messages: Vec<Message>,
    /// Upper bound on generated tokens.
    pub max_tokens: u32,
}

impl CompletionRequest {
    /// Default `max_tokens` when the caller does not set one.
    pub const DEFAULT_MAX_TOKENS: u32 = 1024;

    /// A request with these messages, no system prompt and the default token limit.
    pub fn new(messages: Vec<Message>) -> Self {
        Self {
            system: None,
            messages,
            max_tokens: Self::DEFAULT_MAX_TOKENS,
        }
    }

    /// Sets the system prompt.
    pub fn with_system(mut self, system: impl Into<String>) -> Self {
        self.system = Some(Redacted::new(system.into()));
        self
    }

    /// Sets the token limit.
    pub fn with_max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = max_tokens;
        self
    }
}

/// A piece of generated text. Concatenate all deltas to get the full completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delta {
    /// Completion text, so it is [`Redacted`].
    pub text: Redacted<String>,
}

impl Delta {
    pub(crate) fn new(text: String) -> Self {
        Self {
            text: Redacted::new(text),
        }
    }
}

/// A stream of deltas. It ends after the last delta, or after the first error.
pub type DeltaStream = Pin<Box<dyn Stream<Item = Result<Delta, LlmError>> + Send>>;

/// A streaming LLM backend.
///
/// The request is sent lazily, when the stream is first polled. Errors (bad key, HTTP 500,
/// broken connection) arrive as an `Err` item, after which the stream ends.
///
/// Cancellation: dropping the returned stream drops the HTTP response and closes the
/// connection. Cancelling `cancel` makes the stream yield [`LlmError::Cancelled`] and stop
/// reading, even if more data is already buffered.
pub trait Provider: Send + Sync {
    /// Short name for logs and errors, e.g. `"anthropic"`.
    fn name(&self) -> &'static str;

    /// Starts a streaming completion with `model`.
    fn stream(
        &self,
        model: &str,
        request: CompletionRequest,
        cancel: CancellationToken,
    ) -> DeltaStream;
}
