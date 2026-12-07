//! Fake `claude` and `codex` programs. The search path holds only the fake folder, so a real
//! tool on this computer is never found or started.

#![allow(dead_code)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use hyperbox_ai::{Env, Event, Limits, Run, Task};
use serde_json::json;

pub struct Fake {
    pub root: tempfile::TempDir,
    pub bin: PathBuf,
    pub work: PathBuf,
    pub log: PathBuf,
}

/// The start of every fake: a real PATH for its own commands, and a record of its arguments,
/// its stdin and its folder.
const HEAD: &str = r#"#!/bin/sh
PATH=/usr/bin:/bin
export PATH
"#;

pub const RECORD: &str = r#"printf '%s\n' "$@" > "$FAKE_LOG/args"
cat > "$FAKE_LOG/stdin"
pwd > "$FAKE_LOG/cwd"
ls -A > "$FAKE_LOG/cwd-files"
"#;

impl Fake {
    pub fn new() -> Fake {
        let root = tempfile::tempdir().unwrap();
        let bin = root.path().join("bin");
        let work = root.path().join("work");
        let log = root.path().join("log");
        for dir in [&bin, &log] {
            std::fs::create_dir_all(dir).unwrap();
        }
        Fake {
            root,
            bin,
            work,
            log,
        }
    }

    /// Writes an executable `program` with `body` after the common start.
    pub fn backend(&self, program: &str, body: &str) {
        let path = self.bin.join(program);
        std::fs::write(&path, format!("{HEAD}{body}")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    pub fn env(&self) -> Env {
        Env::with_search_path(&self.work, vec![self.bin.clone()])
            .set_var("FAKE_LOG", self.log.as_os_str())
    }

    pub fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.log.join(name)).unwrap_or_default()
    }

    pub fn args(&self) -> Vec<String> {
        self.read("args").lines().map(str::to_owned).collect()
    }

    /// Waits until the fake wrote `name` (a pid file).
    pub async fn wait_for(&self, name: &str) -> String {
        for _ in 0..200 {
            let text = self.read(name);
            if !text.trim().is_empty() {
                return text.trim().to_owned();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the fake never wrote {name}");
    }
}

pub fn task() -> Task {
    Task {
        system_prompt: "Write an email signature.".into(),
        prompt: "PRIVATE-PROMPT Lina Haddad, designer".into(),
        schema: json!({
            "type": "object",
            "properties": {"name": {"type": "string"}, "html": {"type": "string"}},
            "required": ["name", "html"],
            "additionalProperties": false
        }),
        model: None,
        limits: Limits {
            total: Duration::from_secs(20),
            idle: Duration::from_secs(10),
            stop_grace: Duration::from_millis(300),
            ..Limits::default()
        },
        workspace: None,
    }
}

/// All events of a run, the last one is `Finished`.
pub async fn events(mut run: Run) -> Vec<Event> {
    let mut all = Vec::new();
    while let Some(event) = run.next().await {
        all.push(event);
    }
    all
}

pub fn result(events: &[Event]) -> &Result<hyperbox_ai::Answer, hyperbox_ai::AiError> {
    match events.last() {
        Some(Event::Finished(result)) => result,
        other => panic!("no Finished event: {other:?}"),
    }
}

/// True when no process with this pid lives (a zombie counts as gone).
pub fn gone(pid: i32) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Err(_) => true,
        Ok(stat) => stat
            .rsplit_once(')')
            .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z')),
    }
}

pub async fn wait_gone(pid: i32) -> bool {
    for _ in 0..150 {
        if gone(pid) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}
