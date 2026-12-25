//! Antigravity ACP backend integration tests against a fake `agy` script.

mod common;

use common::{Fake, events, result, task};
use hyperbox_ai::{AiBackend, AiError, Event, FailKind, Limits, ModelOption, SignIn, driver};
use serde_json::{Value, json};

fn fake_agy_acp(cases: &str) -> String {
    fake_agy_acp_with("1.6.1", "[]", cases)
}

fn fake_agy_acp_with(version: &str, plugins_json: &str, cases: &str) -> String {
    format!(
        r#"if [ "$1" = "--version" ]; then
  printf '{version}\n'
  exit 0
fi
if [ "$1" = "plugin" ] && [ "$2" = "list" ]; then
  printf '%s\n' '{plugins_json}'
  exit 0
fi
if [ "$1" = "models" ]; then
  printf 'Fetching available models...\n' >&2
  printf 'gemini-4-neon-high\tGemini Neon (High)\ngemini-4-carbon-medium\tGemini Carbon (Medium)\n'
  exit 0
fi
if [ "$1" = "conversations" ] && [ "$2" = "clean" ]; then
  printf '%s\n' "$@" >> "$FAKE_LOG/cleaned"
  exit 0
fi
printf '%s\n' "$@" > "$FAKE_LOG/args"
pwd > "$FAKE_LOG/cwd"
if [ -f .agents/agents/hyperbox-text.md ]; then
  cp .agents/agents/hyperbox-text.md "$FAKE_LOG/agent_md"
fi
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
async fn status_uses_initialize_and_models_cli_without_writing_home() {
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
      mkdir -p "$HOME/.gemini/antigravity-cli/brain/ses_1" "$HOME/.gemini/antigravity-cli/conversations"
      printf '{}\n' > "$HOME/.gemini/antigravity-cli/brain/ses_1/transcript.jsonl"
      printf 'db' > "$HOME/.gemini/antigravity-cli/conversations/ses_1.db"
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
    // `status()` must never write into the person's home folder.
    let settings_path = home.join(".gemini/antigravity-cli/hyperbox-isolated/settings.json");
    assert!(!settings_path.exists(), "status() should not write profile");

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
    assert!(settings_path.exists());
    assert!(fake.read("cleaned").contains("ses_1"));
    assert!(!home.join(".gemini/antigravity-cli/brain/ses_1").exists());
    assert!(
        !home
            .join(".gemini/antigravity-cli/conversations/ses_1.db")
            .exists()
    );
}

#[tokio::test]
async fn status_reports_signed_out_or_unknown_and_surfaces_acp_failures() {
    let fake = Fake::new();
    let home = fake.root.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let env = fake.env().set_var("HOME", &home);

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
    let status = driver(AiBackend::Antigravity, env.clone()).status().await;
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
    let status_unknown = driver(AiBackend::Antigravity, env.clone()).status().await;
    assert_eq!(status_unknown.signed_in, SignIn::Unknown);

    // initialize fails (e.g., unknown flag) -> must NOT show "Ready" even if `agy models` succeeds.
    fake.backend(
        "agy",
        r#"if [ "$1" = "--version" ]; then
  printf '1.6.1\n'
  exit 0
fi
if [ "$1" = "models" ]; then
  printf 'gemini-4-neon-high\tGemini Neon (High)\n'
  exit 0
fi
printf 'Error: unknown flag --cli_dir_name\n' >&2
exit 2
"#,
    );
    let status_acp_fail = driver(AiBackend::Antigravity, env.clone()).status().await;
    assert_eq!(status_acp_fail.signed_in, SignIn::Unknown);
    assert!(!status_acp_fail.ready());

    // initialize itself reports auth error -> SignIn::No even if `agy models` succeeds.
    fake.backend(
        "agy",
        &fake_agy_acp(
            r#"    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32000,"message":"Authentication required: run agy"}}\n' "$id"
      ;;"#,
        ),
    );
    let status_auth = driver(AiBackend::Antigravity, env.clone()).status().await;
    assert_eq!(status_auth.signed_in, SignIn::No);
    assert!(status_auth.models.is_empty());

    // Outdated version (1.5.13) -> never Ready.
    fake.backend(
        "agy",
        &fake_agy_acp_with(
            "1.5.13",
            "[]",
            r#"    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{}}}\n' "$id"
      ;;"#,
        ),
    );
    let status_old = driver(AiBackend::Antigravity, env).status().await;
    assert_eq!(status_old.signed_in, SignIn::Unknown);
    assert!(!status_old.ready());
    assert!(!home.join(".gemini").exists());
}

#[tokio::test]
async fn run_without_workspace_writes_isolated_profile_agent_and_refuses_permissions() {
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
      mkdir -p "$HOME/.gemini/antigravity-cli/brain/ses_1/.system_generated/logs" "$HOME/.gemini/antigravity-cli/conversations"
      printf '{}\n' > "$HOME/.gemini/antigravity-cli/brain/ses_1/.system_generated/logs/transcript.jsonl"
      printf 'db' > "$HOME/.gemini/antigravity-cli/conversations/ses_1.db"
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
            "--agent",
            "hyperbox-text",
        ]
    );
    let cwd = fake.read("cwd");
    let cwd = cwd.trim();
    assert!(cwd.contains("work/files/agy-run-"), "{cwd}");
    assert!(
        !std::path::Path::new(cwd).exists(),
        "run dir cleaned: {cwd}"
    );
    let agent_md = fake.read("agent_md");
    assert!(agent_md.contains("tools: []"), "{agent_md}");
    assert!(fake.read("cleaned").contains("ses_1"));
    assert!(!home.join(".gemini/antigravity-cli/brain/ses_1").exists());
    assert!(
        !home
            .join(".gemini/antigravity-cli/conversations/ses_1.db")
            .exists()
    );

    let settings_path = home.join(".gemini/antigravity-cli/hyperbox-isolated/settings.json");
    let settings: Value =
        serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(settings["allowNonWorkspaceAccess"], json!(false));
    let deny = settings["permissions"]["deny"].as_array().unwrap();
    for rule in [
        "command(*)",
        "unsandboxed(*)",
        "read_file(*)",
        "write_file(*)",
        "mcp(*)",
        "read_url(*)",
        "execute_url(*)",
        "download_url(*)",
    ] {
        assert!(deny.contains(&json!(rule)), "missing {rule}");
    }

    let perm: Value = serde_json::from_str(&fake.read("perm")).unwrap();
    assert_eq!(perm["result"]["outcome"]["optionId"], "reject");
}

#[tokio::test]
async fn run_refuses_when_plugins_hooks_outdated_or_profile_write_fails() {
    let fake = Fake::new();
    let home = fake.root.path().join("home");
    std::fs::create_dir_all(&home).unwrap();

    // Enabled plugin -> refuses run with PluginsEnabled (non-retryable) before spawning ACP.
    fake.backend(
        "agy",
        &fake_agy_acp_with(
            "1.6.1",
            r#"[{"name":"personal","enabled":true,"hooks":["rtk-rewrite"]}]"#,
            "",
        ),
    );
    let err = driver(AiBackend::Antigravity, fake.env().set_var("HOME", &home))
        .run(task())
        .finish()
        .await
        .unwrap_err();
    assert_eq!(err, AiError::Failed(FailKind::PluginsEnabled));
    assert!(!err.retryable());
    assert!(fake.read("rpc").is_empty());

    // Global ~/.gemini/config/hooks.json with active entries -> refuses run with PluginsEnabled before spawning ACP.
    fake.backend("agy", &fake_agy_acp(""));
    let hooks_dir = home.join(".gemini/config");
    std::fs::create_dir_all(&hooks_dir).unwrap();
    std::fs::write(
        hooks_dir.join("hooks.json"),
        r#"{"rtk-rewrite":{"PreToolUse":[{"matcher":"run_command"}]}}"#,
    )
    .unwrap();
    let err = driver(AiBackend::Antigravity, fake.env().set_var("HOME", &home))
        .run(task())
        .finish()
        .await
        .unwrap_err();
    assert_eq!(err, AiError::Failed(FailKind::PluginsEnabled));
    std::fs::remove_file(hooks_dir.join("hooks.json")).unwrap();

    // Outdated version (1.5.13) -> AiError::Failed(FailKind::Outdated).
    fake.backend("agy", &fake_agy_acp_with("1.5.13", "[]", ""));
    let err = driver(AiBackend::Antigravity, fake.env().set_var("HOME", &home))
        .run(task())
        .finish()
        .await
        .unwrap_err();
    assert_eq!(err, AiError::Failed(FailKind::Outdated));

    // Failing or unparseable `agy --version` -> fails closed with Outdated.
    fake.backend("agy", "exit 1\n");
    let err = driver(AiBackend::Antigravity, fake.env().set_var("HOME", &home))
        .run(task())
        .finish()
        .await
        .unwrap_err();
    assert_eq!(err, AiError::Failed(FailKind::Outdated));

    fake.backend(
        "agy",
        r#"if [ "$1" = "--version" ]; then
  printf 'antigravity dev build\n'
  exit 0
fi
exit 0
"#,
    );
    let err = driver(AiBackend::Antigravity, fake.env().set_var("HOME", &home))
        .run(task())
        .finish()
        .await
        .unwrap_err();
    assert_eq!(err, AiError::Failed(FailKind::Outdated));

    // Unwritable profile path (HOME points to a file instead of a dir) -> refuses run.
    let bad_home = fake.root.path().join("not_a_dir");
    std::fs::write(&bad_home, "x").unwrap();
    fake.backend("agy", &fake_agy_acp(""));
    let err = driver(
        AiBackend::Antigravity,
        fake.env().set_var("HOME", &bad_home),
    )
    .run(task())
    .finish()
    .await
    .unwrap_err();
    assert_eq!(err, AiError::Failed(FailKind::ToolError));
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
    let home = fake.root.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let err = driver(AiBackend::Antigravity, fake.env().set_var("HOME", &home))
        .run(task())
        .finish()
        .await
        .unwrap_err();
    assert_eq!(err, AiError::NotInstalled);
}

#[tokio::test]
async fn custom_wrapper_command_runs_status_and_preflight_checks() {
    let fake = Fake::new();
    let home = fake.root.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    fake.backend(
        "wrap",
        &format!(
            "shift\n{}",
            fake_agy_acp(
                r#"    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{}}}\n' "$id"
      ;;
    *'"method":"session/new"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"ses_1"}}\n' "$id"
      ;;
    *'"method":"session/prompt"'*)
      printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ses_1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"{\\"name\\":\\"Lina\\",\\"html\\":\\"<p>Lina</p>\\"}"}}}}\n'
      printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id"
      ;;"#,
            )
        ),
    );
    let env = fake
        .env()
        .set_var("HOME", &home)
        .with_command(AiBackend::Antigravity, "wrap --");
    let drv = driver(AiBackend::Antigravity, env);
    let status = drv.status().await;
    assert!(status.ready(), "{status:?}");
    let answer = drv.run(task()).finish().await.expect("wrapped run");
    assert_eq!(answer.value, json!({"name": "Lina", "html": "<p>Lina</p>"}));
}

#[tokio::test]
async fn concurrent_status_and_models_do_not_delete_running_agent_file() {
    let fake = Fake::new();
    let home = fake.root.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let go_file = fake.root.path().join("go");
    fake.backend(
        "agy",
        &format!(
            r#"if [ "$1" = "--version" ]; then
  printf '1.6.1\n'
  exit 0
fi
if [ "$1" = "plugin" ] && [ "$2" = "list" ]; then
  printf '[]\n'
  exit 0
fi
if [ "$1" = "models" ]; then
  printf 'gemini-4-neon-high\tGemini Neon (High)\n'
  exit 0
fi
if [ "$1" = "conversations" ] && [ "$2" = "clean" ]; then
  printf '%s\n' "$@" >> "$FAKE_LOG/cleaned"
  exit 0
fi
is_run=0
for arg in "$@"; do
  if [ "$arg" = "--agent" ]; then
    is_run=1
  fi
done
while IFS= read -r line; do
  id=$(printf '%s\n' "$line" | sed -n -E 's/.*"id":("[^"]*"|[0-9]+).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*)
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"protocolVersion":1,"agentCapabilities":{{}}}}}}\n' "$id"
      ;;
    *'"method":"session/new"'*)
      if [ "$is_run" = "1" ]; then
        printf 'ready\n' > "$FAKE_LOG/run_ready"
        while [ ! -f '{}' ]; do
          sleep 0.02
        done
        if [ -f .agents/agents/hyperbox-text.md ]; then
          cp .agents/agents/hyperbox-text.md "$FAKE_LOG/run_agent_md"
        fi
        pwd > "$FAKE_LOG/run_cwd"
      fi
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"sessionId":"ses_race","configOptions":[{{"id":"model","name":"Model","category":"model","type":"select","currentValue":"gemini-4-neon","options":[{{"value":"gemini-4-neon","name":"Gemini Neon"}}]}}]}}}}\n' "$id"
      ;;
    *'"method":"session/prompt"'*)
      printf '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"ses_race","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"{{\\"name\\":\\"Lina\\",\\"html\\":\\"<p>Lina</p>\\"}}"}}}}}}}}\n'
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"stopReason":"end_turn"}}}}\n' "$id"
      ;;
  esac
done
"#,
            go_file.display()
        ),
    );

    let env = fake.env().set_var("HOME", &home);
    let drv = driver(AiBackend::Antigravity, env);
    let run = drv.run(task());
    fake.wait_for("run_ready").await;

    // Leave a marker in `work/agy` so we confirm `status()` and `models()` really emptied it.
    let shared_marker = fake.work.join("agy").join("stale-marker");
    std::fs::write(&shared_marker, "x").unwrap();
    assert!(drv.status().await.ready());
    assert!(!shared_marker.exists());

    std::fs::write(&shared_marker, "x").unwrap();
    assert!(!drv.models().await.is_empty());
    assert!(!shared_marker.exists());

    std::fs::write(&go_file, "go").unwrap();
    let answer = run.finish().await.expect("run completes");
    assert_eq!(answer.value, json!({"name": "Lina", "html": "<p>Lina</p>"}));

    let agent_md = fake.read("run_agent_md");
    assert!(agent_md.contains("tools: []"), "{agent_md}");
    let run_cwd = fake.read("run_cwd");
    let run_cwd = run_cwd.trim();
    assert!(run_cwd.contains("work/files/agy-run-"), "{run_cwd}");
    assert!(!std::path::Path::new(run_cwd).exists());
}

#[tokio::test]
async fn status_and_models_block_on_enabled_plugins_or_active_hooks_and_allow_empty_hooks_json() {
    let fake = Fake::new();
    let home = fake.root.path().join("home");
    let hooks_dir = home.join(".gemini/config");
    std::fs::create_dir_all(&hooks_dir).unwrap();
    let hooks_path = hooks_dir.join("hooks.json");
    let env = fake.env().set_var("HOME", &home);
    let drv = driver(AiBackend::Antigravity, env);

    let session_rpc = r#"    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{}}}\n' "$id"
      ;;
    *'"method":"session/new"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"ses_1","configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"gemini-4-neon","options":[{"value":"gemini-4-neon","name":"Gemini Neon"}]}]}}\n' "$id"
      ;;
    *'"method":"session/prompt"'*)
      printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ses_1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"{\\"name\\":\\"Lina\\",\\"html\\":\\"<p>Lina</p>\\"}"}}}}\n'
      printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id"
      ;;"#;

    // Enabled plugin -> status not Ready, models() empty without session/new.
    fake.backend(
        "agy",
        &fake_agy_acp_with(
            "1.6.1",
            r#"[{"name":"personal","enabled":true,"hooks":["rtk-rewrite"]}]"#,
            session_rpc,
        ),
    );
    let status = drv.status().await;
    assert_eq!(status.signed_in, SignIn::Unknown);
    assert!(!status.ready());
    let _ = std::fs::remove_file(fake.log.join("rpc"));
    assert!(drv.models().await.is_empty());
    assert!(!fake.read("rpc").contains("\"method\":\"session/new\""));

    // Active hooks.json -> status not Ready, models() empty without session/new, run refused.
    fake.backend("agy", &fake_agy_acp(session_rpc));
    std::fs::write(
        &hooks_path,
        r#"{"rtk-rewrite":{"PreToolUse":[{"matcher":"run_command"}]}}"#,
    )
    .unwrap();
    let status = drv.status().await;
    assert_eq!(status.signed_in, SignIn::Unknown);
    assert!(!status.ready());
    let _ = std::fs::remove_file(fake.log.join("rpc"));
    assert!(drv.models().await.is_empty());
    assert!(!fake.read("rpc").contains("\"method\":\"session/new\""));
    assert_eq!(
        drv.run(task()).finish().await.unwrap_err(),
        AiError::Failed(FailKind::PluginsEnabled)
    );

    // Invalid JSON in hooks.json -> fails closed.
    std::fs::write(&hooks_path, "{invalid").unwrap();
    assert!(!drv.status().await.ready());
    assert_eq!(
        drv.run(task()).finish().await.unwrap_err(),
        AiError::Failed(FailKind::PluginsEnabled)
    );

    // Empty hooks.json objects/arrays -> allowed for status, models, and run.
    for empty in ["{}", r#"{"hooks":{"PreToolUse":[]}}"#] {
        std::fs::write(&hooks_path, empty).unwrap();
        let status = drv.status().await;
        assert!(status.ready(), "{empty}: {status:?}");
        assert!(!drv.models().await.is_empty(), "{empty}");
        assert!(drv.run(task()).finish().await.is_ok(), "{empty}");
    }
    std::fs::remove_file(&hooks_path).unwrap();

    // `agy plugin list --json` exits non-zero -> status not Ready, models() empty.
    fake.backend(
        "agy",
        r#"if [ "$1" = "--version" ]; then
  printf '1.6.1\n'
  exit 0
fi
if [ "$1" = "plugin" ] && [ "$2" = "list" ]; then
  exit 1
fi
if [ "$1" = "models" ]; then
  printf 'gemini-4-neon-high\tGemini Neon (High)\n'
  exit 0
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
    assert!(!drv.status().await.ready());
    assert!(drv.models().await.is_empty());
}

#[tokio::test]
async fn version_1_6_0_is_refused_as_outdated() {
    let fake = Fake::new();
    let home = fake.root.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    fake.backend(
        "agy",
        &fake_agy_acp_with(
            "1.6.0",
            "[]",
            r#"    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{}}}\n' "$id"
      ;;
    *'"method":"session/new"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"ses_old","configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"gemini-4-neon","options":[{"value":"gemini-4-neon","name":"Gemini Neon"}]}]}}\n' "$id"
      ;;"#,
        ),
    );
    let drv = driver(AiBackend::Antigravity, fake.env().set_var("HOME", &home));
    let status = drv.status().await;
    assert_eq!(status.signed_in, SignIn::Unknown);
    assert!(!status.ready());
    assert!(drv.models().await.is_empty());
    assert_eq!(
        drv.run(task()).finish().await.unwrap_err(),
        AiError::Failed(FailKind::Outdated)
    );
}

#[tokio::test]
async fn cancelled_run_cleans_up_session_artifacts_and_run_dir() {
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
      mkdir -p "$HOME/.gemini/antigravity-cli/brain/ses_cancel" "$HOME/.gemini/antigravity-cli/conversations"
      printf '{}\n' > "$HOME/.gemini/antigravity-cli/brain/ses_cancel/transcript.jsonl"
      printf 'db' > "$HOME/.gemini/antigravity-cli/conversations/ses_cancel.db"
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"ses_cancel"}}\n' "$id"
      printf 'started\n' > "$FAKE_LOG/session_started"
      ;;
    *'"method":"session/prompt"'*)
      sleep 10
      ;;"#,
        ),
    );
    let drv = driver(AiBackend::Antigravity, fake.env().set_var("HOME", &home));
    let run = drv.run(task());
    let stop = run.stop_handle();
    fake.wait_for("session_started").await;
    stop.stop();

    assert_eq!(run.finish().await.unwrap_err(), AiError::Cancelled);
    let cwd = fake.read("cwd");
    let cwd = cwd.trim();
    assert!(cwd.contains("work/files/agy-run-"), "{cwd}");
    assert!(
        !std::path::Path::new(cwd).exists(),
        "run dir cleaned: {cwd}"
    );
    assert!(fake.read("cleaned").contains("ses_cancel"));
    assert!(
        !home
            .join(".gemini/antigravity-cli/brain/ses_cancel")
            .exists()
    );
    assert!(
        !home
            .join(".gemini/antigravity-cli/conversations/ses_cancel.db")
            .exists()
    );
}
