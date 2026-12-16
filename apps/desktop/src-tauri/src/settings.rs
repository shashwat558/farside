//! Settings window logic: non-secret settings, API keys and "Test connection".
//!
//! Everything here is a plain function over [`SecretStore`] and [`Provider`] so it can be
//! unit tested with [`prism_store::secrets::MemorySecretStore`] and a fake provider. The
//! `#[tauri::command]` wrappers in `commands.rs` only fetch app state and call into here.
//!
//! Privacy (hard rules 4 and 9):
//! - API keys go straight into the keychain. No function here returns a key; the UI can only
//!   ask whether one is stored ([`has_api_key`]).
//! - Errors are built from fixed strings. They never contain the key or the test reply text.
//! - The test reply is streamed to the UI only. It is never logged.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures::StreamExt;
use prism_llm::{
    AnthropicProvider, CancellationToken, CompletionRequest, LlmError, Message, ModelChoice,
    OllamaProvider, OpenAiCompatibleProvider, Provider, ProviderKind, TierConfig,
    ANTHROPIC_API_KEY_SECRET, OPENROUTER_API_KEY_SECRET,
};
use prism_store::secrets::{SecretError, SecretStore, SecretValue};
use serde::{Deserialize, Serialize};

/// Keychain entries the settings window may write. Anything else is rejected, so the UI
/// cannot use `save_api_key` to overwrite unrelated keychain entries (OAuth tokens, later).
pub const API_KEY_NAMES: [&str; 2] = [ANTHROPIC_API_KEY_SECRET, OPENROUTER_API_KEY_SECRET];

/// Longest model id we accept. Real ids are well under this.
const MAX_MODEL_LEN: usize = 200;
/// Longest API key we accept. Real keys are a few hundred bytes at most.
const MAX_KEY_LEN: usize = 1024;

/// The prompt sent by "Test connection". Fixed text: no user content leaves the machine.
const TEST_PROMPT: &str = "Reply with the word ok.";
/// Token cap for the test reply, so a test costs next to nothing.
const TEST_MAX_TOKENS: u32 = 16;
/// Characters of the reply forwarded to the UI. Anything past this is dropped.
pub const TEST_REPLY_MAX_CHARS: usize = 200;
/// How long a test may take end to end before it is reported as a timeout.
pub const TEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Light, dark or follow the OS.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    Light,
    Dark,
    #[default]
    System,
}

/// The non-secret settings, persisted with the Tauri store plugin. Holds no API keys.
///
/// `#[serde(default)]` fills a field missing from the stored JSON (an older file, or a field
/// added in a later version) with its default, so the user's other values are kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Provider and model for the `fast` and `smart` tiers.
    pub llm: TierConfig,
    pub theme: Theme,
}

impl Settings {
    /// Reads settings from the stored JSON value. Missing or unreadable data (an older or
    /// hand-edited file) falls back to the defaults instead of failing app start.
    pub fn from_stored(value: Option<serde_json::Value>) -> Self {
        match value.map(serde_json::from_value::<Settings>) {
            Some(Ok(settings)) => settings,
            Some(Err(_)) => {
                tracing::warn!("stored settings are unreadable, using defaults");
                Self::default()
            }
            None => Self::default(),
        }
    }

    /// Checks the settings before they are saved.
    pub fn validate(&self) -> Result<(), SettingsError> {
        validate_model(&self.llm.fast)?;
        validate_model(&self.llm.smart)
    }
}

fn validate_model(choice: &ModelChoice) -> Result<(), SettingsError> {
    let model = choice.model.trim();
    if model.is_empty() || model.len() > MAX_MODEL_LEN || model.len() != choice.model.len() {
        return Err(SettingsError::new(
            ErrorKind::InvalidInput,
            "Enter a model id without leading or trailing spaces.",
        ));
    }
    Ok(())
}

/// What went wrong, as a stable tag the UI can switch on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    InvalidInput,
    Keychain,
    MissingKey,
    InvalidKey,
    Unreachable,
    Timeout,
    Provider,
    Store,
}

/// The error every settings command rejects with. `message` is user-facing and built from
/// fixed strings plus provider names and status codes only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{message}")]
pub struct SettingsError {
    pub kind: ErrorKind,
    pub message: String,
}

impl SettingsError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

fn check_key_name(name: &str) -> Result<(), SettingsError> {
    if API_KEY_NAMES.contains(&name) {
        Ok(())
    } else {
        Err(SettingsError::new(
            ErrorKind::InvalidInput,
            "Unknown API key name.",
        ))
    }
}

/// Keychain failures. The key name is ours (not user content), the value is never included.
fn keychain_error(_: SecretError) -> SettingsError {
    SettingsError::new(
        ErrorKind::Keychain,
        "Could not reach the system keychain. Make sure it is unlocked and try again.",
    )
}

/// Stores an API key in the keychain. Leading and trailing whitespace (from pasting) is
/// trimmed. Returns nothing: the key is never sent back to the UI.
pub fn save_api_key(
    secrets: &dyn SecretStore,
    name: &str,
    value: &SecretValue,
) -> Result<(), SettingsError> {
    check_key_name(name)?;
    let trimmed = value.expose().trim();
    if trimmed.is_empty() || trimmed.len() > MAX_KEY_LEN {
        return Err(SettingsError::new(
            ErrorKind::InvalidInput,
            "Enter an API key.",
        ));
    }
    secrets
        .set(name, &SecretValue::new(trimmed))
        .map_err(keychain_error)?;
    tracing::info!(name, "api key saved");
    Ok(())
}

/// Whether a key is stored under `name`. The value itself is read and dropped right away.
pub fn has_api_key(secrets: &dyn SecretStore, name: &str) -> Result<bool, SettingsError> {
    check_key_name(name)?;
    match secrets.get(name) {
        Ok(_) => Ok(true),
        Err(SecretError::NotFound { .. }) => Ok(false),
        Err(err) => Err(keychain_error(err)),
    }
}

/// Builds the provider for `kind`. Keyed providers read their key from `secrets` when the
/// request starts, so a key saved after this call is still picked up.
pub fn build_provider(
    kind: ProviderKind,
    secrets: Arc<dyn SecretStore>,
) -> Result<Arc<dyn Provider>, SettingsError> {
    let provider: Result<Arc<dyn Provider>, LlmError> = match kind {
        ProviderKind::Anthropic => AnthropicProvider::new(secrets).map(|p| Arc::new(p) as _),
        ProviderKind::OpenRouter => {
            OpenAiCompatibleProvider::openrouter(secrets).map(|p| Arc::new(p) as _)
        }
        ProviderKind::Ollama => OllamaProvider::new().map(|p| Arc::new(p) as _),
    };
    provider.map_err(|err| user_facing(kind, &err))
}

/// Tracks running connection tests so they can all be stopped at once, for example when the
/// settings window is hidden or closed and nobody would see the result any more.
///
/// Each test gets a child of one parent [`CancellationToken`]. [`Self::cancel_all`] cancels the
/// parent (which cancels every child) and swaps in a fresh parent for later tests.
#[derive(Debug, Default)]
pub struct ConnectionTests {
    parent: Mutex<CancellationToken>,
}

impl ConnectionTests {
    /// A token for a new test. It is cancelled by the next [`Self::cancel_all`].
    pub fn start(&self) -> CancellationToken {
        // A poisoned lock only means another thread panicked mid-swap; the token is still usable.
        self.parent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .child_token()
    }

    /// Cancels every test started so far. Tests started afterwards are not affected.
    pub fn cancel_all(&self) {
        let mut parent = self.parent.lock().unwrap_or_else(PoisonError::into_inner);
        parent.cancel();
        *parent = CancellationToken::new();
    }
}

/// Result of a successful connection test. Counts only, no reply text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TestOutcome {
    pub elapsed_ms: u64,
}

/// Sends a tiny fixed prompt to `model` on `provider` and passes each reply delta to
/// `on_delta` (at most [`TEST_REPLY_MAX_CHARS`] characters in total).
///
/// Succeeds once the stream finishes without error and produced some text. Fails with a
/// user-facing [`SettingsError`] on any [`LlmError`], after `timeout`, or as soon as `cancel`
/// is cancelled (see [`ConnectionTests`]).
pub async fn test_connection(
    kind: ProviderKind,
    provider: &dyn Provider,
    model: &str,
    timeout: Duration,
    cancel: CancellationToken,
    mut on_delta: impl FnMut(&str),
) -> Result<TestOutcome, SettingsError> {
    validate_model(&ModelChoice::new(kind, model))?;
    let started = Instant::now();
    let request =
        CompletionRequest::new(vec![Message::user(TEST_PROMPT)]).with_max_tokens(TEST_MAX_TOKENS);
    let mut stream = provider.stream(model, request, cancel.clone());

    let mut forwarded = 0usize;
    let run = async {
        while let Some(item) = stream.next().await {
            let delta = item.map_err(|err| user_facing(kind, &err))?;
            let remaining = TEST_REPLY_MAX_CHARS.saturating_sub(forwarded);
            if remaining == 0 {
                // Enough to show the provider answers; stop reading.
                break;
            }
            let text: String = delta.text.expose().chars().take(remaining).collect();
            forwarded += text.chars().count();
            if !text.is_empty() {
                on_delta(&text);
            }
        }
        Ok::<(), SettingsError>(())
    };

    // `None` means `cancel` fired first. The provider also sees the token and stops its request.
    let result = cancel
        .run_until_cancelled(tokio::time::timeout(timeout, run))
        .await;
    // Stop the request in every case (finished, failed, timed out or cancelled).
    cancel.cancel();
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let Some(result) = result else {
        tracing::info!(
            provider = kind.as_str(),
            elapsed_ms,
            "connection test cancelled"
        );
        return Err(user_facing(kind, &LlmError::Cancelled));
    };
    match result {
        Err(_) => {
            tracing::info!(
                provider = kind.as_str(),
                elapsed_ms,
                "connection test timed out"
            );
            Err(SettingsError::new(
                ErrorKind::Timeout,
                format!(
                    "{} did not answer within {} seconds.",
                    display_name(kind),
                    timeout.as_secs()
                ),
            ))
        }
        Ok(Err(err)) => {
            tracing::info!(provider = kind.as_str(), elapsed_ms, kind = ?err.kind, "connection test failed");
            Err(err)
        }
        Ok(Ok(())) if forwarded == 0 => Err(SettingsError::new(
            ErrorKind::Provider,
            format!("{} answered with an empty reply.", display_name(kind)),
        )),
        Ok(Ok(())) => {
            // Counts and timings only (hard rule 4): never the reply text.
            tracing::info!(
                provider = kind.as_str(),
                elapsed_ms,
                chars = forwarded,
                "connection test passed"
            );
            Ok(TestOutcome { elapsed_ms })
        }
    }
}

/// Provider name as shown to the user.
fn display_name(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Anthropic => "Anthropic",
        ProviderKind::OpenRouter => "OpenRouter",
        ProviderKind::Ollama => "Ollama",
    }
}

/// Maps an [`LlmError`] to a message the user can act on. [`LlmError`] already carries no
/// key or completion text; this only turns it into plain language.
pub fn user_facing(kind: ProviderKind, err: &LlmError) -> SettingsError {
    let name = display_name(kind);
    match err {
        LlmError::MissingApiKey { .. } => SettingsError::new(
            ErrorKind::MissingKey,
            format!("No {name} API key saved. Add one under API keys first."),
        ),
        LlmError::SecretStore { .. } => SettingsError::new(
            ErrorKind::Keychain,
            "Could not read the API key from the system keychain.",
        ),
        LlmError::Unauthorized { status, .. } => SettingsError::new(
            ErrorKind::InvalidKey,
            format!("{name} rejected the API key (HTTP {status}). Check that it is correct."),
        ),
        LlmError::Network { reason, .. } if kind == ProviderKind::Ollama => SettingsError::new(
            ErrorKind::Unreachable,
            format!(
                "Could not reach Ollama at http://localhost:11434 ({reason}). Is Ollama running? Start it with `ollama serve`."
            ),
        ),
        LlmError::Network { reason, .. } => SettingsError::new(
            ErrorKind::Unreachable,
            format!("Could not reach {name} ({reason}). Check your internet connection."),
        ),
        LlmError::Http { status: 404, .. } => SettingsError::new(
            ErrorKind::Provider,
            format!("{name} does not know this model (HTTP 404). Check the model id."),
        ),
        LlmError::Http { status, .. } => SettingsError::new(
            ErrorKind::Provider,
            format!("{name} returned an error (HTTP {status})."),
        ),
        LlmError::Api { kind: api_kind, .. } => SettingsError::new(
            ErrorKind::Provider,
            format!("{name} reported an error ({api_kind})."),
        ),
        LlmError::Cancelled => SettingsError::new(ErrorKind::Timeout, "The test was cancelled."),
        // Setup, URL, parsing and routing problems: not something the user can fix here,
        // so show the typed error text, which carries no secrets (see `LlmError` docs).
        other => SettingsError::new(ErrorKind::Provider, other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use prism_llm::{Delta, DeltaStream};
    use prism_store::secrets::MemorySecretStore;

    use super::*;

    const FAKE_KEY: &str = "sk-ant-test-not-a-real-key-0123456789";

    /// What the mock provider should do when streamed.
    enum Script {
        Reply(Vec<&'static str>),
        Fail(fn() -> LlmError),
        Hang,
    }

    /// A provider that follows a script and records the requests it saw.
    struct MockProvider {
        script: Script,
        seen: Mutex<Vec<(String, u32)>>,
    }

    impl MockProvider {
        fn new(script: Script) -> Self {
            Self {
                script,
                seen: Mutex::new(Vec::new()),
            }
        }
    }

    impl Provider for MockProvider {
        fn name(&self) -> &'static str {
            "mock"
        }

        fn stream(
            &self,
            model: &str,
            request: CompletionRequest,
            _cancel: CancellationToken,
        ) -> DeltaStream {
            self.seen
                .lock()
                .unwrap()
                .push((model.to_owned(), request.max_tokens));
            match &self.script {
                Script::Reply(parts) => {
                    let items: Vec<_> = parts
                        .iter()
                        .map(|p| {
                            Ok(Delta {
                                text: p.to_string().into(),
                            })
                        })
                        .collect();
                    Box::pin(futures::stream::iter(items))
                }
                Script::Fail(make) => {
                    let err = make();
                    Box::pin(futures::stream::once(async move { Err(err) }))
                }
                Script::Hang => Box::pin(futures::stream::pending()),
            }
        }
    }

    async fn run(
        kind: ProviderKind,
        provider: &MockProvider,
        timeout: Duration,
    ) -> (Result<TestOutcome, SettingsError>, String) {
        let mut reply = String::new();
        let result = test_connection(
            kind,
            provider,
            "test-model",
            timeout,
            CancellationToken::new(),
            |d| reply.push_str(d),
        )
        .await;
        (result, reply)
    }

    #[test]
    fn save_then_has_key_without_returning_it() {
        let store = MemorySecretStore::new();
        assert!(!has_api_key(&store, ANTHROPIC_API_KEY_SECRET).unwrap());

        let padded = SecretValue::new(format!("  {FAKE_KEY}\n"));
        save_api_key(&store, ANTHROPIC_API_KEY_SECRET, &padded).unwrap();

        assert!(has_api_key(&store, ANTHROPIC_API_KEY_SECRET).unwrap());
        assert!(!has_api_key(&store, OPENROUTER_API_KEY_SECRET).unwrap());
        // Stored trimmed.
        assert_eq!(
            store.get(ANTHROPIC_API_KEY_SECRET).unwrap().expose(),
            FAKE_KEY
        );
    }

    #[test]
    fn empty_key_and_unknown_name_are_rejected() {
        let store = MemorySecretStore::new();
        let err =
            save_api_key(&store, ANTHROPIC_API_KEY_SECRET, &SecretValue::new("   ")).unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidInput);

        let err =
            save_api_key(&store, "github_oauth_token", &SecretValue::new(FAKE_KEY)).unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidInput);
        assert!(!err.message.contains(FAKE_KEY));
        assert!(has_api_key(&store, "github_oauth_token").is_err());
        assert!(store.get("github_oauth_token").is_err());
    }

    #[tokio::test]
    async fn test_connection_streams_a_capped_short_reply() {
        let provider = MockProvider::new(Script::Reply(vec!["o", "k"]));
        let (result, reply) = run(ProviderKind::Anthropic, &provider, TEST_TIMEOUT).await;

        assert!(result.is_ok());
        assert_eq!(reply, "ok");
        let seen = provider.seen.lock().unwrap();
        assert_eq!(*seen, vec![("test-model".to_owned(), TEST_MAX_TOKENS)]);
    }

    #[tokio::test]
    async fn test_connection_forwards_at_most_the_cap() {
        let long: &'static str = Box::leak("x".repeat(TEST_REPLY_MAX_CHARS + 50).into_boxed_str());
        let provider = MockProvider::new(Script::Reply(vec![long, "more"]));
        let (result, reply) = run(ProviderKind::Ollama, &provider, TEST_TIMEOUT).await;

        assert!(result.is_ok());
        assert_eq!(reply.chars().count(), TEST_REPLY_MAX_CHARS);
    }

    #[tokio::test]
    async fn invalid_key_maps_to_typed_error_without_the_key() {
        let provider = MockProvider::new(Script::Fail(|| LlmError::Unauthorized {
            provider: "anthropic",
            status: 401,
        }));
        let (result, reply) = run(ProviderKind::Anthropic, &provider, TEST_TIMEOUT).await;

        let err = result.unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidKey);
        assert!(err.message.contains("rejected the API key"));
        assert!(!err.message.contains(FAKE_KEY));
        assert!(reply.is_empty());
    }

    #[tokio::test]
    async fn ollama_not_running_says_so() {
        let provider = MockProvider::new(Script::Fail(|| LlmError::Network {
            provider: "ollama",
            reason: "could not connect",
        }));
        let (result, _) = run(ProviderKind::Ollama, &provider, TEST_TIMEOUT).await;

        let err = result.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Unreachable);
        assert!(err.message.contains("Is Ollama running?"));
    }

    #[tokio::test]
    async fn missing_key_through_real_provider_uses_memory_store() {
        // The real Anthropic provider fails before any network call when no key is stored.
        let store: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let provider = build_provider(ProviderKind::Anthropic, store).unwrap();
        let result = test_connection(
            ProviderKind::Anthropic,
            provider.as_ref(),
            "claude-haiku-5-5",
            TEST_TIMEOUT,
            CancellationToken::new(),
            |_| {},
        )
        .await;

        assert_eq!(result.unwrap_err().kind, ErrorKind::MissingKey);
    }

    #[tokio::test(start_paused = true)]
    async fn hanging_provider_times_out() {
        let provider = MockProvider::new(Script::Hang);
        let (result, _) = run(ProviderKind::OpenRouter, &provider, Duration::from_secs(5)).await;

        let err = result.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Timeout);
        assert!(err.message.contains("5 seconds"));
    }

    #[tokio::test]
    async fn empty_reply_and_blank_model_fail() {
        let provider = MockProvider::new(Script::Reply(vec![]));
        let (result, _) = run(ProviderKind::Ollama, &provider, TEST_TIMEOUT).await;
        assert_eq!(result.unwrap_err().kind, ErrorKind::Provider);

        let result = test_connection(
            ProviderKind::Ollama,
            &provider,
            " ",
            TEST_TIMEOUT,
            CancellationToken::new(),
            |_| {},
        )
        .await;
        assert_eq!(result.unwrap_err().kind, ErrorKind::InvalidInput);
    }

    #[test]
    fn settings_round_trip_and_fall_back_to_defaults() {
        let settings = Settings {
            llm: TierConfig {
                fast: ModelChoice::new(ProviderKind::Ollama, "llama3.2"),
                smart: ModelChoice::new(ProviderKind::OpenRouter, "anthropic/claude-sonnet-5-5"),
            },
            theme: Theme::Dark,
        };
        let json = serde_json::to_value(&settings).unwrap();
        assert_eq!(Settings::from_stored(Some(json)), settings);

        assert_eq!(Settings::from_stored(None), Settings::default());
        let garbage = serde_json::json!({ "llm": "nope" });
        assert_eq!(Settings::from_stored(Some(garbage)), Settings::default());
    }

    #[test]
    fn stored_settings_missing_a_field_keep_the_other_values() {
        // Failure case: before `#[serde(default)]`, a file without `theme` reset everything.
        let llm = TierConfig {
            fast: ModelChoice::new(ProviderKind::Ollama, "llama3.2"),
            smart: ModelChoice::new(ProviderKind::OpenRouter, "anthropic/claude-sonnet-5-5"),
        };
        let without_theme = serde_json::json!({ "llm": serde_json::to_value(&llm).unwrap() });
        let settings = Settings::from_stored(Some(without_theme));
        assert_eq!(settings.llm, llm);
        assert_eq!(settings.theme, Theme::System);

        let without_llm = serde_json::json!({ "theme": "dark" });
        let settings = Settings::from_stored(Some(without_llm));
        assert_eq!(settings.theme, Theme::Dark);
        assert_eq!(settings.llm, TierConfig::default());
    }

    #[tokio::test(start_paused = true)]
    async fn cancel_all_stops_a_running_test_before_the_timeout() {
        let tests = Arc::new(ConnectionTests::default());
        let provider = MockProvider::new(Script::Hang);
        let cancel = tests.start();

        let canceller = {
            let tests = tests.clone();
            async move {
                tokio::time::sleep(Duration::from_secs(1)).await;
                tests.cancel_all();
            }
        };
        let started = tokio::time::Instant::now();
        let (result, ()) = tokio::join!(
            test_connection(
                ProviderKind::Anthropic,
                &provider,
                "test-model",
                TEST_TIMEOUT,
                cancel,
                |_| {},
            ),
            canceller
        );

        let err = result.unwrap_err();
        assert_eq!(err.message, "The test was cancelled.");
        // Stopped when the window went away, not after the 20 s timeout.
        assert!(started.elapsed() < TEST_TIMEOUT);
    }

    #[test]
    fn cancel_all_only_affects_tests_already_started() {
        let tests = ConnectionTests::default();
        let before = tests.start();
        tests.cancel_all();
        let after = tests.start();

        assert!(before.is_cancelled());
        assert!(!after.is_cancelled());
    }

    #[test]
    fn blank_model_fails_validation() {
        let mut settings = Settings::default();
        assert!(settings.validate().is_ok());
        settings.llm.smart.model = String::new();
        assert_eq!(
            settings.validate().unwrap_err().kind,
            ErrorKind::InvalidInput
        );
    }
}
