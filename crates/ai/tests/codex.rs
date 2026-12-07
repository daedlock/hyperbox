//! Codex runs against a fake `codex`.

mod common;

use common::{Fake, events, result, task};
use hyperbox_ai::{AiBackend, AiError, Event, FailKind, RetryReason, SignIn, driver};
use serde_json::json;

fn print(lines: &[&str]) -> String {
    lines
        .iter()
        .map(|line| format!("printf '%s\\n' '{line}'\n"))
        .collect()
}

/// Records the run like `common::RECORD`, and copies the schema file while it exists.
const RECORD_WITH_SCHEMA: &str = r#"printf '%s\n' "$@" > "$FAKE_LOG/args"
cat > "$FAKE_LOG/stdin"
pwd > "$FAKE_LOG/cwd"
prev=""
for a in "$@"; do
  if [ "$prev" = "--output-schema" ]; then cp "$a" "$FAKE_LOG/schema"; echo "$a" > "$FAKE_LOG/schema-path"; fi
  prev="$a"
done
"#;

#[tokio::test]
async fn success_reads_the_last_message() {
    let fake = Fake::new();
    let body = format!(
        "{RECORD_WITH_SCHEMA}{}",
        print(&[
            r#"{"type":"thread.started","thread_id":"t-1"}"#,
            r#"{"type":"turn.started"}"#,
            r#"{"type":"item.completed","item":{"id":"item_0","type":"reasoning","text":"thinking"}}"#,
            r#"{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"{\"name\":\"Lina\",\"html\":\"<p>Lina</p>\"}"}}"#,
            r#"{"type":"turn.completed","usage":{"input_tokens":10,"cached_input_tokens":0,"output_tokens":5}}"#,
        ])
    );
    fake.backend("codex", &body);
    let mut task = task();
    task.model = Some("gpt-5.4-mini".into());
    let all = events(driver(AiBackend::Codex, fake.env()).run(task.clone())).await;
    assert_eq!(all[0], Event::Started);
    assert!(all.contains(&Event::Activity));
    let answer = result(&all).as_ref().expect("an answer");
    assert_eq!(answer.value, json!({"name": "Lina", "html": "<p>Lina</p>"}));

    assert_eq!(fake.read("stdin"), "PRIVATE-PROMPT Lina Haddad, designer");
    let args = fake.args();
    assert!(!args.iter().any(|a| a.contains("PRIVATE-PROMPT")));
    assert_eq!(args[0], "exec");
    assert_eq!(args.last().map(String::as_str), Some("-"));
    for flag in [
        "--json",
        "--ephemeral",
        "--ignore-user-config",
        "--skip-git-repo-check",
        "mcp_servers={}",
    ] {
        assert!(args.iter().any(|a| a == flag), "{flag} missing");
    }
    let model = args.iter().position(|a| a == "--model").unwrap();
    assert_eq!(args[model + 1], "gpt-5.4-mini");
    // The schema reached Codex as a file, outside its working folder, and is gone after the run.
    let schema: serde_json::Value = serde_json::from_str(&fake.read("schema")).unwrap();
    assert_eq!(schema, task.schema);
    let schema_path = fake.read("schema-path");
    assert!(!schema_path.contains("work/codex"));
    assert!(!std::path::Path::new(schema_path.trim()).exists());
    assert!(fake.read("cwd").trim().ends_with("work/codex"));
}

#[tokio::test]
async fn words_are_no_answer() {
    let fake = Fake::new();
    fake.backend(
        "codex",
        &format!(
            "cat > /dev/null\n{}",
            print(&[
                r#"{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"I cannot help with that."}}"#,
                r#"{"type":"turn.completed","usage":{}}"#,
            ])
        ),
    );
    let error = driver(AiBackend::Codex, fake.env())
        .run(task())
        .finish()
        .await
        .unwrap_err();
    assert_eq!(error, AiError::NoAnswer);
}

#[tokio::test]
async fn reconnects_then_rate_limit() {
    let fake = Fake::new();
    fake.backend(
        "codex",
        &format!(
            "cat > /dev/null\n{}exit 1\n",
            print(&[
                r#"{"type":"turn.started"}"#,
                r#"{"type":"error","message":"Reconnecting... 1/5 (stream disconnected before completion)"}"#,
                r#"{"type":"error","message":"exceeded retry limit, last status: 429 Too Many Requests"}"#,
                r#"{"type":"turn.failed","error":{"message":"exceeded retry limit, last status: 429 Too Many Requests"}}"#,
            ])
        ),
    );
    let all = events(driver(AiBackend::Codex, fake.env()).run(task())).await;
    assert!(all.contains(&Event::Retrying {
        attempt: 1,
        max_attempts: Some(5),
        delay: None,
        reason: RetryReason::Network,
    }));
    assert_eq!(
        result(&all),
        &Err(AiError::RateLimited { retry_after: None })
    );
}

#[tokio::test]
async fn expired_sign_in() {
    let fake = Fake::new();
    fake.backend(
        "codex",
        &format!(
            "cat > /dev/null\n{}exit 1\n",
            print(&[
                r#"{"type":"turn.failed","error":{"message":"Your access token could not be refreshed. Please log out and sign in again."}}"#
            ])
        ),
    );
    let error = driver(AiBackend::Codex, fake.env())
        .run(task())
        .finish()
        .await
        .unwrap_err();
    assert_eq!(error, AiError::NotSignedIn);
}

#[tokio::test]
async fn an_old_codex_is_outdated_and_never_runs_with_fewer_flags() {
    let fake = Fake::new();
    fake.backend(
        "codex",
        r#"echo run >> "$FAKE_LOG/runs"
echo "error: unexpected argument '--ignore-user-config' found" >&2
exit 2
"#,
    );
    let error = driver(AiBackend::Codex, fake.env())
        .run(task())
        .finish()
        .await
        .unwrap_err();
    assert_eq!(error, AiError::Failed(FailKind::Outdated));
    assert_eq!(fake.read("runs"), "run\n");
}

#[tokio::test]
async fn status_reads_version_and_sign_in() {
    let fake = Fake::new();
    fake.backend(
        "codex",
        r#"case "$1" in
  --version) echo 'codex-cli 0.150.0' ;;
  login) echo 'Logged in using ChatGPT' >&2 ;;
esac
"#,
    );
    let status = driver(AiBackend::Codex, fake.env()).status().await;
    assert_eq!(
        status.install.as_ref().unwrap().version.as_deref(),
        Some("0.150.0")
    );
    assert_eq!(status.signed_in, SignIn::Yes);

    fake.backend("codex", "echo 'Not logged in' >&2\nexit 1\n");
    let status = driver(AiBackend::Codex, fake.env()).status().await;
    assert_eq!(status.signed_in, SignIn::No);
}
