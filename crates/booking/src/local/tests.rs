//! The local copy and its queue against the in-memory service: offline edits, refusals, a cut
//! between the edit and the send, a restart, and the changes feed.

use std::sync::Arc;

use super::*;
use crate::demo::{DEMO_KEY, DemoService};

const NOW: i64 = 1_794_304_800_000;

fn on() -> (Arc<DemoService>, Client) {
    let demo = Arc::new(DemoService::signed_up(NOW));
    let client = Client::new(demo.clone()).with_key(DEMO_KEY);
    (demo, client)
}

fn renamed(local: &Local, id: &str, title: &str) -> EventType {
    let mut et = local
        .data
        .event_types
        .iter()
        .find(|e| e.id == id)
        .unwrap()
        .clone();
    et.title = title.into();
    et
}

#[tokio::test]
async fn an_offline_edit_shows_at_once_and_goes_out_when_online() {
    let (demo, client) = on();
    let mut local = Local::memory().at(Some(NOW));
    local.refresh(&client).await.unwrap();
    assert_eq!(local.data.event_types.len(), 3);
    // Lena, Daniel and Omar (the demo's now is two days before Omar's booking).
    assert_eq!(local.data.bookings["upcoming"].len(), 3);

    demo.set_reachable(false);
    let et = renamed(&local, "et2", "Intro chat");
    local.edit(Edit::PutEventType { event_type: et });
    assert_eq!(local.data.event_types[1].title, "Intro chat");
    let drained = local.drain(&client).await;
    assert_eq!(drained.sent, 0);
    assert!(drained.waiting.is_some_and(|f| f.retries()));
    assert_eq!(local.data.queue.len(), 1);
    // A refresh that fails keeps the copy; one that works keeps the waiting edit on top.
    assert!(local.refresh(&client).await.is_err());
    demo.set_reachable(true);
    local.refresh(&client).await.unwrap();
    assert_eq!(local.data.event_types[1].title, "Intro chat");

    let drained = local.drain(&client).await;
    assert_eq!(drained.sent, 1);
    assert!(local.data.queue.is_empty());
    assert_eq!(client.event_types().await.unwrap()[1].title, "Intro chat");
}

#[tokio::test]
async fn a_refused_edit_leaves_the_queue_and_the_next_ones_still_go() {
    let (_demo, client) = on();
    let mut local = Local::memory().at(Some(NOW));
    local.refresh(&client).await.unwrap();
    let mut clash = renamed(&local, "et2", "Intro call");
    clash.slug = "30-min-meeting".into();
    local.edit(Edit::PutEventType { event_type: clash });
    local.edit(Edit::PatchHost {
        patch: HostPatch {
            welcome: Some("Hello".into()),
            ..Default::default()
        },
    });
    let drained = local.drain(&client).await;
    assert_eq!(drained.sent, 1);
    assert_eq!(drained.refused.len(), 1);
    assert!(drained.refused[0].1.is("slug_taken"));
    assert!(local.data.queue.is_empty());
    // The next refresh shows the service's copy again.
    local.refresh(&client).await.unwrap();
    assert_eq!(local.data.event_types[1].slug, "intro-call");
    assert_eq!(local.data.host.as_ref().unwrap().welcome, "Hello");
}

#[tokio::test]
async fn newer_edits_of_one_item_replace_older_ones_in_the_queue() {
    let mut local = Local::memory().at(Some(NOW));
    local.data.host = Some(Host {
        url: "https://book.hyperbox.email/hossam".into(),
        ..Default::default()
    });
    let et = EventType {
        id: "et9".into(),
        slug: "chat".into(),
        title: "Chat".into(),
        ..Default::default()
    };
    local.edit(Edit::PutEventType {
        event_type: et.clone(),
    });
    assert_eq!(
        local.data.event_types[0].url,
        "https://book.hyperbox.email/hossam/chat"
    );
    local.edit(Edit::PutEventType {
        event_type: EventType {
            title: "Chat 2".into(),
            ..et.clone()
        },
    });
    local.edit(Edit::PatchHost {
        patch: HostPatch {
            name: Some("A".into()),
            ..Default::default()
        },
    });
    local.edit(Edit::PatchHost {
        patch: HostPatch {
            welcome: Some("B".into()),
            ..Default::default()
        },
    });
    assert_eq!(local.data.queue.len(), 2);
    local.edit(Edit::DeleteEventType { id: "et9".into() });
    assert!(local.data.event_types.is_empty());
    assert_eq!(local.data.queue.len(), 2);
    let Edit::PatchHost { patch } = &local.data.queue[0] else {
        panic!("the host patch stays first");
    };
    assert_eq!(
        (patch.name.as_deref(), patch.welcome.as_deref()),
        (Some("A"), Some("B"))
    );
}

fn schedule(id: &str, name: &str) -> Schedule {
    Schedule {
        id: id.into(),
        name: name.into(),
        timezone: "Europe/Berlin".into(),
        ..Default::default()
    }
}

/// Back online: the queue goes out, and the refresh shows what the service has.
async fn back_online(demo: &DemoService, client: &Client, local: &mut Local) -> Vec<String> {
    demo.set_reachable(true);
    let drained = local.drain(client).await;
    let refused = drained
        .refused
        .iter()
        .map(|(_, f)| f.text().to_owned())
        .collect();
    assert!(drained.waiting.is_none() && local.data.queue.is_empty());
    local.refresh(client).await.unwrap();
    refused
}

/// An event type made offline needs its schedule, also when the schedule is edited after it.
#[tokio::test]
async fn an_event_type_made_offline_stays_when_its_new_schedule_is_edited_again() {
    let (demo, client) = on();
    let mut local = Local::memory().at(Some(NOW));
    local.refresh(&client).await.unwrap();
    demo.set_reachable(false);
    local.edit(Edit::PutSchedule {
        schedule: schedule("evenings", "Evenings"),
    });
    let mut et = renamed(&local, "et2", "Evening call");
    (et.id, et.slug) = ("evening".into(), "evening".into());
    et.config.schedule_id = "evenings".into();
    local.edit(Edit::PutEventType { event_type: et });
    local.edit(Edit::PutSchedule {
        schedule: schedule("evenings", "Late evenings"),
    });
    assert_eq!(
        back_online(&demo, &client, &mut local).await,
        [] as [&str; 0]
    );
    assert!(local.data.event_types.iter().any(|e| e.id == "evening"));
    let kept = local.data.schedules.iter().find(|s| s.id == "evenings");
    assert_eq!(kept.unwrap().name, "Late evenings");
}

/// The other way round: an event type that already waits is moved to a schedule made after it.
#[tokio::test]
async fn an_event_type_edited_offline_can_take_a_schedule_made_after_its_first_edit() {
    let (demo, client) = on();
    let mut local = Local::memory().at(Some(NOW));
    local.refresh(&client).await.unwrap();
    demo.set_reachable(false);
    let mut et = renamed(&local, "et2", "Evening call");
    local.edit(Edit::PutEventType {
        event_type: et.clone(),
    });
    local.edit(Edit::PutSchedule {
        schedule: schedule("evenings", "Evenings"),
    });
    et.config.schedule_id = "evenings".into();
    local.edit(Edit::PutEventType { event_type: et });
    assert_eq!(
        back_online(&demo, &client, &mut local).await,
        [] as [&str; 0]
    );
    assert_eq!(local.data.event_types[1].config.schedule_id, "evenings");
}

/// A link that one event type gives up offline goes to another; a later edit of the first keeps
/// that order.
#[tokio::test]
async fn a_link_given_up_offline_goes_to_another_event_type() {
    let (demo, client) = on();
    let mut local = Local::memory().at(Some(NOW));
    local.refresh(&client).await.unwrap();
    demo.set_reachable(false);
    let mut first = renamed(&local, "et2", "Intro call");
    let freed = std::mem::replace(&mut first.slug, "hello".into());
    local.edit(Edit::PutEventType {
        event_type: first.clone(),
    });
    let mut second = renamed(&local, "et1", "Quick call");
    second.slug = freed.clone();
    local.edit(Edit::PutEventType { event_type: second });
    first.title = "Hello".into();
    local.edit(Edit::PutEventType { event_type: first });
    assert_eq!(
        back_online(&demo, &client, &mut local).await,
        [] as [&str; 0]
    );
    let slugs: Vec<&str> = local
        .data
        .event_types
        .iter()
        .take(2)
        .map(|e| e.slug.as_str())
        .collect();
    assert_eq!(slugs, [freed.as_str(), "hello"]);
}

/// An edit that comes while its older one is on its way is sent after it, and the answer to the
/// older one does not take its place in the copy. A refusal of the older one is not told: the
/// newer one has the person's last word.
#[tokio::test]
async fn an_edit_made_while_the_older_one_is_sent_goes_out_after_it() {
    let (_demo, client) = on();
    let mut local = Local::memory().at(Some(NOW));
    local.refresh(&client).await.unwrap();
    let mut clash = renamed(&local, "et2", "First");
    clash.slug = "30-min-meeting".into();
    for older in [renamed(&local, "et2", "First"), clash] {
        local.edit(Edit::PutEventType { event_type: older });
        let sending = local.next_edit().unwrap();
        let newer = EventType {
            slug: "intro-call".into(),
            ..renamed(&local, "et2", "Second")
        };
        local.edit(Edit::PutEventType { event_type: newer });
        let answer = send(&client, &sending).await;
        let mut drained = Drained::default();
        assert!(local.finish(&sending, answer, &mut drained));
        assert_eq!(drained.refused.len(), 0);
        assert_eq!(local.data.event_types[1].title, "Second");
        local.drain(&client).await;
        assert_eq!(client.event_types().await.unwrap()[1].title, "Second");
    }
}

/// The worst cut: the app quits after the edit, before the send. The edit is in the file, and
/// the next run sends it; a delete of an item the service never had is done, not refused.
#[tokio::test]
async fn a_queued_edit_survives_a_restart_and_a_delete_of_a_missing_item_is_done() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("booking.json");
    let (demo, client) = on();
    {
        let mut local = Local::open(&path).at(Some(NOW));
        local.refresh(&client).await.unwrap();
        demo.set_reachable(false);
        let et = renamed(&local, "et1", "Quick call");
        local.edit(Edit::PutEventType { event_type: et });
        local.edit(Edit::DeleteEventType {
            id: "never-sent".into(),
        });
        local.save().unwrap();
    }
    demo.set_reachable(true);
    let mut local = Local::open(&path);
    assert_eq!(local.data.queue.len(), 2);
    assert_eq!(local.data.event_types[0].title, "Quick call");
    let drained = local.drain(&client).await;
    assert_eq!((drained.sent, drained.refused.len()), (2, 0));
    assert_eq!(client.event_types().await.unwrap()[0].title, "Quick call");
    local.save().unwrap();
    assert!(!dir.path().join("booking.json.tmp").exists());
}

#[test]
fn an_unreadable_copy_is_kept_aside_and_the_copy_starts_empty() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("booking.json");
    std::fs::write(&path, b"{ not json").unwrap();
    let local = Local::open(&path);
    assert!(!local.is_on());
    assert!(dir.path().join("booking.json.bad").exists());
}

#[tokio::test]
async fn changes_after_the_first_read_are_new_and_carry_their_booking() {
    let (demo, client) = on();
    let mut local = Local::memory().at(Some(NOW));
    local.refresh(&client).await.unwrap();
    // The first read only learns the place in the feed.
    assert!(local.changes(&client).await.unwrap().is_empty());
    let id = demo
        .book(
            "30-min-meeting",
            "2026-11-11T09:00:00Z",
            "Dalia Mansour",
            "dalia@example.com",
        )
        .unwrap();
    let seen = local.changes(&client).await.unwrap();
    assert_eq!(seen.len(), 1);
    let (change, booking) = &seen[0];
    assert_eq!(change.kind, ChangeKind::Created);
    assert_eq!(booking.as_ref().unwrap().name, "Dalia Mansour");
    assert!(local.data.bookings["upcoming"].iter().any(|b| b.id == id));
    // Nothing new: nothing seen; offline is an error, and the loop tries again later.
    assert!(local.changes(&client).await.unwrap().is_empty());
    demo.set_reachable(false);
    assert!(local.changes(&client).await.is_err());
}

#[tokio::test]
async fn a_canceled_booking_moves_to_the_canceled_view() {
    let (_demo, client) = on();
    let mut local = Local::memory().at(Some(NOW));
    local.refresh(&client).await.unwrap();
    let canceled = client.cancel("b2", "").await.unwrap().unwrap();
    local.put_booking(canceled);
    assert!(!local.data.bookings["upcoming"].iter().any(|b| b.id == "b2"));
    assert!(local.data.bookings["canceled"].iter().any(|b| b.id == "b2"));
    assert_eq!(local.booking("b2").unwrap().status, BookingStatus::Canceled);
}
