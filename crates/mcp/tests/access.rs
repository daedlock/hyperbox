//! Every action of the access table, through the tools: allowed in the Account whose box is on,
//! refused (and nothing reaches the Host) where it is off. The actions that would reach other
//! people are refused even when allowed, and nothing reaches the Host.

use std::collections::BTreeSet;
use std::sync::Arc;

use hyperbox_mcp::access::{Access, Action};
use hyperbox_mcp::agents::{Agents, Kind};
use hyperbox_mcp::hub::Hub;
use hyperbox_mcp::tools::NO_APPROVAL;
use serde_json::{Map, Value, json};

mod common;
use common::FakeHost;

const START: &str = "2026-12-07T10:00:00+01:00";
const END: &str = "2026-12-07T11:00:00+01:00";

/// A call that needs `action` in account `n`, with the box's group base.
fn call_for(action: Action, n: i64) -> (&'static str, Value) {
    let thr = format!("thr_1{n}");
    match action {
        Action::Read => ("read_thread", json!({"thread": thr})),
        Action::Flags => (
            "organize_threads",
            json!({"threads": [thr], "action": "star"}),
        ),
        Action::Move => (
            "organize_threads",
            json!({"threads": [thr], "action": "archive"}),
        ),
        Action::Trash => (
            "organize_threads",
            json!({"threads": [thr], "action": "trash"}),
        ),
        Action::Draft => (
            "create_draft",
            json!({"kind": "new", "account": format!("acc_{n}"), "body": "Hi"}),
        ),
        Action::Signatures => (
            "set_signature",
            json!({"account": format!("acc_{n}"), "text": "Lina"}),
        ),
        Action::Send => (
            "send_draft",
            json!({"draft": format!("drf_0b5e8c1e-6a0e-4d55-9a49-1c1b1c1b1c1{n}")}),
        ),
        Action::See => (
            "list_events",
            json!({"start": START, "end": END, "accounts": [format!("acc_{n}")]}),
        ),
        Action::Add => (
            "create_event",
            json!({"calendar": format!("cal_1{n}"), "title": "Focus", "start": START, "end": END}),
        ),
        Action::Change => (
            "update_event",
            json!({"event": format!("evt_1{n}"), "title": "Focus 2"}),
        ),
        Action::Delete => ("delete_event", json!({"event": format!("evt_1{n}")})),
        Action::Answer => (
            "respond_to_invitation",
            json!({"event": format!("evt_1{n}"), "answer": "yes"}),
        ),
        Action::Invite => (
            "create_event",
            json!({"calendar": format!("cal_1{n}"), "title": "Sync", "start": START, "end": END, "guests": ["lina@example.com"]}),
        ),
        Action::Appearance | Action::Compose | Action::Privacy => {
            unreachable!("the Hyperbox group is not per account")
        }
    }
}

/// An Agent with only `action` (and its base) in account 1, nothing in account 2.
fn setup(action: Action) -> (Arc<Hub<FakeHost>>, i64) {
    let agents = Arc::new(Agents::in_memory().unwrap());
    let mut access = Access::default();
    access
        .accounts
        .insert(1, BTreeSet::from([action, action.base()]));
    access.accounts.insert(2, BTreeSet::new());
    let (agent, _) = agents.add("Claude Code", Kind::Claude, &access).unwrap();
    (
        Arc::new(Hub::new(agents, Arc::new(FakeHost::default()))),
        agent.id,
    )
}

fn args(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap()
}

#[tokio::test]
async fn each_action_is_allowed_only_where_its_box_is_on() {
    for action in Action::all() {
        let (hub, agent) = setup(action);
        let (tool, allowed) = call_for(action, 1);
        let result = hub.call(agent, tool, args(allowed)).await;
        let outward = matches!(action, Action::Send | Action::Answer | Action::Invite);
        if outward {
            assert_eq!(
                result,
                Err(hyperbox_mcp::hub::Refusal(NO_APPROVAL.into())),
                "{action:?}"
            );
            assert!(
                hub.host.calls().is_empty(),
                "{action:?}: nothing reaches Hyperbox's mail or calendar: {:?}",
                hub.host.calls()
            );
        } else {
            assert!(result.is_ok(), "{action:?}: {result:?}");
            assert_eq!(
                hub.host.calls().len(),
                1,
                "{action:?}: {:?}",
                hub.host.calls()
            );
        }

        let (_, refused) = call_for(action, 2);
        let before = hub.host.calls().len();
        let result = hub.call(agent, tool, args(refused)).await;
        let text = result.expect_err(&format!("{action:?} in Work")).0;
        assert!(
            text.starts_with("No access") || text == NO_APPROVAL,
            "{action:?}: {text}"
        );
        if text.starts_with("No access") {
            assert!(text.contains("Work"), "names the account: {text}");
        }
        assert_eq!(
            hub.host.calls().len(),
            before,
            "{action:?}: the refusal changed nothing"
        );
    }
}

#[tokio::test]
async fn events_with_guests_are_refused_for_change_and_delete() {
    for action in [Action::Change, Action::Delete] {
        let (hub, agent) = setup(action);
        let tool = if action == Action::Change {
            "update_event"
        } else {
            "delete_event"
        };
        let result = hub
            .call(agent, tool, args(json!({"event": "evt_21", "title": "X"})))
            .await;
        assert_eq!(result.unwrap_err().0, NO_APPROVAL);
        assert!(hub.host.calls().is_empty());
    }
}

#[tokio::test]
async fn the_tool_list_follows_the_access() {
    let (hub, agent) = setup(Action::Read);
    let agent = hub.agents.agent(agent).unwrap();
    let names: Vec<&str> = hub.tools_for(&agent).iter().map(|t| t.name).collect();
    assert!(names.contains(&"search_threads"));
    assert!(!names.contains(&"organize_threads"));
    assert!(
        !names.contains(&"list_events"),
        "See events is off everywhere"
    );
    assert!(!names.contains(&"send_draft"));
    let result = hub
        .call(
            agent.id,
            "organize_threads",
            args(json!({"threads": ["thr_11"], "action": "archive"})),
        )
        .await;
    assert!(result.unwrap_err().0.starts_with("No access"));
}

#[tokio::test]
async fn a_batch_stops_at_the_first_error_and_says_what_it_did() {
    let (hub, agent) = setup(Action::Move);
    let result = hub
        .call(
            agent,
            "organize_threads",
            args(json!({"threads": ["thr_11", "thr_91", "thr_21"], "action": "archive"})),
        )
        .await;
    // thr_91 and thr_21 are in account 1 too; thr_91 fails.
    let result = result.unwrap();
    assert_eq!(result["done"], json!(["thr_11"]));
    assert_eq!(result["failed"]["thread"], "thr_91");
    assert!(
        result["failed"]["error"]
            .as_str()
            .unwrap()
            .contains("Do not retry")
    );
    assert_eq!(result["not_tried"], 1);
    assert_eq!(hub.host.calls(), vec!["organize 11 Archive"]);

    let undo = result["undo"].as_str().unwrap().to_owned();
    hub.call(agent, "undo", args(json!({"undo": undo})))
        .await
        .unwrap();
    assert_eq!(hub.host.calls().last().unwrap(), r#"undo [{"thread":11}]"#);
    assert!(
        hub.call(agent, "undo", args(json!({"undo": undo})))
            .await
            .is_err(),
        "once only"
    );

    let many: Vec<String> = (1..=101).map(|n| format!("thr_{n}1")).collect();
    let result = hub
        .call(
            agent,
            "organize_threads",
            args(json!({"threads": many, "action": "archive"})),
        )
        .await;
    assert!(result.unwrap_err().0.contains("1 to 100"));
}

#[tokio::test]
async fn a_batch_with_one_thread_out_of_access_changes_nothing() {
    let (hub, agent) = setup(Action::Move);
    let result = hub
        .call(
            agent,
            "organize_threads",
            args(json!({"threads": ["thr_11", "thr_12"], "action": "archive"})),
        )
        .await;
    assert!(result.unwrap_err().0.starts_with("No access"));
    assert!(hub.host.calls().is_empty());
}

#[tokio::test]
async fn writes_are_logged_with_their_undo() {
    let (hub, agent) = setup(Action::Draft);
    hub.call(
        agent,
        "create_draft",
        args(json!({"kind": "new", "account": "acc_1"})),
    )
    .await
    .unwrap();
    let lines = hub.agents.activity(agent, 10).unwrap();
    assert_eq!(lines[0].text, "Wrote the draft “T”");
    assert_eq!(lines[0].accounts, "Gmail");
    assert_eq!(
        lines[0].open.as_deref(),
        Some("drf_0b5e8c1e-6a0e-4d55-9a49-1c1b1c1b1c11")
    );
    hub.undo(lines[0].id, None).await.unwrap();
    assert!(!hub.agents.activity(agent, 10).unwrap()[0].undoable);
}
