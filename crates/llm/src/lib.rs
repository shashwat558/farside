//! Language model access: the `Provider` trait, streaming, prompts (in `prompts/*.md`)
//! and latency budgets. User text is scrubbed by `privacy::scrub()` before it leaves.
//!
//! The pieces:
//!
//! - [`Provider`]: one streaming completion call. It returns a [`DeltaStream`] of text
//!   [`Delta`]s. Dropping the stream, or cancelling the [`CancellationToken`] passed in,
//!   stops the request.
//! - Implementations: [`OllamaProvider`] (local, NDJSON), [`OpenAiCompatibleProvider`]
//!   (OpenRouter and any other OpenAI-style `/chat/completions` server, SSE) and
//!   [`AnthropicProvider`] (Messages API, SSE). Base URLs are configurable.
//! - [`TierConfig`]: which provider and model serve the `fast` and `smart` tiers, and
//!   [`LlmRouter`] to send a request to a tier.
//! - [`prompts`]: prompt templates loaded from `prompts/*.md`.
//!
//! Privacy: API keys come from a [`prism_store::secrets::SecretStore`], never from config.
//! Prompt and completion text is held in [`prism_core::Redacted`] and never logged; errors
//! carry provider names, status codes and fixed reasons only.

mod anthropic;
mod error;
mod http;
mod ollama;
mod openai_compat;
pub mod prompts;
mod provider;
mod scrub;
mod tier;

pub use anthropic::{AnthropicProvider, ANTHROPIC_API_KEY_SECRET};
pub use error::LlmError;
pub use ollama::OllamaProvider;
pub use openai_compat::{OpenAiCompatibleProvider, OPENROUTER_API_KEY_SECRET};
pub use provider::{CompletionRequest, Delta, DeltaStream, Message, Provider, Role};
pub use scrub::Scrubber;
pub use tier::{LlmRouter, ModelChoice, ProviderKind, Tier, TierConfig};

/// Re-exported so callers do not need a direct `tokio-util` dependency.
pub use tokio_util::sync::CancellationToken;
