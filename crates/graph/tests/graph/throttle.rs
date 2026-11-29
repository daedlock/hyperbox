use std::sync::Arc;
use std::time::Duration;

use hyperbox_conformance::gmail::FakeToken;
use hyperbox_conformance::graph::{FakeGraph, MAX_IN_FLIGHT, TOKEN, single};
use hyperbox_core::contract::calendar::{CalendarRange, CalendarSource};
use hyperbox_graph::{Error, Graph, MailboxLimit};
use tokio::task::JoinSet;

use crate::{MAIN, client};

#[tokio::test]
async fn a_429_with_retry_after_holds_every_request_of_the_mailbox() {
    let fake = FakeGraph::start().await;
    fake.put(
        MAIN,
        single(
            "e1",
            "Dentist",
            "2026-11-20T09:00:00",
            "2026-11-20T10:00:00",
        ),
    );
    let graph = Arc::new(client(&fake));
    fake.fault(429, Some("2"), Some("ApplicationThrottled"));

    let err = graph.calendars().await.unwrap_err();
    assert_eq!(
        err,
        Error::Server {
            message: "Microsoft Graph answered 429 Too Many Requests (ApplicationThrottled)".into(),
            retry_after: Some(2),
        }
    );
    // Other runners of the same mailbox: a read and a write's lane.
    let mut runners = JoinSet::new();
    for id in ["e1", "e1", "e1"] {
        let graph = Arc::clone(&graph);
        runners.spawn(async move { graph.event(MAIN, id).await.map(|e| e.is_some()) });
    }
    while let Some(found) = runners.join_next().await {
        assert!(found.unwrap().unwrap());
    }

    let seen = fake.take_seen();
    let throttled = seen[0].arrived;
    for later in &seen[1..] {
        assert!(
            later.arrived.duration_since(throttled) >= Duration::from_millis(1900),
            "a request went out {:?} after the 429",
            later.arrived.duration_since(throttled)
        );
    }
}

#[tokio::test]
async fn at_most_four_requests_are_in_flight() {
    let fake = FakeGraph::start().await;
    fake.put(
        MAIN,
        single(
            "e1",
            "Dentist",
            "2026-11-20T09:00:00",
            "2026-11-20T10:00:00",
        ),
    );
    fake.state().delay = Duration::from_millis(300);
    let graph = Arc::new(client(&fake));

    let mut runners = JoinSet::new();
    for _ in 0..12 {
        let graph = Arc::clone(&graph);
        runners.spawn(async move { graph.event(MAIN, "e1").await });
    }
    while let Some(found) = runners.join_next().await {
        assert!(found.unwrap().unwrap().is_some());
    }

    assert_eq!(fake.state().seen.len(), 12);
    assert_eq!(fake.peak_in_flight(), 4);
}

/// The fake keeps Outlook's limit: a fifth request in flight gets a 429 with `Retry-After`.
#[tokio::test]
async fn the_fake_refuses_a_fifth_request_in_flight() {
    let fake = FakeGraph::start().await;
    fake.state().delay = Duration::from_millis(300);
    let http = reqwest::Client::new();
    let mut requests = JoinSet::new();
    for _ in 0..=MAX_IN_FLIGHT {
        let request = http
            .get(format!("{}/v1.0/me/calendar", fake.uri()))
            .bearer_auth(TOKEN);
        requests.spawn(async move {
            let answer = request.send().await.unwrap();
            let retry_after = answer.headers().get("retry-after").cloned();
            (answer.status().as_u16(), retry_after)
        });
    }
    let mut answers = requests.join_all().await;
    answers.sort_by_key(|(status, _)| *status);
    let statuses: Vec<u16> = answers.iter().map(|(status, _)| *status).collect();
    assert_eq!(statuses, [200, 200, 200, 200, 429]);
    assert_eq!(answers[4].1.as_ref().map(|v| v.as_bytes()), Some(&b"1"[..]));
}

/// The calendar source under load: many reads at once never pass four in flight, so the fake
/// never answers 429.
#[tokio::test]
async fn the_calendar_source_stays_at_four_in_flight() {
    let fake = FakeGraph::start().await;
    fake.state().delay = Duration::from_millis(200);
    let graph = Arc::new(client(&fake));
    let window = CalendarRange {
        start_ms: 1_790_000_000_000,
        end_ms: 1_800_000_000_000,
        start_date: String::new(),
        end_date: String::new(),
    };
    let mut reads = JoinSet::new();
    for _ in 0..8 {
        let (graph, window) = (Arc::clone(&graph), window.clone());
        reads.spawn(async move { CalendarSource::changes(&*graph, MAIN, &window, None).await });
    }
    while let Some(page) = reads.join_next().await {
        page.unwrap().unwrap();
    }
    assert_eq!(fake.peak_in_flight(), MAX_IN_FLIGHT);
}

/// Two clients of one mailbox (the engine's calendar and a week read) share its limit: reads
/// of both at once never pass four in flight, so the fake never answers 429.
#[tokio::test]
async fn two_clients_of_one_mailbox_stay_at_four_in_flight() {
    let fake = FakeGraph::start().await;
    fake.state().delay = Duration::from_millis(200);
    let limit = MailboxLimit::new();
    let client =
        || Arc::new(Graph::routed_with(FakeToken::new(TOKEN), &fake.uri(), &limit).unwrap());
    let (engine, week) = (client(), client());
    let window = CalendarRange {
        start_ms: 1_790_000_000_000,
        end_ms: 1_800_000_000_000,
        start_date: String::new(),
        end_date: String::new(),
    };
    let mut reads = JoinSet::new();
    for graph in [
        &engine, &week, &engine, &week, &engine, &week, &engine, &week,
    ] {
        let (graph, window) = (Arc::clone(graph), window.clone());
        reads.spawn(async move { CalendarSource::changes(&*graph, MAIN, &window, None).await });
    }
    while let Some(page) = reads.join_next().await {
        page.unwrap().unwrap();
    }
    assert_eq!(fake.peak_in_flight(), MAX_IN_FLIGHT);
}
