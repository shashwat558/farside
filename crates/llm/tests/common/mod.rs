//! Helpers shared by the provider integration tests. Every test talks to a local wiremock
//! server: none of them reach the real network.

// Each test binary uses a different subset of these helpers.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use prism_llm::{
    CancellationToken, CompletionRequest, DeltaStream, LlmError, Message, Provider, Scrubber,
};
use prism_store::secrets::{MemorySecretStore, SecretStore, SecretValue};

/// A fake API key. Tests assert it never shows up in an error.
pub const FAKE_KEY: &str = "test-key-not-real-0123456789";
/// User text the tests send. Tests assert it never shows up in an error.
pub const PROMPT: &str = "please summarise my private notes";
/// A "secret" inside the user text that the test scrubber replaces.
pub const SECRET_IN_TEXT: &str = "sk-live-SECRET-42";

/// A secret store holding [`FAKE_KEY`] under `key`.
pub fn secrets_with(key: &str) -> Arc<dyn SecretStore> {
    let store = MemorySecretStore::new();
    store.set(key, &SecretValue::new(FAKE_KEY)).unwrap();
    Arc::new(store)
}

/// A secret store with nothing in it.
pub fn empty_secrets() -> Arc<dyn SecretStore> {
    Arc::new(MemorySecretStore::new())
}

/// A request with one user message containing [`PROMPT`].
pub fn request() -> CompletionRequest {
    CompletionRequest::new(vec![Message::user(PROMPT)]).with_max_tokens(64)
}

/// A request whose user text contains [`SECRET_IN_TEXT`].
pub fn request_with_secret() -> CompletionRequest {
    CompletionRequest::new(vec![Message::user(format!("my key is {SECRET_IN_TEXT}"))])
}

/// A scrubber that replaces [`SECRET_IN_TEXT`] with `[scrubbed]`.
pub fn test_scrubber() -> Scrubber {
    Scrubber::new(|text| text.replace(SECRET_IN_TEXT, "[scrubbed]"))
}

/// Reads the whole stream. Returns the joined text, or the first error.
pub async fn collect(provider: &dyn Provider, model: &str) -> Result<String, LlmError> {
    collect_stream(provider.stream(model, request(), CancellationToken::new())).await
}

/// Reads `stream` to the end. Returns the joined text, or the first error.
pub async fn collect_stream(mut stream: DeltaStream) -> Result<String, LlmError> {
    let mut text = String::new();
    while let Some(item) = stream.next().await {
        text.push_str(item?.text.expose());
    }
    Ok(text)
}

/// Checks an error message leaks neither the API key nor the prompt.
pub fn assert_no_leak(err: &LlmError) {
    let shown = format!("{err} {err:?}");
    assert!(
        !shown.contains(FAKE_KEY),
        "error leaks the API key: {shown}"
    );
    assert!(!shown.contains(PROMPT), "error leaks the prompt: {shown}");
}

/// Starts a stream, takes the first delta, cancels, and checks the stream stops with
/// `Cancelled` even though more deltas are buffered.
pub async fn assert_cancel_stops_reading(provider: &dyn Provider, model: &str) {
    let cancel = CancellationToken::new();
    let mut stream = provider.stream(model, request(), cancel.clone());

    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.text.expose(), "Hel");

    cancel.cancel();
    assert!(matches!(
        stream.next().await,
        Some(Err(LlmError::Cancelled))
    ));
    assert!(
        stream.next().await.is_none(),
        "stream kept going after cancel"
    );
}

/// Starts a request the server answers slowly, cancels it, and checks the stream ends
/// with `Cancelled` right away instead of waiting for the response.
pub async fn assert_cancel_aborts_pending_request(provider: &dyn Provider, model: &str) {
    let cancel = CancellationToken::new();
    let mut stream = provider.stream(model, request(), cancel.clone());

    let canceller = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        canceller.cancel();
    });

    let item = tokio::time::timeout(Duration::from_secs(2), stream.next())
        .await
        .expect("cancel did not stop the pending request");
    assert!(matches!(item, Some(Err(LlmError::Cancelled))));
}
