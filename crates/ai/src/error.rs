//! What can go wrong in a run, sorted by what the person can do about it.
//!
//! The texts never hold the prompt, the answer, the backend's own output, paths, URLs, tokens or
//! addresses: the backend's stderr goes only to `log::debug!`, cut short.

use std::fmt;
use std::time::Duration;

/// Why a run gave no answer. Each kind is one thing the UI says and one next step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiError {
    /// The backend is not on this computer (or Hyperbox cannot find it). Next step: install it.
    NotInstalled,
    /// The backend is not signed in, or its sign-in expired. Next step: sign in with the backend.
    NotSignedIn,
    /// The provider's usage limit or rate limit stopped the run. Next step: try again later.
    RateLimited { retry_after: Option<Duration> },
    /// The provider is overloaded. Next step: try again soon.
    Overloaded { retry_after: Option<Duration> },
    /// The run took too long, or the backend was silent for too long. Next step: try again.
    Timeout { idle: bool },
    /// The person stopped the run (or its owner went away).
    Cancelled,
    /// The backend ended with no structured answer: the model refused, or gave only words.
    NoAnswer,
    /// The backend gave JSON that does not match the task's schema.
    InvalidAnswer(String),
    /// Anything else. The kind says what, for the log and for "Try again".
    Failed(FailKind),
}

/// The kinds of [`AiError::Failed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailKind {
    /// The process did not start (not executable, no permission).
    CouldNotStart,
    /// The backend does not know a flag that Hyperbox needs: it is too old. Hyperbox never runs it
    /// with fewer isolation flags.
    Outdated,
    /// The backend has user hooks or plugins enabled that Hyperbox cannot disable.
    PluginsEnabled,
    /// The backend ended with an error of its own, or a non-zero exit, and no better kind applied.
    ToolError,
    /// The backend's output was not the JSON lines that Hyperbox expects.
    BadOutput,
    /// The backend wrote more than the run's limits allow.
    OutputTooLarge,
    /// The task itself is not valid (a model name with odd characters, a schema that is not an
    /// object, a prompt over the size limit).
    BadTask,
}

impl AiError {
    /// True when "Try again" can help without the person changing anything first.
    pub fn retryable(&self) -> bool {
        matches!(
            self,
            AiError::RateLimited { .. }
                | AiError::Overloaded { .. }
                | AiError::Timeout { .. }
                | AiError::NoAnswer
                | AiError::InvalidAnswer(_)
                | AiError::Failed(FailKind::ToolError | FailKind::BadOutput)
        )
    }
}

impl fmt::Display for AiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AiError::NotInstalled => f.write_str("the AI tool is not installed"),
            AiError::NotSignedIn => f.write_str("the AI tool is not signed in"),
            AiError::RateLimited { .. } => f.write_str("the AI provider's limit stopped the task"),
            AiError::Overloaded { .. } => f.write_str("the AI provider is overloaded"),
            AiError::Timeout { idle: true } => f.write_str("the AI tool stopped answering"),
            AiError::Timeout { idle: false } => f.write_str("the AI task took too long"),
            AiError::Cancelled => f.write_str("the AI task was stopped"),
            AiError::NoAnswer => f.write_str("the AI tool gave no answer"),
            AiError::InvalidAnswer(why) => write!(f, "the AI tool's answer is not valid: {why}"),
            AiError::Failed(kind) => write!(f, "the AI task failed: {kind}"),
        }
    }
}

impl fmt::Display for FailKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FailKind::CouldNotStart => "the tool did not start",
            FailKind::Outdated => "the tool is too old",
            FailKind::PluginsEnabled => "the tool has hooks or plugins turned on",
            FailKind::ToolError => "the tool reported an error",
            FailKind::BadOutput => "the tool's output is not valid",
            FailKind::OutputTooLarge => "the tool's output is too large",
            FailKind::BadTask => "the task is not valid",
        })
    }
}

impl std::error::Error for AiError {}

/// Sorts an error text from a backend (a result message, a Codex error, stderr) into a kind.
/// Lowercase substring checks: the backends' texts change, and a wrong guess only picks a less
/// precise message, never a retry of a permanent error.
pub(crate) fn classify_text(text: &str) -> Option<AiError> {
    let text = text.to_ascii_lowercase();
    const SIGN_IN: &[&str] = &[
        "not logged in",
        "authentication required",
        "please run /login",
        "invalid api key",
        "authentication_failed",
        "authentication failed",
        "oauth token has expired",
        "token has expired",
        "access token could not be refreshed",
        "refresh token",
        "please sign in again",
        "sign in again",
        "please reauthenticate",
        "sign in with chatgpt",
        "token data is not available",
        "401 unauthorized",
        "api error: 401",
        "api error: 403",
    ];
    const RATE: &[&str] = &[
        "usage limit",
        "rate limit",
        "rate_limit",
        "too many requests",
        "429",
        "quota",
    ];
    const BUSY: &[&str] = &["overloaded", "at capacity", "529"];
    const OUTDATED: &[&str] = &[
        "unknown option",
        "unexpected argument",
        "unknown arguments",
        "flag provided but not defined",
        "is invalid. allowed choices",
    ];
    if SIGN_IN.iter().any(|p| text.contains(p)) {
        Some(AiError::NotSignedIn)
    } else if RATE.iter().any(|p| text.contains(p)) {
        Some(AiError::RateLimited { retry_after: None })
    } else if BUSY.iter().any(|p| text.contains(p)) {
        Some(AiError::Overloaded { retry_after: None })
    } else if OUTDATED.iter().any(|p| text.contains(p)) {
        Some(AiError::Failed(FailKind::Outdated))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_tool_texts() {
        assert_eq!(
            classify_text("Not logged in · Please run /login"),
            Some(AiError::NotSignedIn)
        );
        assert_eq!(
            classify_text("Your access token could not be refreshed"),
            Some(AiError::NotSignedIn)
        );
        assert_eq!(
            classify_text("exceeded retry limit, last status: 429 Too Many Requests"),
            Some(AiError::RateLimited { retry_after: None })
        );
        assert_eq!(
            classify_text("You've hit your usage limit."),
            Some(AiError::RateLimited { retry_after: None })
        );
        assert_eq!(
            classify_text("Selected model is at capacity"),
            Some(AiError::Overloaded { retry_after: None })
        );
        assert_eq!(
            classify_text("error: unknown option '--no-session-persistence'"),
            Some(AiError::Failed(FailKind::Outdated))
        );
        assert_eq!(
            classify_text("error: unexpected argument '--ignore-user-config' found"),
            Some(AiError::Failed(FailKind::Outdated))
        );
        assert_eq!(
            classify_text("flag provided but not defined: -settings"),
            Some(AiError::Failed(FailKind::Outdated))
        );
        assert_eq!(
            classify_text("Authentication required"),
            Some(AiError::NotSignedIn)
        );
        assert_eq!(classify_text("something else broke"), None);
    }

    #[test]
    fn texts_hold_no_details() {
        let e = AiError::Failed(FailKind::ToolError);
        assert_eq!(
            e.to_string(),
            "the AI task failed: the tool reported an error"
        );
        assert!(AiError::NoAnswer.retryable());
        assert!(!AiError::NotSignedIn.retryable());
        assert!(!AiError::Cancelled.retryable());
    }
}
