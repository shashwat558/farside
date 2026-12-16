//! HTTP plumbing shared by the providers: client setup, sending with cancellation, status
//! mapping and API key lookup.

use std::sync::Arc;
use std::time::Duration;

use futures::{Stream, StreamExt};
use prism_store::secrets::{SecretError, SecretStore, SecretValue};
use reqwest::{RequestBuilder, Response, StatusCode};
use tokio_util::sync::CancellationToken;

use crate::LlmError;

/// How long to wait for a TCP + TLS connection before giving up.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Builds the HTTP client every provider uses (rustls, no OpenSSL).
pub(crate) fn client(provider: &'static str) -> Result<reqwest::Client, LlmError> {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
        .map_err(|_| LlmError::ClientSetup { provider })
}

/// Reads an API key from the keychain. Errors name the key, never its value.
pub(crate) fn api_key(
    provider: &'static str,
    secrets: &Arc<dyn SecretStore>,
    key: &str,
) -> Result<SecretValue, LlmError> {
    secrets.get(key).map_err(|e| match e {
        SecretError::NotFound { key } => LlmError::MissingApiKey { provider, key },
        SecretError::Backend { key, .. } => LlmError::SecretStore { provider, key },
    })
}

/// Sends `request`, racing it against `cancel`, and maps a non-success status to a typed
/// error. The error response body is never read: it may echo the prompt.
pub(crate) async fn send(
    provider: &'static str,
    request: RequestBuilder,
    cancel: &CancellationToken,
) -> Result<Response, LlmError> {
    let response = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(LlmError::Cancelled),
        result = request.send() => result.map_err(|e| network_error(provider, &e))?,
    };

    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    tracing::warn!(provider, status = status.as_u16(), "llm request failed");
    Err(match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => LlmError::Unauthorized {
            provider,
            status: status.as_u16(),
        },
        _ => LlmError::Http {
            provider,
            status: status.as_u16(),
        },
    })
}

/// Waits for the next item of `stream`, unless `cancel` fires first.
///
/// `biased` makes the cancel branch win even when the next item is already buffered, so
/// cancelling stops reading right away.
pub(crate) async fn next_or_cancel<S>(
    stream: &mut S,
    cancel: &CancellationToken,
) -> Result<Option<S::Item>, LlmError>
where
    S: Stream + Unpin,
{
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(LlmError::Cancelled),
        item = stream.next() => Ok(item),
    }
}

/// Classifies a reqwest error with a fixed reason. The error's own message is not kept.
pub(crate) fn network_error(provider: &'static str, err: &reqwest::Error) -> LlmError {
    let reason = if err.is_timeout() {
        "timed out"
    } else if err.is_connect() {
        "could not connect"
    } else if err.is_body() || err.is_decode() {
        "connection lost while reading"
    } else {
        "request failed"
    };
    LlmError::Network { provider, reason }
}
