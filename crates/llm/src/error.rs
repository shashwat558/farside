//! Errors from the LLM layer.
//!
//! Hard rule 4: no variant carries prompt text, completion text, response bodies or API keys.
//! Only provider names, secret key *names*, HTTP status codes and fixed reasons.

/// Everything that can go wrong while streaming a completion.
#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    /// The HTTP client could not be built (TLS setup failed).
    #[error("{provider}: could not build the HTTP client")]
    ClientSetup { provider: &'static str },
    /// A configured base URL was rejected (not a URL, or plain `http` to a remote host).
    #[error("{provider}: invalid base URL ({reason})")]
    InvalidBaseUrl {
        provider: &'static str,
        reason: &'static str,
    },
    /// No API key is stored in the keychain under this name.
    #[error("{provider}: no API key stored under `{key}`")]
    MissingApiKey { provider: &'static str, key: String },
    /// The keychain could not be read.
    #[error("{provider}: could not read API key `{key}` from the keychain")]
    SecretStore { provider: &'static str, key: String },
    /// The provider rejected the credentials (HTTP 401 or 403).
    #[error("{provider}: unauthorized (HTTP {status}), check the API key")]
    Unauthorized { provider: &'static str, status: u16 },
    /// Any other non-success HTTP status. The response body is not kept: it may echo input.
    #[error("{provider}: request failed with HTTP {status}")]
    Http { provider: &'static str, status: u16 },
    /// The request could not be sent or the connection broke.
    #[error("{provider}: network error ({reason})")]
    Network {
        provider: &'static str,
        reason: &'static str,
    },
    /// The provider sent an error event inside the stream. `kind` is the provider's error
    /// type (for example `overloaded_error`), never its free-text message.
    #[error("{provider}: provider error `{kind}`")]
    Api {
        provider: &'static str,
        kind: String,
    },
    /// A chunk of the stream could not be parsed.
    #[error("{provider}: malformed stream ({reason})")]
    Malformed {
        provider: &'static str,
        reason: &'static str,
    },
    /// The connection closed before the provider said the completion was finished.
    #[error("{provider}: stream ended before the completion finished")]
    Incomplete { provider: &'static str },
    /// The caller cancelled the request through its cancellation token.
    #[error("request cancelled")]
    Cancelled,
    /// The router has no provider registered for the tier's provider kind.
    #[error("no provider configured for `{0}`")]
    ProviderNotConfigured(&'static str),
}

/// Keeps a provider-supplied error kind only if it looks like an identifier
/// (`overloaded_error`, `429`), so free text from the provider never lands in an error.
pub(crate) fn sanitize_kind(kind: &str) -> String {
    let looks_like_id = !kind.is_empty()
        && kind.len() <= 64
        && kind
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.');
    if looks_like_id {
        kind.to_owned()
    } else {
        "unknown".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_kind_keeps_identifiers_and_drops_free_text() {
        assert_eq!(sanitize_kind("overloaded_error"), "overloaded_error");
        assert_eq!(sanitize_kind("429"), "429");
        assert_eq!(sanitize_kind("your prompt was: hello"), "unknown");
        assert_eq!(sanitize_kind(""), "unknown");
    }
}
