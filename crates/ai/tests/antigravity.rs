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
if [ "$1" = "models" ]; then
  printf 'Fetching available models...\n' >&2
  printf 'gemini-4-neon-high\tGemini Neon (High)\ngemini-4-carbon-medium\tGemini Carbon (Medium)\n'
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
async fn status_uses_initialize_and_models_cli_without_session() {
    let fake = Fake::new();
    let home = fake.root.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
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

    let drv = driver(AiBackend::Antigravity, fake.env().set_var("HOME", &home));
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
            "hyperbox-isolated",
        ]
    );
    let settings_path = home.join(".gemini/antigravity-cli/hyperbox-isolated/settings.json");
    let settings: Value =
        serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(settings["allowNonWorkspaceAccess"], json!(false));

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
async fn status_reports_signed_out_or_unknown_from_models_cli_and_auth_errors() {
    let fake = Fake::new();
    // initialize succeeds, `agy models` reports "Please sign in" -> SignIn::No.
    fake.backend(
        "agy",
        r#"if [ "$1" = "--version" ]; then
  printf '1.6.1\n'
  exit 0
fi
if [ "$1" = "models" ]; then
  printf 'Error: Please sign in to view available models.\n' >&2
  exit 1
fi
while IFS= read -r line; do
  id=$(printf '%s\n' "$line" | sed -n -E 's/.*"id":("[^"]*"|[0-9]+).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{}}}\n' "$id"
      ;;
  esac
done
"#,
    );
    let status = driver(AiBackend::Antigravity, fake.env()).status().await;
    assert_eq!(status.signed_in, SignIn::No);
    assert!(status.models.is_empty());

    // initialize succeeds, `agy models` fails with a generic error -> SignIn::Unknown.
    fake.backend(
        "agy",
        r#"if [ "$1" = "--version" ]; then
  printf '1.6.1\n'
  exit 0
fi
if [ "$1" = "models" ]; then
  printf 'temporary network error\n' >&2
  exit 1
fi
while IFS= read -r line; do
  id=$(printf '%s\n' "$line" | sed -n -E 's/.*"id":("[^"]*"|[0-9]+).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{}}}\n' "$id"
      ;;
  esac
done
"#,
    );
    let status_unknown = driver(AiBackend::Antigravity, fake.env()).status().await;
    assert_eq!(status_unknown.signed_in, SignIn::Unknown);

    // initialize itself reports auth error -> SignIn::No even if `agy models` succeeds.
    fake.backend(
        "agy",
        &fake_agy_acp(
            r#"    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32000,"message":"Authentication required: run agy login"}}\n' "$id"
      ;;"#,
        ),
    );
    let status_auth = driver(AiBackend::Antigravity, fake.env()).status().await;
    assert_eq!(status_auth.signed_in, SignIn::No);
    assert!(status_auth.models.is_empty());
}

#[tokio::test]
async fn run_without_workspace_writes_isolated_profile_and_refuses_permissions() {
    let fake = Fake::new();
    let home = fake.root.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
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
    let all =
        events(driver(AiBackend::Antigravity, fake.env().set_var("HOME", &home)).run(t)).await;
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
            "hyperbox-isolated",
        ]
    );
    assert!(fake.read("cwd").trim().ends_with("work/agy"));
    let settings_path = home.join(".gemini/antigravity-cli/hyperbox-isolated/settings.json");
    let settings: Value =
        serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(settings["allowNonWorkspaceAccess"], json!(false));
    let deny = settings["permissions"]["deny"].as_array().unwrap();
    assert!(deny.contains(&json!("read_file(*)")));
    assert!(deny.contains(&json!("command(*)")));
    assert!(deny.contains(&json!("mcp(*)")));

    let perm: Value = serde_json::from_str(&fake.read("perm")).unwrap();
    assert_eq!(perm["result"]["outcome"]["optionId"], "reject");
}

#[tokio::test]
async fn run_with_workspace_uses_workspace_profile_blocking_mcp_only() {
    let fake = Fake::new();
    let home = fake.root.path().join("home");
    let ws = fake.root.path().join("ws");
    std::fs::create_dir_all(&home).unwrap();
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
    let all =
        events(driver(AiBackend::Antigravity, fake.env().set_var("HOME", &home)).run(t)).await;
    assert!(result(&all).is_ok());

    assert_eq!(
        fake.args(),
        vec![
            "acp",
            "--disable-telemetry",
            "--include-default-customizations=false",
            "--cli_dir_name",
            "hyperbox-workspace",
        ]
    );
    let settings_path = home.join(".gemini/antigravity-cli/hyperbox-workspace/settings.json");
    let settings: Value =
        serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(settings["permissions"]["deny"], json!(["mcp(*)"]));
    assert!(settings.get("allowNonWorkspaceAccess").is_none());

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
