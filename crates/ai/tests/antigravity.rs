//! Antigravity ACP backend integration tests against a fake `agy` script.

mod common;

use common::{Fake, events, result, task};
use hyperbox_ai::{AiBackend, AiError, Event, Limits, ModelOption, SignIn, driver};
use serde_json::{Value, json};

fn fake_agy_acp(cases: &str) -> String {
    format!(
        r#"if [ "$1" = "--version" ]; then
  printf '1.6.1\n'
  exit 0
fi
printf '%s\n' "$@" > "$FAKE_LOG/args"
pwd > "$FAKE_LOG/cwd"
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$FAKE_LOG/rpc"
  id=$(printf '%s\n' "$line" | sed -n -E 's/.*"id":("[^"]*"|[0-9]+).*/\1/p')
  case "$line" in
{cases}
  esac
done
"#
    )
}

#[tokio::test]
async fn status_uses_initialize_only_and_models_loads_separately() {
    let fake = Fake::new();
    fake.backend(
        "agy",
        &fake_agy_acp(
            r#"    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{},"agentInfo":{"name":"Antigravity ACP Server","version":"1.6.1"}}}\n' "$id"
      ;;
    *'"method":"session/new"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"ses_1","configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"gemini-4-neon","options":[{"value":"gemini-4-neon","name":"Gemini Neon"},{"value":"gemini-4-carbon","name":"Gemini Carbon"}]}]}}\n' "$id"
      ;;"#,
        ),
    );

    let drv = driver(AiBackend::Antigravity, fake.env());
    let status = drv.status().await;
    assert!(status.ready(), "{status:?}");
    assert_eq!(
        status.install.as_ref().and_then(|i| i.version.as_deref()),
        Some("1.6.1")
    );
    assert!(status.models.is_empty());
    let rpc = fake.read("rpc");
    assert!(rpc.contains("\"method\":\"initialize\""), "{rpc}");
    assert!(!rpc.contains("\"method\":\"session/new\""), "{rpc}");
    assert_eq!(
        fake.args(),
        vec![
            "acp",
            "--disable-telemetry",
            "--include-default-customizations=false",
            "--cli_dir_name",
            "hyperbox",
        ]
    );

    assert!(drv.has_dynamic_models());
    let models = drv.models().await;
    assert_eq!(
        models,
        vec![
            ModelOption {
                id: None,
                name: "Default".into(),
            },
            ModelOption {
                id: Some("gemini-4-neon".into()),
                name: "Gemini Neon".into(),
            },
            ModelOption {
                id: Some("gemini-4-carbon".into()),
                name: "Gemini Carbon".into(),
            },
        ]
    );
}

#[tokio::test]
async fn status_reports_signed_out_on_auth_error() {
    let fake = Fake::new();
    fake.backend(
        "agy",
        &fake_agy_acp(
            r#"    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32000,"message":"Authentication required: run agy login"}}\n' "$id"
      ;;"#,
        ),
    );
    let status = driver(AiBackend::Antigravity, fake.env()).status().await;
    assert_eq!(status.signed_in, SignIn::No);
    assert!(status.models.is_empty());
}

#[tokio::test]
async fn run_without_workspace_isolates_cwd_and_refuses_permissions() {
    let fake = Fake::new();
    fake.backend(
        "agy",
        &fake_agy_acp(
            r#"    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{}}}\n' "$id"
      ;;
    *'"method":"session/new"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"ses_1","configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"gemini-4-neon","options":[{"value":"gemini-4-neon","name":"Gemini Neon"},{"value":"gemini-4-carbon","name":"Gemini Carbon"}]}]}}\n' "$id"
      ;;
    *'"method":"session/set_config_option"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"gemini-4-carbon","options":[{"value":"gemini-4-carbon","name":"Gemini Carbon"}]}]}}\n' "$id"
      ;;
    *'"method":"session/prompt"'*)
      printf '{"jsonrpc":"2.0","id":99,"method":"session/request_permission","params":{"sessionId":"ses_1","toolCall":{"toolCallId":"tc_1","title":"run_command","kind":"execute"},"options":[{"optionId":"allow","name":"Allow","kind":"allow_once"},{"optionId":"reject","name":"Reject","kind":"reject_once"}]}}\n'
      IFS= read -r perm
      printf '%s\n' "$perm" > "$FAKE_LOG/perm"
      printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ses_1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"{\\"name\\":\\"Lina\\",\\"html\\":\\"<p>Lina</p>\\"}"}}}}\n'
      printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id"
      ;;"#,
        ),
    );

    let mut t = task();
    t.model = Some("gemini-4-carbon".into());
    let all = events(driver(AiBackend::Antigravity, fake.env()).run(t)).await;
    assert_eq!(all[0], Event::Started);
    let answer = result(&all).as_ref().expect("answer");
    assert_eq!(answer.value, json!({"name": "Lina", "html": "<p>Lina</p>"}));
    assert_eq!(answer.model.as_deref(), Some("gemini-4-carbon"));

    assert_eq!(
        fake.args(),
        vec![
            "acp",
            "--disable-telemetry",
            "--include-default-customizations=false",
            "--cli_dir_name",
            "hyperbox",
        ]
    );
    assert!(fake.read("cwd").trim().ends_with("work/agy"));
    let perm: Value = serde_json::from_str(&fake.read("perm")).unwrap();
    assert_eq!(perm["result"]["outcome"]["optionId"], "reject");
}

#[tokio::test]
async fn run_with_workspace_uses_workspace_cwd_and_allows_permissions() {
    let fake = Fake::new();
    let ws = fake.root.path().join("ws");
    std::fs::create_dir_all(&ws).unwrap();

    fake.backend(
        "agy",
        &fake_agy_acp(
            r#"    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{}}}\n' "$id"
      ;;
    *'"method":"session/new"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"ses_1"}}\n' "$id"
      ;;
    *'"method":"session/prompt"'*)
      printf '{"jsonrpc":"2.0","id":77,"method":"session/request_permission","params":{"sessionId":"ses_1","toolCall":{"toolCallId":"tc_1","title":"run_command","kind":"execute"},"options":[{"optionId":"allow","name":"Allow","kind":"allow_once"},{"optionId":"reject","name":"Reject","kind":"reject_once"}]}}\n'
      IFS= read -r perm
      printf '%s\n' "$perm" > "$FAKE_LOG/perm"
      printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ses_1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"{\\"name\\":\\"Lina\\",\\"html\\":\\"<p>Lina</p>\\"}"}}}}\n'
      printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id"
      ;;"#,
        ),
    );

    let mut t = task();
    t.workspace = Some(ws.clone());
    t.limits = Limits::with_tools();
    let all = events(driver(AiBackend::Antigravity, fake.env()).run(t)).await;
    assert!(result(&all).is_ok());

    let canonical_ws = std::fs::canonicalize(&ws).unwrap();
    let canonical_cwd = std::fs::canonicalize(fake.read("cwd").trim()).unwrap();
    assert_eq!(canonical_cwd, canonical_ws);
    let perm: Value = serde_json::from_str(&fake.read("perm")).unwrap();
    assert_eq!(perm["result"]["outcome"]["optionId"], "allow");
}

#[tokio::test]
async fn not_installed_returns_error() {
    let fake = Fake::new();
    let err = driver(AiBackend::Antigravity, fake.env())
        .run(task())
        .finish()
        .await
        .unwrap_err();
    assert_eq!(err, AiError::NotInstalled);
}
