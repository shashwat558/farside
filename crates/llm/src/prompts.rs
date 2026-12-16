//! Prompt templates. Each lives in `crates/llm/prompts/<name>.md` and is compiled into the
//! binary with `include_str!`.
//!
//! Templates use `{{variable}}` placeholders. [`Prompt::render`] fills them in and fails if
//! one is left without a value, so a typo never sends a raw placeholder to a model.

/// A prompt template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prompt {
    /// File name without `.md`, used in errors.
    pub name: &'static str,
    template: &'static str,
}

/// Connection check: asks the model to answer `pong`. Variables: `app_name`.
pub const PING: Prompt = Prompt {
    name: "ping",
    template: include_str!("../prompts/ping.md"),
};

/// Errors from rendering a prompt. They name the variable, never its value.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PromptError {
    /// The template uses a variable that was not given a value.
    #[error("prompt `{prompt}` needs a value for `{variable}`")]
    MissingVariable {
        prompt: &'static str,
        variable: String,
    },
    /// A `{{` has no closing `}}`.
    #[error("prompt `{prompt}` has an unclosed placeholder")]
    Unclosed { prompt: &'static str },
}

impl Prompt {
    /// The raw template text.
    pub fn template(&self) -> &'static str {
        self.template
    }

    /// Replaces each `{{name}}` with its value from `vars`.
    ///
    /// The template is scanned once, so a value that itself contains `{{...}}` is inserted
    /// as-is and not expanded again.
    pub fn render(&self, vars: &[(&str, &str)]) -> Result<String, PromptError> {
        let mut out = String::with_capacity(self.template.len());
        let mut rest = self.template;
        while let Some(start) = rest.find("{{") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let end = after
                .find("}}")
                .ok_or(PromptError::Unclosed { prompt: self.name })?;
            let variable = after[..end].trim();
            let value = vars
                .iter()
                .find(|(name, _)| *name == variable)
                .map(|(_, value)| *value)
                .ok_or_else(|| PromptError::MissingVariable {
                    prompt: self.name,
                    variable: variable.to_owned(),
                })?;
            out.push_str(value);
            rest = &after[end + 2..];
        }
        out.push_str(rest);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping_renders_with_app_name() {
        let rendered = PING.render(&[("app_name", "Prism")]).unwrap();
        assert!(rendered.contains("pong"));
        assert!(rendered.contains("from Prism."));
        assert!(!rendered.contains("{{"));
    }

    #[test]
    fn ping_without_app_name_fails() {
        assert_eq!(
            PING.render(&[]),
            Err(PromptError::MissingVariable {
                prompt: "ping",
                variable: "app_name".to_owned(),
            })
        );
    }

    #[test]
    fn values_are_not_expanded_again() {
        let rendered = PING.render(&[("app_name", "{{app_name}}")]).unwrap();
        assert!(rendered.contains("from {{app_name}}."));
    }

    #[test]
    fn unclosed_placeholder_fails() {
        let broken = Prompt {
            name: "broken",
            template: "hello {{name",
        };
        assert_eq!(
            broken.render(&[("name", "x")]),
            Err(PromptError::Unclosed { prompt: "broken" })
        );
    }
}
