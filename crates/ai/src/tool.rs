//! The AI tools that Hyperbox can run, and the models each one offers.

/// An AI tool: a command-line program on this computer, signed in by the person.
/// Later tools (ACP agents such as Gemini CLI) add a variant and a backend; callers that go
/// through [`crate::backend`] do not change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Tool {
    /// Anthropic's Claude Code (`claude`).
    ClaudeCode,
    /// OpenAI's Codex CLI (`codex`).
    Codex,
}

/// One model the person can pick in Settings › AI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelChoice {
    /// What Hyperbox passes to the tool (`--model`). `None` is the tool's own default.
    pub id: Option<&'static str>,
    /// The name Settings shows.
    pub name: &'static str,
}

impl Tool {
    pub const ALL: [Tool; 2] = [Tool::ClaudeCode, Tool::Codex];

    /// The stable id for settings and logs.
    pub fn id(self) -> &'static str {
        match self {
            Tool::ClaudeCode => "claude",
            Tool::Codex => "codex",
        }
    }

    pub fn from_id(id: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|tool| tool.id() == id)
    }

    /// The product name for the UI ("Claude Code is writing a signature…").
    pub fn name(self) -> &'static str {
        match self {
            Tool::ClaudeCode => "Claude Code",
            Tool::Codex => "Codex",
        }
    }

    /// The executable's file name.
    pub fn program(self) -> &'static str {
        match self {
            Tool::ClaudeCode => "claude",
            Tool::Codex => "codex",
        }
    }

    /// The models Settings offers, the tool's default first.
    ///
    /// Claude takes aliases, which follow the newest model of each family and work with a
    /// subscription, Bedrock and Vertex alike. Codex's list changes with each release and
    /// each account; these are the current ones, and the default is always safe.
    pub fn models(self) -> &'static [ModelChoice] {
        match self {
            Tool::ClaudeCode => &[
                ModelChoice {
                    id: None,
                    name: "Default",
                },
                ModelChoice {
                    id: Some("sonnet"),
                    name: "Sonnet",
                },
                ModelChoice {
                    id: Some("opus"),
                    name: "Opus",
                },
                ModelChoice {
                    id: Some("haiku"),
                    name: "Haiku",
                },
            ],
            Tool::Codex => &[
                ModelChoice {
                    id: None,
                    name: "Default",
                },
                ModelChoice {
                    id: Some("gpt-5.6-terra"),
                    name: "GPT-5.6 Terra",
                },
                ModelChoice {
                    id: Some("gpt-5.5"),
                    name: "GPT-5.5",
                },
                ModelChoice {
                    id: Some("gpt-5.4"),
                    name: "GPT-5.4",
                },
                ModelChoice {
                    id: Some("gpt-5.4-mini"),
                    name: "GPT-5.4 Mini",
                },
            ],
        }
    }
}

/// A model name goes on the command line, so it must look like one: never a flag, never a
/// shell or TOML special character.
pub(crate) fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 128
        && !model.starts_with('-')
        && model.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '/' | '[' | ']' | '@')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        for tool in Tool::ALL {
            assert_eq!(Tool::from_id(tool.id()), Some(tool));
            assert_eq!(tool.models()[0].id, None);
        }
        assert_eq!(Tool::from_id("gemini"), None);
    }

    #[test]
    fn model_names_cannot_be_flags() {
        assert!(valid_model("sonnet"));
        assert!(valid_model("claude-opus-4-1[1m]"));
        assert!(valid_model("gpt-5.4-mini"));
        assert!(!valid_model("--dangerously-skip-permissions"));
        assert!(!valid_model("a b"));
        assert!(!valid_model("x\"y"));
        assert!(!valid_model(""));
    }
}
