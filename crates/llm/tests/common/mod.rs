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

/// A scrubber whose extra step replaces [`SECRET_IN_TEXT`] with `[scrubbed]`.
pub fn test_scrubber() -> Scrubber {
    Scrubber::with_extra(|text| text.replace(SECRET_IN_TEXT, "[scrubbed]"))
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

/// Mounts a `307 Temporary Redirect` on `base` pointing at `target`, and a catch-all on
/// `target` that must never be hit.
pub async fn mount_redirect(base: &wiremock::MockServer, target: &wiremock::MockServer) {
    use wiremock::{matchers::any, Mock, ResponseTemplate};

    Mock::given(any())
        .respond_with(
            ResponseTemplate::new(307)
                .insert_header("location", format!("{}/stolen", target.uri())),
        )
        .mount(base)
        .await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .named("redirect target")
        .mount(target)
        .await;
}

/// Checks a redirect is reported as `Http { status: 307 }` and never followed: the target
/// server got no request, so neither the key nor the prompt reached it.
pub async fn assert_redirect_not_followed(
    provider: &dyn Provider,
    model: &str,
    target: &wiremock::MockServer,
) {
    let err = collect(provider, model).await.unwrap_err();
    assert!(
        matches!(err, LlmError::Http { status: 307, .. }),
        "expected Http 307, got {err:?}"
    );
    assert_no_leak(&err);
    assert!(target.received_requests().await.unwrap().is_empty());
}

/// A one-shot HTTP server that sends `first_chunk` as the start of a chunked response and
/// then keeps the connection open. The returned receiver fires once the client closes the
/// connection. wiremock sends whole bodies at once, so it cannot show this.
pub async fn spawn_trickle_server(
    content_type: &'static str,
    first_chunk: String,
) -> (String, tokio::sync::oneshot::Receiver<()>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (closed_tx, closed_rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        // Wait for the end of the request headers before answering.
        let mut seen = Vec::new();
        let mut buf = [0u8; 4096];
        while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = socket.read(&mut buf).await.unwrap();
            assert!(n > 0, "client closed before sending a request");
            seen.extend_from_slice(&buf[..n]);
        }
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: {content_type}\r\ntransfer-encoding: chunked\r\n\r\n{:x}\r\n{first_chunk}\r\n",
            first_chunk.len()
        );
        socket.write_all(head.as_bytes()).await.unwrap();
        socket.flush().await.unwrap();
        // Never finish the body. Read (and ignore any rest of the request) until the client
        // hangs up: read returns 0 or fails.
        loop {
            match socket.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
        let _ = closed_tx.send(());
    });
    (url, closed_rx)
}

/// Reads the first delta from a stream served by [`spawn_trickle_server`], drops the
/// stream, and checks the connection is closed (no further reads).
pub async fn assert_drop_closes_connection(
    provider: &dyn Provider,
    model: &str,
    closed: tokio::sync::oneshot::Receiver<()>,
) {
    let mut stream = provider.stream(model, request(), CancellationToken::new());
    let first = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("no first delta")
        .unwrap()
        .unwrap();
    assert_eq!(first.text.expose(), "Hel");

    drop(stream);

    tokio::time::timeout(Duration::from_secs(5), closed)
        .await
        .expect("connection still open after the stream was dropped")
        .unwrap();
}

/// User text with a secret-looking token, for the default-scrub tests.
pub const TEXT_FOR_DEFAULT_SCRUB: &str = "my token is sk-live-abc123 ok";
