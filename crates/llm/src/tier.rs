//! Model tiers: `fast` (autocomplete, triage) and `smart` (drafting), each a provider plus a
//! model id, and [`LlmRouter`] to send a request to a tier.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::provider::{CompletionRequest, DeltaStream, Provider};
use crate::LlmError;

/// Which backend serves a tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Ollama,
    #[serde(rename = "openrouter")]
    OpenRouter,
    Anthropic,
}

impl ProviderKind {
    /// The name used in config files and errors.
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::Ollama => "ollama",
            ProviderKind::OpenRouter => "openrouter",
            ProviderKind::Anthropic => "anthropic",
        }
    }
}

/// A provider plus a model id on that provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelChoice {
    pub provider: ProviderKind,
    /// Model id as the provider names it, e.g. `claude-haiku-5-5` or `llama3.2`.
    pub model: String,
}

impl ModelChoice {
    pub fn new(provider: ProviderKind, model: impl Into<String>) -> Self {
        Self {
            provider,
            model: model.into(),
        }
    }
}

/// The two tiers callers pick from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tier {
    /// Low latency, cheap: autocomplete and triage.
    Fast,
    /// Higher quality: drafting replies and summaries.
    Smart,
}

/// Which model serves each tier. Holds no secrets: API keys live in the keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierConfig {
    pub fast: ModelChoice,
    pub smart: ModelChoice,
}

impl TierConfig {
    /// The model choice for `tier`.
    pub fn get(&self, tier: Tier) -> &ModelChoice {
        match tier {
            Tier::Fast => &self.fast,
            Tier::Smart => &self.smart,
        }
    }
}

impl Default for TierConfig {
    /// Anthropic Claude Haiku 5.5 for `fast` and Claude Sonnet 5.5 for `smart`.
    fn default() -> Self {
        Self {
            fast: ModelChoice::new(ProviderKind::Anthropic, "claude-haiku-5-5"),
            smart: ModelChoice::new(ProviderKind::Anthropic, "claude-sonnet-5-5"),
        }
    }
}

/// Sends requests to the provider and model configured for a tier.
#[derive(Default)]
pub struct LlmRouter {
    tiers: TierConfig,
    providers: HashMap<ProviderKind, Arc<dyn Provider>>,
}

impl LlmRouter {
    /// A router with these tiers and no providers yet.
    pub fn new(tiers: TierConfig) -> Self {
        Self {
            tiers,
            providers: HashMap::new(),
        }
    }

    /// Registers the provider that serves `kind`.
    pub fn with_provider(mut self, kind: ProviderKind, provider: Arc<dyn Provider>) -> Self {
        self.providers.insert(kind, provider);
        self
    }

    /// The tier configuration in use.
    pub fn tiers(&self) -> &TierConfig {
        &self.tiers
    }

    /// Streams a completion from the model configured for `tier`. If no provider is
    /// registered for it, the stream yields [`LlmError::ProviderNotConfigured`].
    pub fn stream(
        &self,
        tier: Tier,
        request: CompletionRequest,
        cancel: CancellationToken,
    ) -> DeltaStream {
        let choice = self.tiers.get(tier);
        match self.providers.get(&choice.provider) {
            Some(provider) => provider.stream(&choice.model, request, cancel),
            None => {
                let err = LlmError::ProviderNotConfigured(choice.provider.as_str());
                Box::pin(futures::stream::once(async move { Err(err) }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use futures::StreamExt;

    use super::*;
    use crate::provider::{Delta, Message};

    /// Records which model it was asked for and answers with one fixed delta.
    #[derive(Default)]
    struct FakeProvider {
        models: Mutex<Vec<String>>,
    }

    impl Provider for FakeProvider {
        fn name(&self) -> &'static str {
            "fake"
        }

        fn stream(&self, model: &str, _: CompletionRequest, _: CancellationToken) -> DeltaStream {
            self.models.lock().unwrap().push(model.to_owned());
            Box::pin(futures::stream::once(async {
                Ok(Delta::new("pong".to_owned()))
            }))
        }
    }

    #[test]
    fn default_tiers_use_anthropic_haiku_and_sonnet() {
        let tiers = TierConfig::default();
        assert_eq!(
            tiers.get(Tier::Fast),
            &ModelChoice::new(ProviderKind::Anthropic, "claude-haiku-5-5")
        );
        assert_eq!(
            tiers.get(Tier::Smart),
            &ModelChoice::new(ProviderKind::Anthropic, "claude-sonnet-5-5")
        );
    }

    #[test]
    fn tier_config_reads_from_json() {
        let json = r#"{
            "fast": { "provider": "ollama", "model": "llama3.2" },
            "smart": { "provider": "openrouter", "model": "anthropic/claude-sonnet-5-5" }
        }"#;
        let tiers: TierConfig = serde_json::from_str(json).unwrap();
        assert_eq!(
            tiers.fast,
            ModelChoice::new(ProviderKind::Ollama, "llama3.2")
        );
        assert_eq!(tiers.smart.provider, ProviderKind::OpenRouter);
    }

    #[test]
    fn unknown_provider_kind_is_rejected() {
        let json = r#"{ "provider": "mystery", "model": "x" }"#;
        assert!(serde_json::from_str::<ModelChoice>(json).is_err());
    }

    #[tokio::test]
    async fn router_sends_each_tier_to_its_model() {
        let fake = Arc::new(FakeProvider::default());
        let tiers = TierConfig {
            fast: ModelChoice::new(ProviderKind::Ollama, "small"),
            smart: ModelChoice::new(ProviderKind::Ollama, "big"),
        };
        let router = LlmRouter::new(tiers).with_provider(ProviderKind::Ollama, fake.clone());
        let request = CompletionRequest::new(vec![Message::user("ping")]);

        let fast: Vec<_> = router
            .stream(Tier::Fast, request.clone(), CancellationToken::new())
            .collect()
            .await;
        router
            .stream(Tier::Smart, request, CancellationToken::new())
            .collect::<Vec<_>>()
            .await;

        assert_eq!(fast.len(), 1);
        assert_eq!(*fake.models.lock().unwrap(), vec!["small", "big"]);
    }

    #[tokio::test]
    async fn router_without_provider_yields_typed_error() {
        let router = LlmRouter::new(TierConfig::default());
        let request = CompletionRequest::new(vec![Message::user("ping")]);

        let items: Vec<_> = router
            .stream(Tier::Fast, request, CancellationToken::new())
            .collect()
            .await;

        assert!(matches!(
            items.as_slice(),
            [Err(LlmError::ProviderNotConfigured("anthropic"))]
        ));
    }
}
