//! wiremock tests for the Anthropic Messages API provider.

mod common;

use std::time::Duration;

use common::*;
use prism_llm::{
    AnthropicProvider, CancellationToken, LlmError, Provider, ANTHROPIC_API_KEY_SECRET,
};
use wiremock::matchers::{body_partial_json, body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const MODEL: &str = "claude-haiku-5-5";

/// An SSE body in the documented event order, with a ping and two text deltas.
fn sse_body() -> String {
    [
        r#"event: message_start
data: {"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","content":[],"model":"claude-haiku-5-5","stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":1}}}"#,
        r#"event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
        r#"event: ping
data: {"type":"ping"}"#,
        r#"event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}"#,
        r#"event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"lo!"}}"#,
        r#"event: content_block_stop
data: {"type":"content_block_stop","index":0}"#,
        r#"event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":2}}"#,
        r#"event: message_stop
data: {"type":"message_stop"}"#,
    ]
    .join("\n\n")
        + "\n\n"
}

fn sse(body: impl Into<String>) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body.into(), "text/event-stream")
}

async fn provider(server: &MockServer) -> AnthropicProvider {
    AnthropicProvider::new(secrets_with(ANTHROPIC_API_KEY_SECRET))
        .unwrap()
        .with_base_url(server.uri())
        .unwrap()
}

#[tokio::test]
async fn streamed_deltas_are_assembled_in_order() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", FAKE_KEY))
        .and(header("anthropic-version", "2026-10-21"))
        .and(body_partial_json(serde_json::json!({
            "model": MODEL,
            "max_tokens": 64,
            "stream": true,
            "messages": [{ "role": "user", "content": PROMPT }],
        })))
        .respond_with(sse(sse_body()))
        .expect(1)
        .mount(&server)
        .await;

    let text = collect(&provider(&server).await, MODEL).await.unwrap();

    assert_eq!(text, "Hello!");
}

#[tokio::test]
async fn system_prompt_is_sent_as_top_level_field() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(body_partial_json(
            serde_json::json!({ "system": "be brief" }),
        ))
        .respond_with(sse(sse_body()))
        .expect(1)
        .mount(&server)
        .await;

    let request = request().with_system("be brief");
    let stream = provider(&server)
        .await
        .stream(MODEL, request, CancellationToken::new());
    assert_eq!(collect_stream(stream).await.unwrap(), "Hello!");
}

#[tokio::test]
async fn user_text_is_scrubbed_before_it_is_sent() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(body_string_contains("my key is [scrubbed]"))
        .respond_with(sse(sse_body()))
        .expect(1)
        .mount(&server)
        .await;

    let provider = provider(&server).await.with_scrubber(test_scrubber());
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
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(401).set_body_string(format!(
            r#"{{"type":"error","error":{{"type":"authentication_error","message":"bad key {FAKE_KEY} for {PROMPT}"}}}}"#
        )))
        .mount(&server)
        .await;

    let err = collect(&provider(&server).await, MODEL).await.unwrap_err();

    assert!(matches!(
        err,
        LlmError::Unauthorized {
            provider: "anthropic",
            status: 401
        }
    ));
    assert_no_leak(&err);
}

#[tokio::test]
async fn http_500_is_typed_http_error() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string(PROMPT))
        .mount(&server)
        .await;

    let err = collect(&provider(&server).await, MODEL).await.unwrap_err();

    assert!(matches!(
        err,
        LlmError::Http {
            provider: "anthropic",
            status: 500
        }
    ));
    assert_no_leak(&err);
}

#[tokio::test]
async fn error_event_mid_stream_is_typed_and_keeps_only_the_kind() {
    let server = MockServer::start().await;
    let body = format!(
        "event: content_block_delta\ndata: {{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"text_delta\",\"text\":\"Hel\"}}}}\n\n\
         event: error\ndata: {{\"type\":\"error\",\"error\":{{\"type\":\"overloaded_error\",\"message\":\"{PROMPT}\"}}}}\n\n"
    );
    Mock::given(method("POST"))
        .respond_with(sse(body))
        .mount(&server)
        .await;

    let err = collect(&provider(&server).await, MODEL).await.unwrap_err();

    match &err {
        LlmError::Api { kind, .. } => assert_eq!(kind, "overloaded_error"),
        other => panic!("expected Api error, got {other:?}"),
    }
    assert_no_leak(&err);
}

#[tokio::test]
async fn stream_without_message_stop_is_incomplete() {
    let server = MockServer::start().await;
    let body = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hel\"}}\n\n";
    Mock::given(method("POST"))
        .respond_with(sse(body))
        .mount(&server)
        .await;

    let err = collect(&provider(&server).await, MODEL).await.unwrap_err();
    assert!(matches!(
        err,
        LlmError::Incomplete {
            provider: "anthropic"
        }
    ));
}

#[tokio::test]
async fn missing_api_key_fails_before_any_request() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sse(sse_body()))
        .expect(0)
        .mount(&server)
        .await;

    let provider = AnthropicProvider::new(empty_secrets())
        .unwrap()
        .with_base_url(server.uri())
        .unwrap();
    let err = collect(&provider, MODEL).await.unwrap_err();

    assert!(
        matches!(err, LlmError::MissingApiKey { ref key, .. } if key == ANTHROPIC_API_KEY_SECRET)
    );
}

#[tokio::test]
async fn cancel_stops_reading_the_stream() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sse(sse_body()))
        .mount(&server)
        .await;

    assert_cancel_stops_reading(&provider(&server).await, MODEL).await;
}

#[tokio::test]
async fn cancel_aborts_a_pending_request() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sse(sse_body()).set_delay(Duration::from_secs(30)))
        .mount(&server)
        .await;

    assert_cancel_aborts_pending_request(&provider(&server).await, MODEL).await;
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
        .respond_with(sse(sse_body()))
        .expect(1)
        .mount(&server)
        .await;

    let request =
        prism_llm::CompletionRequest::new(vec![prism_llm::Message::user(TEXT_FOR_DEFAULT_SCRUB)]);
    let stream = provider(&server)
        .await
        .stream(MODEL, request, CancellationToken::new());
    assert_eq!(collect_stream(stream).await.unwrap(), "Hello!");
}

#[tokio::test]
async fn redirect_is_not_followed_so_key_and_prompt_stay_put() {
    let base = MockServer::start().await;
    let target = MockServer::start().await;
    mount_redirect(&base, &target).await;

    assert_redirect_not_followed(&provider(&base).await, MODEL, &target).await;
}

#[tokio::test]
async fn plain_http_base_url_to_remote_host_is_rejected() {
    let result = AnthropicProvider::new(secrets_with(ANTHROPIC_API_KEY_SECRET))
        .unwrap()
        .with_base_url("http://api.anthropic.com");
    assert!(matches!(
        result,
        Err(LlmError::InvalidBaseUrl {
            provider: "anthropic",
            ..
        })
    ));
}

#[tokio::test]
async fn dropping_the_stream_closes_the_connection() {
    let first = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hel\"}}\n\n";
    let (url, closed) = spawn_trickle_server("text/event-stream", first.to_owned()).await;
    let provider = AnthropicProvider::new(secrets_with(ANTHROPIC_API_KEY_SECRET))
        .unwrap()
        .with_base_url(url)
        .unwrap();

    assert_drop_closes_connection(&provider, MODEL, closed).await;
}
