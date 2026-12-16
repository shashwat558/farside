//! wiremock tests for the OpenAI-compatible provider, set up as OpenRouter.

mod common;

use std::time::Duration;

use common::*;
use prism_llm::{
    CancellationToken, LlmError, OpenAiCompatibleProvider, Provider, OPENROUTER_API_KEY_SECRET,
};
use wiremock::matchers::{body_partial_json, body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const MODEL: &str = "anthropic/claude-haiku-5-5";

fn chunk(text: &str) -> String {
    format!(
        "data: {{\"id\":\"gen-1\",\"object\":\"chat.completion.chunk\",\"choices\":[{{\"index\":0,\"delta\":{{\"role\":\"assistant\",\"content\":\"{text}\"}},\"finish_reason\":null}}]}}\n\n"
    )
}

/// Two text chunks, OpenRouter's keep-alive comment, an empty final chunk and `[DONE]`.
fn sse_body() -> String {
    format!(
        ": OPENROUTER PROCESSING\n\n{}{}data: {{\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\ndata: [DONE]\n\n",
        chunk("Hel"),
        chunk("lo!"),
    )
}

fn sse(body: impl Into<String>) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body.into(), "text/event-stream")
}

fn provider(server: &MockServer) -> OpenAiCompatibleProvider {
    OpenAiCompatibleProvider::openrouter(secrets_with(OPENROUTER_API_KEY_SECRET))
        .unwrap()
        .with_base_url(server.uri())
        .unwrap()
}

#[tokio::test]
async fn streamed_deltas_are_assembled_in_order() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .and(header(
            "authorization",
            format!("Bearer {FAKE_KEY}").as_str(),
        ))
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

    let text = collect(&provider(&server), MODEL).await.unwrap();

    assert_eq!(text, "Hello!");
}

#[tokio::test]
async fn system_prompt_is_sent_as_first_message() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(body_partial_json(serde_json::json!({
            "messages": [
                { "role": "system", "content": "be brief" },
                { "role": "user", "content": PROMPT },
            ],
        })))
        .respond_with(sse(sse_body()))
        .expect(1)
        .mount(&server)
        .await;

    let stream = provider(&server).stream(
        MODEL,
        request().with_system("be brief"),
        CancellationToken::new(),
    );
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
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(401).set_body_string(format!(
            r#"{{"error":{{"code":401,"message":"bad key {FAKE_KEY} for {PROMPT}"}}}}"#
        )))
        .mount(&server)
        .await;

    let err = collect(&provider(&server), MODEL).await.unwrap_err();

    assert!(matches!(
        err,
        LlmError::Unauthorized {
            provider: "openrouter",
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

    let err = collect(&provider(&server), MODEL).await.unwrap_err();

    assert!(matches!(
        err,
        LlmError::Http {
            provider: "openrouter",
            status: 500
        }
    ));
    assert_no_leak(&err);
}

#[tokio::test]
async fn error_chunk_mid_stream_is_typed_and_keeps_only_the_code() {
    let server = MockServer::start().await;
    let body = format!(
        "{}data: {{\"error\":{{\"code\":502,\"message\":\"{PROMPT}\"}}}}\n\n",
        chunk("Hel")
    );
    Mock::given(method("POST"))
        .respond_with(sse(body))
        .mount(&server)
        .await;

    let err = collect(&provider(&server), MODEL).await.unwrap_err();

    match &err {
        LlmError::Api { kind, .. } => assert_eq!(kind, "502"),
        other => panic!("expected Api error, got {other:?}"),
    }
    assert_no_leak(&err);
}

#[tokio::test]
async fn stream_without_done_is_incomplete() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sse(chunk("Hel")))
        .mount(&server)
        .await;

    let err = collect(&provider(&server), MODEL).await.unwrap_err();
    assert!(matches!(
        err,
        LlmError::Incomplete {
            provider: "openrouter"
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

    let provider = OpenAiCompatibleProvider::openrouter(empty_secrets())
        .unwrap()
        .with_base_url(server.uri())
        .unwrap();
    let err = collect(&provider, MODEL).await.unwrap_err();

    assert!(
        matches!(err, LlmError::MissingApiKey { ref key, .. } if key == OPENROUTER_API_KEY_SECRET)
    );
}

#[tokio::test]
async fn generic_provider_uses_its_own_name_base_url_and_key() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header(
            "authorization",
            format!("Bearer {FAKE_KEY}").as_str(),
        ))
        .respond_with(sse(sse_body()))
        .expect(1)
        .mount(&server)
        .await;

    let provider = OpenAiCompatibleProvider::new(
        "other",
        format!("{}/v1/", server.uri()),
        secrets_with("other_api_key"),
        "other_api_key",
    )
    .unwrap();

    assert_eq!(provider.name(), "other");
    assert_eq!(collect(&provider, "some-model").await.unwrap(), "Hello!");
}

#[tokio::test]
async fn cancel_stops_reading_the_stream() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sse(sse_body()))
        .mount(&server)
        .await;

    assert_cancel_stops_reading(&provider(&server), MODEL).await;
}

#[tokio::test]
async fn cancel_aborts_a_pending_request() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sse(sse_body()).set_delay(Duration::from_secs(30)))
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
        .respond_with(sse(sse_body()))
        .expect(1)
        .mount(&server)
        .await;

    let request =
        prism_llm::CompletionRequest::new(vec![prism_llm::Message::user(TEXT_FOR_DEFAULT_SCRUB)]);
    let stream = provider(&server).stream(MODEL, request, CancellationToken::new());
    assert_eq!(collect_stream(stream).await.unwrap(), "Hello!");
}

#[tokio::test]
async fn redirect_is_not_followed_so_key_and_prompt_stay_put() {
    let base = MockServer::start().await;
    let target = MockServer::start().await;
    mount_redirect(&base, &target).await;

    assert_redirect_not_followed(&provider(&base), MODEL, &target).await;
}

#[tokio::test]
async fn plain_http_base_url_to_remote_host_is_rejected() {
    let secrets = secrets_with(OPENROUTER_API_KEY_SECRET);
    let via_builder = OpenAiCompatibleProvider::openrouter(secrets.clone())
        .unwrap()
        .with_base_url("http://openrouter.ai/api/v1");
    assert!(matches!(
        via_builder,
        Err(LlmError::InvalidBaseUrl {
            provider: "openrouter",
            ..
        })
    ));

    let via_new = OpenAiCompatibleProvider::new("other", "http://10.0.0.5/v1", secrets, "k");
    assert!(matches!(
        via_new,
        Err(LlmError::InvalidBaseUrl {
            provider: "other",
            ..
        })
    ));
}

#[tokio::test]
async fn dropping_the_stream_closes_the_connection() {
    let (url, closed) = spawn_trickle_server("text/event-stream", chunk("Hel")).await;
    let provider = OpenAiCompatibleProvider::openrouter(secrets_with(OPENROUTER_API_KEY_SECRET))
        .unwrap()
        .with_base_url(url)
        .unwrap();

    assert_drop_closes_connection(&provider, MODEL, closed).await;
}
