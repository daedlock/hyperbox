use std::collections::HashMap;

use hyperbox_conformance::graph::{FakeGraph, invitation};
use hyperbox_graph::{
    Attendee, DateTimeTimeZone, Draft, EmailAddress, Error, Event, Graph, Location,
    MeetingProvider, Rsvp, Span, Write,
};

use crate::{MAIN, SHARED, calendar, client};

fn lunch() -> Draft {
    Draft {
        subject: Some("Lunch".into()),
        start: Some(DateTimeTimeZone::utc_at(
            "2026-11-24T12:00:00Z".parse().unwrap(),
        )),
        end: Some(DateTimeTimeZone::utc_at(
            "2026-11-24T13:00:00Z".parse().unwrap(),
        )),
        location: Some(Location {
            display_name: "Canteen".into(),
        }),
        ..Draft::default()
    }
}

fn rejected(err: &Error) -> bool {
    matches!(err, Error::Rejected(_))
}

async fn created(graph: &Graph, draft: &Draft, transaction: &str) -> Event {
    let main = calendar(graph, MAIN).await;
    graph.create(&main, draft, transaction).await.unwrap()
}

#[tokio::test]
async fn a_create_sent_again_after_a_lost_answer_is_one_event() {
    let fake = FakeGraph::start().await;
    let graph = client(&fake);
    let main = calendar(&graph, MAIN).await;
    fake.state().lose_next_create = true;

    let lost = graph
        .create(&main, &lunch(), "action-17")
        .await
        .unwrap_err();
    assert!(matches!(lost, Error::Server { .. }), "{lost:?}");
    let event = graph.create(&main, &lunch(), "action-17").await.unwrap();

    assert_eq!(fake.count(MAIN, "Lunch"), 1);
    assert_eq!(event.transaction_id.as_deref(), Some("action-17"));
    assert_eq!(event.subject.as_deref(), Some("Lunch"));
}

#[tokio::test]
async fn an_update_on_an_old_etag_answers_the_server_copy() {
    let fake = FakeGraph::start().await;
    let graph = client(&fake);
    let main = calendar(&graph, MAIN).await;
    let event = created(&graph, &lunch(), "action-1").await;
    fake.edit(&event.id, |e| {
        e.insert("subject".into(), "Lunch with Sam".into());
    });
    let next = Draft {
        subject: Some("Team lunch".into()),
        ..lunch()
    };

    let write = graph
        .update(
            &main,
            &event.id,
            event.etag.as_deref().unwrap(),
            &lunch(),
            &next,
        )
        .await
        .unwrap();

    let Write::Conflict(server) = write else {
        panic!("{write:?}");
    };
    assert_eq!(server.subject.as_deref(), Some("Lunch with Sam"));
    assert_ne!(server.etag, event.etag);
    assert_eq!(fake.event(&event.id).unwrap()["subject"], "Lunch with Sam");
}

#[tokio::test]
async fn an_update_clears_a_removed_field_with_null_or_its_empty_value_and_leaves_the_rest_out() {
    let fake = FakeGraph::start().await;
    let graph = client(&fake);
    let main = calendar(&graph, MAIN).await;
    let with_sam = Draft {
        attendees: vec![Attendee {
            email_address: EmailAddress {
                name: "Sam".into(),
                address: "sam@example.com".into(),
            },
            kind: None,
            status: None,
        }],
        ..lunch()
    };
    let event = created(&graph, &with_sam, "action-1").await;
    let next = Draft {
        location: None,
        show_as: Some("free".into()),
        ..lunch()
    };
    fake.take_seen();

    let write = graph
        .update(
            &main,
            &event.id,
            event.etag.as_deref().unwrap(),
            &with_sam,
            &next,
        )
        .await
        .unwrap();

    let Write::Applied(updated) = write else {
        panic!("{write:?}");
    };
    assert_eq!(updated.location, None);
    assert!(updated.attendees.is_empty());
    assert_eq!(updated.show_as.as_deref(), Some("free"));
    let patch = fake.take_seen().pop().unwrap();
    assert_eq!(patch.method, "PATCH");
    assert_eq!(patch.if_match, event.etag);
    assert_eq!(
        patch.body,
        serde_json::json!({
            "location": null,
            "attendees": [],
            "showAs": "free"
        })
    );
}

#[tokio::test]
async fn an_attendee_without_a_type_is_sent_without_one() {
    let fake = FakeGraph::start().await;
    let graph = client(&fake);
    let main = calendar(&graph, MAIN).await;
    let event = created(&graph, &lunch(), "action-1").await;
    let next = Draft {
        attendees: vec![Attendee {
            email_address: EmailAddress {
                name: "Sam".into(),
                address: "sam@example.com".into(),
            },
            kind: None,
            status: None,
        }],
        ..lunch()
    };

    let write = graph
        .update(
            &main,
            &event.id,
            event.etag.as_deref().unwrap(),
            &lunch(),
            &next,
        )
        .await
        .unwrap();

    assert!(matches!(write, Write::Applied(_)), "{write:?}");
    let sent = &fake.take_seen().pop().unwrap().body["attendees"][0];
    assert!(sent.get("type").is_none(), "{sent}");
}

#[tokio::test]
async fn a_delete_matches_the_etag() {
    let fake = FakeGraph::start().await;
    let graph = client(&fake);
    let event = created(&graph, &lunch(), "action-1").await;
    let etag = event.etag.clone().unwrap();
    fake.edit(&event.id, |e| {
        e.insert("subject".into(), "Lunch (moved)".into());
    });

    let stale = graph.delete(MAIN, &event.id, &etag).await.unwrap();
    assert!(matches!(stale, Write::Conflict(_)), "{stale:?}");
    assert_eq!(fake.count(MAIN, "Lunch (moved)"), 1);

    let server = graph.event(MAIN, &event.id).await.unwrap().unwrap();
    let done = graph
        .delete(MAIN, &event.id, server.etag.as_deref().unwrap())
        .await
        .unwrap();
    assert_eq!(done, Write::Applied(()));
    assert!(fake.event(&event.id).is_none());
}

#[tokio::test]
async fn answers_to_an_invitation_go_with_send_response() {
    let fake = FakeGraph::start().await;
    fake.put(
        MAIN,
        invitation(
            "inv1",
            "Review",
            "2026-11-25T14:00:00",
            "2026-11-25T15:00:00",
        ),
    );
    let graph = client(&fake);

    graph
        .respond(MAIN, "inv1", Rsvp::Tentative, None, false)
        .await
        .unwrap();
    assert_eq!(
        fake.event("inv1").unwrap()["responseStatus"]["response"],
        "tentativelyAccepted"
    );
    graph
        .respond(MAIN, "inv1", Rsvp::Decline, Some("Away that week"), true)
        .await
        .unwrap();

    assert_eq!(
        fake.event("inv1").unwrap()["responseStatus"]["response"],
        "declined"
    );
    let bodies: Vec<_> = fake
        .take_seen()
        .into_iter()
        .map(|s| (s.path, s.body))
        .collect();
    assert_eq!(
        bodies,
        [
            (
                "/v1.0/me/calendars/cal-main/events/inv1/tentativelyAccept".to_owned(),
                serde_json::json!({ "sendResponse": false })
            ),
            (
                "/v1.0/me/calendars/cal-main/events/inv1/decline".to_owned(),
                serde_json::json!({ "sendResponse": true, "comment": "Away that week" })
            ),
        ]
    );
}

#[tokio::test]
async fn only_the_organizer_cancels() {
    let fake = FakeGraph::start().await;
    fake.put(
        MAIN,
        invitation(
            "inv1",
            "Review",
            "2026-11-25T14:00:00",
            "2026-11-25T15:00:00",
        ),
    );
    let graph = client(&fake);
    let mine = created(&graph, &lunch(), "action-1").await;

    graph
        .cancel(MAIN, &mine.id, Some("Sorry, sick"))
        .await
        .unwrap();
    let err = graph.cancel(MAIN, "inv1", None).await.unwrap_err();

    assert!(fake.event(&mine.id).is_none());
    assert!(rejected(&err), "{err:?}");
    assert!(fake.event("inv1").is_some());
}

#[tokio::test]
async fn a_teams_meeting_only_where_the_calendar_offers_it() {
    let fake = FakeGraph::start().await;
    let graph = client(&fake);
    let main = calendar(&graph, MAIN).await;
    let shared = calendar(&graph, SHARED).await;
    let meeting = Draft {
        online_meeting: Some(MeetingProvider::TeamsForBusiness),
        ..lunch()
    };

    let event = graph.create(&main, &meeting, "action-1").await.unwrap();
    assert!(event.is_online_meeting);
    assert_eq!(
        event.online_meeting_provider.as_deref(),
        Some("teamsForBusiness")
    );
    assert!(event.online_meeting.unwrap().join_url.is_some());

    fake.take_seen();
    let err = graph
        .create(&shared, &meeting, "action-2")
        .await
        .unwrap_err();
    assert!(rejected(&err), "{err:?}");
    assert!(fake.take_seen().is_empty(), "refused before sending");

    let off = graph
        .update(
            &main,
            &event.id,
            event.etag.as_deref().unwrap(),
            &meeting,
            &lunch(),
        )
        .await
        .unwrap_err();
    assert!(rejected(&off), "{off:?}");
}

#[tokio::test]
async fn a_write_to_a_read_only_calendar_is_rejected_not_blocked() {
    let fake = FakeGraph::start().await;
    let graph = client(&fake);
    let shared = calendar(&graph, SHARED).await;

    let err = graph
        .create(&shared, &lunch(), "action-1")
        .await
        .unwrap_err();

    assert!(rejected(&err), "{err:?}");
}

#[tokio::test]
async fn a_create_refused_on_retry_is_found_by_its_transaction_id_in_the_next_delta() {
    let fake = FakeGraph::start().await;
    let graph = client(&fake);
    let main = calendar(&graph, MAIN).await;
    fake.state().lose_next_create = true;
    graph
        .create(&main, &lunch(), "action-17")
        .await
        .unwrap_err();
    fake.state().reused_transaction = Some(400);

    let refused = graph
        .create(&main, &lunch(), "action-17")
        .await
        .unwrap_err();
    assert!(rejected(&refused), "{refused:?}");

    let window = Span {
        start: "2025-11-18T00:00:00Z".parse().unwrap(),
        end: "2028-11-18T00:00:00Z".parse().unwrap(),
    };
    let known = HashMap::new();
    let mut run = graph.changes(MAIN, window, None, &known).unwrap();
    let mut found = Vec::new();
    while let Some(page) = run.next().await.unwrap() {
        found.extend(
            page.events
                .into_iter()
                .filter(|e| e.transaction_id.as_deref() == Some("action-17")),
        );
    }
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].subject.as_deref(), Some("Lunch"));
    assert_eq!(fake.count(MAIN, "Lunch"), 1);
}

#[tokio::test]
async fn a_409_irresolvable_conflict_answers_the_server_copy() {
    let fake = FakeGraph::start().await;
    let graph = client(&fake);
    let main = calendar(&graph, MAIN).await;
    let event = created(&graph, &lunch(), "action-1").await;
    fake.state().conflict_status = 409;
    fake.edit(&event.id, |e| {
        e.insert("subject".into(), "Lunch with Sam".into());
    });

    let write = graph
        .update(
            &main,
            &event.id,
            event.etag.as_deref().unwrap(),
            &lunch(),
            &Draft {
                subject: Some("Team lunch".into()),
                ..lunch()
            },
        )
        .await
        .unwrap();

    let Write::Conflict(server) = write else {
        panic!("{write:?}");
    };
    assert_eq!(server.subject.as_deref(), Some("Lunch with Sam"));
}

#[tokio::test]
async fn deleting_an_event_that_is_already_gone_is_done() {
    let fake = FakeGraph::start().await;
    let graph = client(&fake);
    let event = created(&graph, &lunch(), "action-1").await;
    let etag = event.etag.clone().unwrap();
    fake.delete(&event.id);

    let again = graph.delete(MAIN, &event.id, &etag).await.unwrap();

    assert_eq!(again, Write::Applied(()));
}

#[tokio::test]
async fn an_event_of_a_shared_calendar_is_reached_under_its_calendar() {
    let fake = FakeGraph::start().await;
    fake.put(
        SHARED,
        invitation(
            "inv9",
            "Board",
            "2026-11-26T10:00:00",
            "2026-11-26T11:00:00",
        ),
    );
    let graph = client(&fake);

    assert!(graph.event(SHARED, "inv9").await.unwrap().is_some());
    graph
        .respond(SHARED, "inv9", Rsvp::Accept, None, true)
        .await
        .unwrap();

    assert_eq!(
        fake.event("inv9").unwrap()["responseStatus"]["response"],
        "accepted"
    );
    // The same id under another calendar is not that event.
    assert!(graph.event(MAIN, "inv9").await.unwrap().is_none());
}
