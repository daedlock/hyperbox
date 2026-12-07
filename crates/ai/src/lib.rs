//! AI in Hyperbox (docs/adr/0024): runs the person's own AI tool on this computer, with the
//! tool's own sign-in, for one task at a time, and reads its answer as JSON.
//!
//! - [`backend`] gives the [`Backend`] of a [`Tool`]: its [`Backend::status`] (installed,
//!   version, signed in) and [`Backend::run`].
//! - A [`Task`] has Hyperbox's instructions, the prompt (sent on stdin), a JSON Schema for the
//!   answer, the model and the [`Limits`].
//! - A [`Run`] streams [`Event`]s and ends with the [`Answer`] or an [`AiError`] that says
//!   what the person can do. Stop it with [`Run::stop`] or a [`StopHandle`]; dropping it stops
//!   it too, and no process of it is left behind.
//!
//! Every run is isolated: no file, command, web or MCP tools, no hooks or plugins, no saved
//! session, and an empty working folder of Hyperbox's.

mod claude;
mod codex;
mod env;
mod error;
mod run;
mod status;
mod task;
mod tool;

use std::pin::Pin;

pub use env::Env;
pub use error::{AiError, FailKind};
pub use run::{Event, RetryReason, Run, StopHandle};
pub use status::{Install, SignIn, ToolStatus};
pub use task::{Answer, Limits, Task};
pub use tool::{ModelChoice, Tool};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// One AI tool. A new kind of tool (an ACP agent) is a new implementation; callers keep
/// using this trait.
pub trait Backend: Send + Sync {
    fn tool(&self) -> Tool;

    /// Is the tool installed, which version, is it signed in. Takes up to some seconds (it
    /// starts the tool twice); call it off the GUI thread and keep the answer for a while.
    fn status(&self) -> BoxFuture<'_, ToolStatus>;

    /// Starts the task. Must be called inside a Tokio runtime. A tool that is not installed
    /// gives a run that finishes at once with [`AiError::NotInstalled`].
    fn run(&self, task: Task) -> Run;
}

/// The backend of `tool`.
pub fn backend(tool: Tool, env: Env) -> Box<dyn Backend> {
    match tool {
        Tool::ClaudeCode => Box::new(claude::Claude { env }),
        Tool::Codex => Box::new(codex::Codex { env }),
    }
}
