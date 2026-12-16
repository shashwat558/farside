//! wiremock tests for the Ollama provider.

mod common;

use std::time::Duration;

use common::*;
use prism_llm::{CancellationToken, LlmError, OllamaProvider, Provider};
use wiremock::matchers::{body_partial_json, body_string_contains, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const MODEL: &str = "llama3.2";

fn line(text: &str) -> String {
    format!(
        "{{\"model\":\"llama3.2\",\"created_at\":\"2026-01-01T00:00:00Z\",\"message\":{{\"role\":\"assistant\",\"content\":\"{text}\"}},\"done\":false}}\n"
    )
}

/// Two text lines and the final `done` line, which has no trailing newline (the parser must
/// still read it).
fn ndjson_body() -> String {
    format!(
        "{}{}{{\"model\":\"llama3.2\",\"message\":{{\"role\":\"assistant\",\"content\":\"\"}},\"done\":true,\"done_reason\":\"stop\",\"eval_count\":2}}",
        line("Hel"),
        line("lo!"),
    )
}

fn ndjson(body: impl Into<String>) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body.into(), "application/x-ndjson")
}

fn provider(server: &MockServer) -> OllamaProvider {
    OllamaProvider::new().unwrap().with_base_url(server.uri())
}

#[tokio::test]
async fn streamed_deltas_are_assembled_in_order() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .and(body_partial_json(serde_json::json!({
            "model": MODEL,
            "stream": true,
            "options": { "num_predict": 64 },
            "messages": [{ "role": "user", "content": PROMPT }],
        })))
        .respond_with(ndjson(ndjson_body()))
        .expect(1)
        .mount(&server)
        .await;

    let text = collect(&provider(&server), MODEL).await.unwrap();

    assert_eq!(text, "Hello!");
}

#[tokio::test]
async fn user_text_is_scrubbed_before_it_is_sent() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(body_string_contains("my key is [scrubbed]"))
        .respond_with(ndjson(ndjson_body()))
        .expect(1)
        .mount(&server)
        .await;

    let provider = provider(&server).with_scrubber(test_scrubber());
    let stream = provider.stream(MODEL, request_with_secret(), CancellationToken::new());
    collect_stream(stream).await.unwrap();

    let received = server.received_requests().await.unwrap();
    let body = String::from_utf8_lossy(&received[0].body);
    assert!(
        !body.contains(SECRET_IN_TEXT),
        "unscrubbed text reached the wire"
    );
}

#[tokio::test]
async fn http_401_is_unauthorized_and_leaks_nothing() {
    // Ollama behind an authenticating reverse proxy can answer 401.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(401).set_body_string(PROMPT))
        .mount(&server)
        .await;

    let err = collect(&provider(&server), MODEL).await.unwrap_err();

    assert!(matches!(
        err,
        LlmError::Unauthorized {
            provider: "ollama",
            status: 401
        }
    ));
    assert_no_leak(&err);
}

#[tokio::test]
async fn http_500_is_typed_http_error() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(500).set_body_string(format!("{{\"error\":\"{PROMPT}\"}}")),
        )
        .mount(&server)
        .await;

    let err = collect(&provider(&server), MODEL).await.unwrap_err();

    assert!(matches!(
        err,
        LlmError::Http {
            provider: "ollama",
            status: 500
        }
    ));
    assert_no_leak(&err);
}

#[tokio::test]
async fn error_line_mid_stream_is_typed_and_drops_the_message() {
    let server = MockServer::start().await;
    let body = format!(
        "{}{{\"error\":\"model ran out of memory on {PROMPT}\"}}\n",
        line("Hel")
    );
    Mock::given(method("POST"))
        .respond_with(ndjson(body))
        .mount(&server)
        .await;

    let err = collect(&provider(&server), MODEL).await.unwrap_err();

    assert!(matches!(
        err,
        LlmError::Api {
            provider: "ollama",
            ..
        }
    ));
    assert_no_leak(&err);
}

#[tokio::test]
async fn invalid_json_line_is_malformed() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ndjson("not json\n"))
        .mount(&server)
        .await;

    let err = collect(&provider(&server), MODEL).await.unwrap_err();
    assert!(matches!(
        err,
        LlmError::Malformed {
            provider: "ollama",
            ..
        }
    ));
}

#[tokio::test]
async fn stream_without_done_is_incomplete() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ndjson(line("Hel")))
        .mount(&server)
        .await;

    let err = collect(&provider(&server), MODEL).await.unwrap_err();
    assert!(matches!(err, LlmError::Incomplete { provider: "ollama" }));
}

#[tokio::test]
async fn cancel_stops_reading_the_stream() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ndjson(ndjson_body()))
        .mount(&server)
        .await;

    assert_cancel_stops_reading(&provider(&server), MODEL).await;
}

#[tokio::test]
async fn cancel_aborts_a_pending_request() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ndjson(ndjson_body()).set_delay(Duration::from_secs(30)))
        .mount(&server)
        .await;

    assert_cancel_aborts_pending_request(&provider(&server), MODEL).await;
}

#[tokio::test]
async fn default_provider_sends_exactly_privacy_scrub_output() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(body_partial_json(serde_json::json!({
            "messages": [{
                "role": "user",
                "content": prism_privacy::scrub(TEXT_FOR_DEFAULT_SCRUB),
            }],
        })))
        .respond_with(ndjson(ndjson_body()))
        .expect(1)
        .mount(&server)
        .await;

    let request =
        prism_llm::CompletionRequest::new(vec![prism_llm::Message::user(TEXT_FOR_DEFAULT_SCRUB)]);
    let stream = provider(&server).stream(MODEL, request, CancellationToken::new());
    assert_eq!(collect_stream(stream).await.unwrap(), "Hello!");
}

#[tokio::test]
async fn redirect_is_not_followed_so_prompt_stays_put() {
    let base = MockServer::start().await;
    let target = MockServer::start().await;
    mount_redirect(&base, &target).await;

    assert_redirect_not_followed(&provider(&base), MODEL, &target).await;
}

#[tokio::test]
async fn dropping_the_stream_closes_the_connection() {
    let (url, closed) = spawn_trickle_server("application/x-ndjson", line("Hel")).await;
    let provider = OllamaProvider::new().unwrap().with_base_url(url);

    assert_drop_closes_connection(&provider, MODEL, closed).await;
}
