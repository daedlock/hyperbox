//! The Hyperbox group's boxes and the signature box, through the tools: each tool works only
//! with its box on, a refusal names the box and changes nothing, and each write is logged with
//! its undo.

use std::collections::BTreeSet;
use std::sync::Arc;

use hyperbox_mcp::access::{Access, Action};
use hyperbox_mcp::agents::{Agents, Kind};
use hyperbox_mcp::hub::Hub;
use serde_json::{Map, Value, json};

mod common;
use common::FakeHost;

/// An Agent that reads Gmail (account 1) and has the Hyperbox boxes `boxes`.
fn setup(boxes: &[Action]) -> (Arc<Hub<FakeHost>>, i64) {
    let agents = Arc::new(Agents::in_memory().unwrap());
    let mut access = Access::default();
    access.accounts.insert(1, BTreeSet::from([Action::Read]));
    access.accounts.insert(2, BTreeSet::new());
    access.hyperbox = boxes.iter().copied().collect();
    let (agent, _) = agents.add("Codex", Kind::Codex, &access).unwrap();
    (
        Arc::new(Hub::new(agents, Arc::new(FakeHost::default()))),
        agent.id,
    )
}

fn args(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap()
}

/// A setting of each box, with a value it takes.
fn change_for(action: Action) -> Value {
    match action {
        Action::Appearance => json!({"mode": "dark"}),
        Action::Compose => json!({"density": "comfortable"}),
        Action::Privacy => json!({"load_remote_images": false}),
        _ => unreachable!(),
    }
}

/// A tool of each box that only its box allows.
fn tool_for(action: Action) -> (&'static str, Value) {
    match action {
        Action::Appearance => ("delete_theme", json!({"theme": "custom:moss"})),
        Action::Compose => ("delete_snippet", json!({"name": "Thanks"})),
        Action::Privacy => (
            "change_settings",
            json!({"changes": {"notify_about": "nothing"}}),
        ),
        _ => unreachable!(),
    }
}

#[tokio::test]
async fn each_hyperbox_box_allows_only_its_own_settings_and_tools() {
    for action in Action::HYPERBOX {
        let (hub, agent) = setup(&[action]);
        let read = hub.call(agent, "get_settings", Map::new()).await.unwrap();
        let shown: Vec<&String> = read["settings"].as_object().unwrap().keys().collect();
        for key in hyperbox_mcp::settings::KEYS {
            assert_eq!(
                shown.contains(&&key.name.to_string()),
                key.needs == action,
                "{action:?} shows {}",
                key.name
            );
        }
        let changed = hub
            .call(
                agent,
                "change_settings",
                args(json!({"changes": change_for(action)})),
            )
            .await;
        assert!(changed.is_ok(), "{action:?}: {changed:?}");
        let (tool, call) = tool_for(action);
        assert!(
            hub.call(agent, tool, args(call)).await.is_ok(),
            "{action:?}"
        );

        for other in Action::HYPERBOX.into_iter().filter(|&o| o != action) {
            let before = hub.host.calls().len();
            let refused = hub
                .call(
                    agent,
                    "change_settings",
                    args(json!({"changes": change_for(other)})),
                )
                .await
                .unwrap_err()
                .0;
            assert!(refused.starts_with("No access"), "{refused}");
            assert!(refused.contains(other.label()), "names the box: {refused}");
            assert!(refused.contains("Hyperbox group"), "{refused}");
            let (tool, call) = tool_for(other);
            assert!(
                hub.call(agent, tool, args(call)).await.is_err(),
                "{other:?}"
            );
            assert_eq!(hub.host.calls().len(), before, "a refusal changes nothing");
        }
    }
}

#[tokio::test]
async fn a_batch_with_one_setting_out_of_access_changes_nothing() {
    let (hub, agent) = setup(&[Action::Appearance, Action::Compose]);
    let refused = hub
        .call(
            agent,
            "change_settings",
            args(json!({"changes": {"mode": "dark", "gravatar": true}})),
        )
        .await
        .unwrap_err()
        .0;
    assert!(refused.contains("Privacy and notifications"), "{refused}");
    for bad in [
        json!({"mode": "blue"}),
        json!({"start_at_login": true}),
        json!({"allow_agents": true}),
        json!({"sync_window": "all"}),
        json!({"prepared_pages": 4}),
        json!({"theme": "custom:nothing"}),
        json!({"undo_send": "10"}),
    ] {
        assert!(
            hub.call(
                agent,
                "change_settings",
                args(json!({"changes": bad.clone()}))
            )
            .await
            .is_err(),
            "{bad}"
        );
    }
    assert!(hub.host.calls().is_empty(), "{:?}", hub.host.calls());
}

#[tokio::test]
async fn settings_change_in_their_stored_form_and_undo() {
    let (hub, agent) = setup(&[Action::Appearance, Action::Compose, Action::Privacy]);
    let result = hub
        .call(
            agent,
            "change_settings",
            args(json!({"changes": {
                "density": "comfortable",
                "default_reply": "reply_all",
                "load_remote_images": true,
                "sender_faces": "open_peeps",
                "my_domains": "Example.com, @example.org",
                "theme": "custom:moss",
                "notify_about_by_account": {"acc_2": "nothing"},
            }})),
        )
        .await
        .unwrap();
    assert_eq!(hub.host.setting("appearance/density"), "comfortable");
    assert_eq!(hub.host.setting("compose/defaultReply"), "replyAll");
    assert_eq!(hub.host.setting("privacy/blockRemoteImages"), false);
    assert_eq!(hub.host.setting("privacy/senderFaces"), "open-peeps");
    assert_eq!(
        hub.host.setting("compose/internalDomains"),
        "example.com, example.org"
    );
    assert_eq!(hub.host.setting("appearance/theme"), "custom:moss");
    let scopes: Value = serde_json::from_str(
        hub.host
            .setting("notifications/accountScopes")
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(scopes, json!({"[2,\"work@example.com\"]": "nothing"}));

    let read = hub.call(agent, "get_settings", Map::new()).await.unwrap();
    assert_eq!(read["settings"]["default_reply"]["value"], "reply_all");
    assert_eq!(read["settings"]["load_remote_images"]["value"], true);
    assert_eq!(
        read["settings"]["notify_about_by_account"]["value"],
        json!({"acc_1": "same", "acc_2": "nothing"})
    );

    let lines = hub.agents.activity(agent, 10).unwrap();
    assert!(
        lines[0].text.starts_with("Changed 7 settings"),
        "{}",
        lines[0].text
    );
    let undo = result["undo"].as_str().unwrap();
    hub.call(agent, "undo", args(json!({"undo": undo})))
        .await
        .unwrap();
    assert!(
        hub.host.calls().last().unwrap().starts_with("undo"),
        "{:?}",
        hub.host.calls()
    );
}

#[tokio::test]
async fn built_in_themes_never_change_and_theme_writes_undo() {
    let (hub, agent) = setup(&[Action::Appearance]);
    for (tool, call) in [
        ("delete_theme", json!({"theme": "hyperbox"})),
        ("update_theme", json!({"theme": "hyperbox", "name": "Mine"})),
        ("delete_theme", json!({"theme": "../etc"})),
    ] {
        let refused = hub.call(agent, tool, args(call)).await.unwrap_err().0;
        assert!(
            refused.contains("cannot change") || refused.contains("not a theme"),
            "{refused}"
        );
    }
    assert!(
        hub.call(
            agent,
            "create_theme",
            args(json!({"name": "Dusk", "dark": {}}))
        )
        .await
        .unwrap_err()
        .0
        .contains("both versions")
    );
    assert!(hub.host.calls().is_empty());
    for (tool, call) in [
        (
            "update_theme",
            json!({"theme": "custom:moss", "dark": {"accent": "oklch(0.7 0.1 150)"}}),
        ),
        ("delete_theme", json!({"theme": "custom:moss"})),
    ] {
        let result = hub.call(agent, tool, args(call)).await.unwrap();
        let undo = result["undo"].as_str().unwrap().to_owned();
        hub.call(agent, "undo", args(json!({"undo": undo})))
            .await
            .unwrap();
    }
    let used = hub
        .call(
            agent,
            "use_theme",
            args(json!({"theme": "custom:moss", "light_theme": ""})),
        )
        .await
        .unwrap();
    assert!(used["undo"].is_string());
    assert_eq!(hub.host.setting("appearance/themeLight"), "");
    assert!(
        hub.call(agent, "use_theme", args(json!({"theme": "stock:none"})))
            .await
            .is_err()
    );
    let lines = hub.agents.activity(agent, 10).unwrap();
    assert_eq!(lines[0].text, "Put the theme “Moss” in use");
}

#[tokio::test]
async fn snippet_delete_undoes_and_needs_compose() {
    let (hub, agent) = setup(&[Action::Compose]);
    let result = hub
        .call(agent, "delete_snippet", args(json!({"name": "Thanks"})))
        .await
        .unwrap();
    let undo = result["undo"].as_str().unwrap().to_owned();
    hub.call(agent, "undo", args(json!({"undo": undo})))
        .await
        .unwrap();
    assert_eq!(
        hub.agents.activity(agent, 10).unwrap()[0].text,
        "Deleted the snippet “Thanks”"
    );
    assert!(
        hub.call(
            agent,
            "create_snippet",
            args(json!({"name": "A", "text": "x", "html": "<b>x</b>"}))
        )
        .await
        .is_err(),
        "text or html, not both"
    );
}

#[tokio::test]
async fn the_tool_list_and_status_follow_the_hyperbox_boxes() {
    let (hub, agent) = setup(&[Action::Appearance]);
    let a = hub.agents.agent(agent).unwrap();
    let names: Vec<&str> = hub.tools_for(&a).iter().map(|t| t.name).collect();
    for name in [
        "get_settings",
        "change_settings",
        "list_themes",
        "use_theme",
    ] {
        assert!(names.contains(&name), "{name}");
    }
    for name in ["list_snippets", "set_signature", "get_signatures"] {
        assert!(!names.contains(&name), "{name}");
    }
    let refused = hub
        .call(agent, "list_snippets", Map::new())
        .await
        .unwrap_err()
        .0;
    assert!(
        refused.contains("“Compose, mail list and snippets” in the Hyperbox group"),
        "{refused}"
    );
    let status = hub
        .call(agent, "hyperbox_status", Map::new())
        .await
        .unwrap();
    assert_eq!(status["hyperbox_may"], json!(["appearance"]));
    assert!(
        !status["accounts"][0]["you_may"]
            .as_array()
            .unwrap()
            .contains(&json!("signatures"))
    );
}

#[tokio::test]
async fn signatures_are_per_account() {
    let agents = Arc::new(Agents::in_memory().unwrap());
    let mut access = Access::default();
    access
        .accounts
        .insert(1, BTreeSet::from([Action::Read, Action::Signatures]));
    access.accounts.insert(2, BTreeSet::from([Action::Read]));
    let (agent, _) = agents.add("Codex", Kind::Codex, &access).unwrap();
    let hub = Hub::new(agents, Arc::new(FakeHost::default()));
    let ok = hub
        .call(
            agent.id,
            "set_signature",
            args(json!({"account": "acc_1", "text": "Lina"})),
        )
        .await
        .unwrap();
    assert!(ok["undo"].is_string());
    assert_eq!(
        hub.agents.activity(agent.id, 1).unwrap()[0].accounts,
        "Gmail"
    );
    let refused = hub
        .call(
            agent.id,
            "get_signatures",
            args(json!({"account": "acc_2"})),
        )
        .await
        .unwrap_err()
        .0;
    assert!(
        refused.contains("Change signatures") && refused.contains("Work"),
        "{refused}"
    );
    let status = hub
        .call(agent.id, "hyperbox_status", Map::new())
        .await
        .unwrap();
    assert!(
        status["accounts"][0]["you_may"]
            .as_array()
            .unwrap()
            .contains(&json!("signatures"))
    );
    assert!(
        hub.call(agent.id, "set_signature", args(json!({"account": "acc_1"})))
            .await
            .is_err(),
        "nothing to set"
    );
    // The new form: fields and a design reach the host as they are.
    hub.call(
        agent.id,
        "set_signature",
        args(
            json!({"account": "acc_1", "design": "side", "accent": "teal",
                    "fields": {"title": "Head of Design"}}),
        ),
    )
    .await
    .unwrap();
    for bad in [
        json!({"account": "acc_1", "text": "Lina", "html": "<b>Lina</b>"}),
        json!({"account": "acc_1", "fields": "Lina"}),
    ] {
        assert!(
            hub.call(agent.id, "set_signature", args(bad))
                .await
                .is_err(),
            "refused"
        );
    }
    assert_eq!(
        hub.host.calls(),
        vec![
            "set_signature 1 Some(\"Lina\")",
            "status",
            "set_signature 1 design=Some(\"side\") fields=true accent=Some(\"teal\")",
        ]
    );
}
