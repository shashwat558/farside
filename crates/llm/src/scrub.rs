//! The scrub step every provider runs before building a request body (hard rule 5).
//!
//! Providers never serialize a [`CompletionRequest`] directly. They first turn it into a
//! [`ScrubbedRequest`], which can only be built by running every piece of text through
//! [`prism_privacy::scrub`]. That step is always on: callers cannot remove or replace it.
//! A [`Scrubber`] can only add an extra step after it.

use std::fmt;
use std::sync::Arc;

use crate::provider::{CompletionRequest, Role};

/// An extra scrub step that runs after [`prism_privacy::scrub`].
type ExtraStep = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// The scrub pipeline for outgoing text: [`prism_privacy::scrub`] first, always, then an
/// optional extra step.
///
/// The default has no extra step. Tests add one (through each provider's `with_scrubber`)
/// to check that scrubbed text is what reaches the wire. An extra step can only remove more,
/// never skip the privacy scrub.
#[derive(Clone, Default)]
pub struct Scrubber {
    extra: Option<ExtraStep>,
}

impl Scrubber {
    /// A scrubber that runs `extra` after [`prism_privacy::scrub`].
    pub fn with_extra(extra: impl Fn(&str) -> String + Send + Sync + 'static) -> Self {
        Self {
            extra: Some(Arc::new(extra)),
        }
    }

    /// Runs [`prism_privacy::scrub`], then the extra step if there is one.
    pub fn scrub(&self, text: &str) -> String {
        let scrubbed = prism_privacy::scrub(text);
        match &self.extra {
            Some(extra) => extra(&scrubbed),
            None => scrubbed,
        }
    }
}

impl fmt::Debug for Scrubber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Scrubber")
            .field("extra", &self.extra.is_some())
            .finish()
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
    fn extra_step_runs_on_privacy_scrub_output() {
        // The extra step sees what prism_privacy::scrub returned, so it cannot undo it.
        let text = "token sk-abc";
        let scrubber = Scrubber::with_extra(|t| format!("<{t}>"));
        assert_eq!(
            scrubber.scrub(text),
            format!("<{}>", prism_privacy::scrub(text))
        );
    }

    #[test]
    fn scrubber_runs_over_system_and_every_message() {
        let request = CompletionRequest::new(vec![
            Message::user("key sk-123"),
            Message::assistant("ok sk-123"),
        ])
        .with_system("system sk-123");
        let scrubber = Scrubber::with_extra(|t| t.replace("sk-123", "[scrubbed]"));

        let scrubbed = ScrubbedRequest::new(&request, &scrubber);

        assert_eq!(scrubbed.system.as_deref(), Some("system [scrubbed]"));
        assert_eq!(scrubbed.messages[0].1, "key [scrubbed]");
        assert_eq!(scrubbed.messages[1].1, "ok [scrubbed]");
    }
}
