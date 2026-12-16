//! The scrub step every provider runs before building a request body (hard rule 5).
//!
//! Providers never serialize a [`CompletionRequest`] directly. They first turn it into a
//! [`ScrubbedRequest`], which can only be built by running every piece of text through a
//! [`Scrubber`]. The default scrubber is [`prism_privacy::scrub`].

use std::fmt;
use std::sync::Arc;

use crate::provider::{CompletionRequest, Role};

/// A function that removes secrets from outgoing text.
///
/// Providers default to [`prism_privacy::scrub`]. Tests swap in their own (through each
/// provider's `with_scrubber`) to check that scrubbed text is what reaches the wire.
#[derive(Clone)]
pub struct Scrubber(Arc<dyn Fn(&str) -> String + Send + Sync>);

impl Scrubber {
    /// Wraps a custom scrub function.
    pub fn new(f: impl Fn(&str) -> String + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    /// Runs the scrubber over `text`.
    pub fn scrub(&self, text: &str) -> String {
        (self.0)(text)
    }
}

impl Default for Scrubber {
    /// The real scrubber from `prism-privacy`.
    fn default() -> Self {
        Self::new(prism_privacy::scrub)
    }
}

impl fmt::Debug for Scrubber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Scrubber")
    }
}

/// A request whose text has been through a [`Scrubber`]. The only input providers use to
/// build request bodies.
pub(crate) struct ScrubbedRequest {
    pub system: Option<String>,
    pub messages: Vec<(Role, String)>,
    pub max_tokens: u32,
}

impl ScrubbedRequest {
    pub(crate) fn new(request: &CompletionRequest, scrubber: &Scrubber) -> Self {
        Self {
            system: request.system.as_ref().map(|s| scrubber.scrub(s.expose())),
            messages: request
                .messages
                .iter()
                .map(|m| (m.role, scrubber.scrub(m.content.expose())))
                .collect(),
            max_tokens: request.max_tokens,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Message;

    #[test]
    fn default_scrubber_is_privacy_scrub() {
        let text = "token sk-abc and some words";
        assert_eq!(Scrubber::default().scrub(text), prism_privacy::scrub(text));
    }

    #[test]
    fn scrubber_runs_over_system_and_every_message() {
        let request = CompletionRequest::new(vec![
            Message::user("key sk-123"),
            Message::assistant("ok sk-123"),
        ])
        .with_system("system sk-123");
        let scrubber = Scrubber::new(|t| t.replace("sk-123", "[scrubbed]"));

        let scrubbed = ScrubbedRequest::new(&request, &scrubber);

        assert_eq!(scrubbed.system.as_deref(), Some("system [scrubbed]"));
        assert_eq!(scrubbed.messages[0].1, "key [scrubbed]");
        assert_eq!(scrubbed.messages[1].1, "ok [scrubbed]");
    }
}
