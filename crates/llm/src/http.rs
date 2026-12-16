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
        // Never follow redirects. reqwest's default policy follows cross-host redirects,
        // keeps custom headers such as `x-api-key`, and re-sends the POST body on 307/308,
        // so a redirect could hand the API key and the prompt to another host. A 3xx is
        // returned as `LlmError::Http` by `send` instead.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| LlmError::ClientSetup { provider })
}

/// Checks a base URL that API keys and prompts will be sent to.
///
/// `https` is always allowed. Plain `http` is allowed only for a loopback host (`localhost`,
/// `127.0.0.0/8`, `::1`), where traffic never leaves the machine (a local proxy, or a mock
/// server in tests). Returns the URL unchanged on success.
pub(crate) fn validate_base_url(
    provider: &'static str,
    base_url: &str,
) -> Result<String, LlmError> {
    let invalid = |reason| LlmError::InvalidBaseUrl { provider, reason };
    let url = reqwest::Url::parse(base_url).map_err(|_| invalid("not a valid URL"))?;
    match url.scheme() {
        "https" => Ok(base_url.to_owned()),
        "http" => {
            let loopback = match url.host() {
                Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                None => false,
            };
            if loopback {
                Ok(base_url.to_owned())
            } else {
                Err(invalid("plain http is only allowed for localhost"))
            }
        }
        _ => Err(invalid("scheme must be https")),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn check(url: &str) -> Result<String, LlmError> {
        validate_base_url("test", url)
    }

    #[test]
    fn https_is_allowed_anywhere() {
        assert!(check("https://api.anthropic.com").is_ok());
        assert!(check("https://openrouter.ai/api/v1").is_ok());
    }

    #[test]
    fn plain_http_is_allowed_only_for_loopback() {
        assert!(check("http://localhost:8080").is_ok());
        assert!(check("http://LOCALHOST").is_ok());
        assert!(check("http://127.0.0.1:1234").is_ok());
        assert!(check("http://127.1.2.3").is_ok());
        assert!(check("http://[::1]:9000/v1").is_ok());

        for remote in [
            "http://api.anthropic.com",
            "http://192.168.1.10:8080",
            "http://localhost.evil.example",
            "http://[2001:db8::1]",
        ] {
            assert!(
                matches!(
                    check(remote),
                    Err(LlmError::InvalidBaseUrl {
                        provider: "test",
                        ..
                    })
                ),
                "{remote} should be rejected"
            );
        }
    }

    #[test]
    fn other_schemes_and_garbage_are_rejected() {
        assert!(matches!(
            check("ftp://localhost"),
            Err(LlmError::InvalidBaseUrl { .. })
        ));
        assert!(matches!(
            check("not a url"),
            Err(LlmError::InvalidBaseUrl { .. })
        ));
    }
}
