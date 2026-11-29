//! The client against the deployed booking service, end to end, with a throwaway host
//! (`hb-e2e-<random>`, an example.com address). It never uploads calendar access. The host is
//! deleted at the end, also when a step fails. It needs the network, so it runs only on request:
//!
//!     cargo test -p hyperbox-booking --test live -- --ignored --nocapture
//!
//! `HYPERBOX_BOOKING_URL` picks another service.

use std::sync::Arc;

use hyperbox_booking::model::*;
use hyperbox_booking::wire::{HttpWire, base_url};
use hyperbox_booking::{Client, Failure};

fn random() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{:x}", nanos ^ u128::from(std::process::id()) << 20)
        .chars()
        .rev()
        .take(8)
        .collect()
}

fn step<T>(what: &str, result: Result<T, Failure>) -> Result<T, String> {
    match result {
        Ok(value) => {
            println!("ok   {what}");
            Ok(value)
        }
        Err(f) => Err(format!(
            "{what}: {:?} (code {:?}, field {:?})",
            f.error, f.code, f.field
        )),
    }
}

#[tokio::test]
#[ignore = "needs the network and the deployed booking service"]
async fn a_throwaway_host_end_to_end() {
    let base = base_url();
    let wire = HttpWire::new(&base).expect("the service address reads");
    let anonymous = Client::new(Arc::new(wire));
    let slug = format!("hb-e2e-{}", random());
    println!("service {base}, host {slug}");

    let check = step("slug check", anonymous.slug_check(&slug).await).unwrap();
    assert!(check.free, "a random name is free: {check:?}");
    let signed = step(
        "sign up",
        anonymous
            .sign_up(&SignUp {
                slug: slug.clone(),
                name: "Hyperbox E2E".into(),
                email: "e2e@example.com".into(),
                timezone: "Europe/Berlin".into(),
                locale: Some("en".into()),
            })
            .await,
    )
    .unwrap();
    let client = anonymous.with_key(&signed.api_key);

    // A failed check inside `run` panics on its own task: the host is deleted either way.
    let outcome = match tokio::spawn(run(client.clone(), anonymous.clone(), slug.clone())).await {
        Ok(result) => result,
        Err(panic) => Err(format!("a check failed: {panic}")),
    };
    // Always: the throwaway host goes.
    let deleted = step("delete the host", client.delete_host().await);
    let gone = client.host().await;
    println!(
        "after delete, GET /host: {:?}",
        gone.as_ref().map(|_| ()).map_err(|f| f.code.clone())
    );
    if let Err(message) = outcome {
        panic!("{message}");
    }
    deleted.unwrap();
    assert!(gone.is_err(), "the deleted key no longer works");
}

async fn run(client: Client, anonymous: Client, slug: String) -> Result<(), String> {
    let slug = slug.as_str();
    let host = step("read the host", client.host().await)?;
    assert_eq!(host.slug, slug);
    assert!(host.url.ends_with(&format!("/{slug}")), "{}", host.url);
    let taken = step(
        "slug check of the new name",
        anonymous.slug_check(slug).await,
    )?;
    assert!(!taken.free && taken.suggestions.len() <= 2, "{taken:?}");

    let host = step(
        "update the host",
        client
            .update_host(&HostPatch {
                welcome: Some("Pick a time.".into()),
                notify_email: Some(false),
                ..Default::default()
            })
            .await,
    )?;
    assert_eq!(host.welcome, "Pick a time.");
    assert!(!host.notify_email);

    assert!(step("connections", client.connections().await)?.is_empty());
    let schedule = step(
        "put a schedule",
        client
            .put_schedule(&Schedule::working_hours(
                "s-e2e",
                "Working hours",
                "Europe/Berlin",
            ))
            .await,
    )?;
    assert_eq!(schedule.weekly[1], vec![(540, 1020)]);
    let mut evenings = Schedule::working_hours("s-e2e-2", "Evenings", "Europe/Berlin");
    evenings.overrides.insert("2026-12-24".into(), Vec::new());
    step(
        "put a second schedule",
        client.put_schedule(&evenings).await,
    )?;
    let schedules = step("list schedules", client.schedules().await)?;
    assert_eq!(schedules.len(), 2);

    let event_type = EventType {
        id: "et-e2e".into(),
        slug: "intro-call".into(),
        title: "Intro call".into(),
        description: "An end-to-end check.".into(),
        active: true,
        config: EventTypeConfig {
            durations: vec![20, 40],
            default_duration: 20,
            schedule_id: "s-e2e".into(),
            min_notice: 0,
            questions: vec![Question {
                id: "q1".into(),
                label: "Topic".into(),
                kind: QuestionKind::Line,
                required: false,
                options: None,
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    let saved = step(
        "put an event type",
        client.put_event_type(&event_type).await,
    )?;
    assert!(
        saved.url.ends_with(&format!("/{slug}/intro-call")),
        "{}",
        saved.url
    );
    let clash = client
        .put_event_type(&EventType {
            id: "et-e2e-2".into(),
            ..event_type.clone()
        })
        .await;
    match clash {
        Err(f) if f.is("slug_taken") => {
            println!("ok   a second event type with the same link is refused")
        }
        other => return Err(format!("the same link twice: {other:?}")),
    }
    let in_use = client.delete_schedule("s-e2e").await;
    match in_use {
        Err(f) if f.is("in_use") => println!("ok   a schedule in use cannot be deleted"),
        other => return Err(format!("delete of a schedule in use: {other:?}")),
    }
    step(
        "delete the unused schedule",
        client.delete_schedule("s-e2e-2").await,
    )?;
    let types = step("list event types", client.event_types().await)?;
    assert_eq!(types.len(), 1);
    assert_eq!(types[0].config.durations, [20, 40]);

    // No calendar to add bookings to (this test gives the service no calendar access): booking
    // pauses, and every day of the range comes back with no times.
    let today = jiff::Zoned::now().date();
    let to = today.checked_add(jiff::ToSpan::days(13)).unwrap();
    let slots = step(
        "read free times",
        client
            .slots(
                "et-e2e",
                &SlotQuery {
                    from: today.to_string(),
                    to: to.to_string(),
                    timezone: "Europe/Berlin".into(),
                    duration: Some(20),
                },
            )
            .await,
    )?;
    assert_eq!(slots.days.len(), 14, "{slots:?}");
    assert!(slots.days.iter().all(|d| d.slots.is_empty()), "{slots:?}");
    assert_eq!(slots.timezone, "Europe/Berlin");

    let single = step("single-use link", client.single_use("et-e2e").await)?;
    assert!(single.contains("/s/"), "{single}");

    let page = step(
        "upcoming bookings",
        client
            .bookings(&BookingQuery {
                view: View::Upcoming,
                ..Default::default()
            })
            .await,
    )?;
    assert!(page.bookings.is_empty());
    let changes = step("changes feed", client.changes(0).await)?;
    println!("     changes seq {}", changes.seq);
    step("webhooks", client.webhooks().await)?;
    let today = today.to_string();
    step("insights", client.insights(&today, &to.to_string()).await)?;
    step(
        "delete the event type",
        client.delete_event_type("et-e2e").await,
    )?;
    Ok(())
}
