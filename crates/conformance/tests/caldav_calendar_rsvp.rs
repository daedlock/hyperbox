//! Answers to invitations on CalDAV (contract v16c) through the engine, the RSVP cases
//! that Google passes (`google_calendar_conflict.rs`
//! `an_answer_goes_through_respond_in_both_etag_models`): `respond` sets only the account's
//! own PARTSTAT on the server's current copy, the organizer's and the other guests' lines
//! stay, and "Following" answers each later occurrence (no split). Fastmail and iCloud
//! schedule on the server (RFC 6638: it sends the REPLY); the old Nextcloud layout does not,
//! and the engine sends the REPLY, and an organizer's REQUEST and CANCEL, by mail through the
//! Outbox (iMIP, RFC 6047). An answer whose PUT the server stored but whose answer was lost is
//! not written again, is no conflict, and its REPLY goes once.
use std::time::Duration;

use hyperbox_conformance::caldav_calendar::{CalDavFixture, USER};
use hyperbox_conformance::calendar_suite::{CalendarFixture, Run};
use hyperbox_core::contract::calendar::{
    CalendarEvent, Change, EventAction, LocalChange, Role, Rsvp, Scheduling, Scope,
};
use hyperbox_core::contract::store::{ObjectCopy, Store};
use hyperbox_sync::{CalendarOutcome, Event};

const E1: &str = "00000000-0000-4000-8000-0000000000e1";
const E2: &str = "00000000-0000-4000-8000-0000000000e2";
const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;
const WEEK_MS: i64 = 7 * DAY_MS;

/// A change to the fake server that hides its principal, by the case it shows.
type Breaks = fn(&mut hyperbox_conformance::caldav::DavState);

fn tomorrow() -> i64 {
    (jiff::Timestamp::now().as_millisecond() + DAY_MS) / HOUR_MS * HOUR_MS
}

/// RFC 5545 UTC date-time, the RECURRENCE-ID form.
fn utc(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .unwrap()
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string()
}

/// The layouts: Fastmail and iCloud schedule on the server, the old Nextcloud does not.
async fn layouts() -> Vec<(&'static str, CalDavFixture)> {
    vec![
        ("fastmail", CalDavFixture::fastmail().await.writing()),
        ("icloud", CalDavFixture::icloud().await.writing()),
        ("nextcloud", CalDavFixture::nextcloud().await.writing()),
    ]
}

/// A weekly invitation of four from `start`: Boss organizes it, the account and Zed are
/// invited, Zed declined.
fn invitation(f: &CalDavFixture, start: i64) {
    let ics = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example.com//fake//EN\r\nBEGIN:VEVENT\r\n\
UID:inv\r\nDTSTAMP:20261118T090000Z\r\nDTSTART:{}\r\nDTEND:{}\r\nRRULE:FREQ=WEEKLY;COUNT=4\r\n\
SUMMARY:Review\r\nSEQUENCE:2\r\nORGANIZER;CN=Boss:mailto:boss@example.com\r\n\
ATTENDEE;PARTSTAT=ACCEPTED:mailto:boss@example.com\r\n\
ATTENDEE;CN=Lina;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:{USER}\r\n\
ATTENDEE;PARTSTAT=DECLINED:mailto:z@example.com\r\nCATEGORIES:Work\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n",
        utc(start),
        utc(start + HOUR_MS),
    );
    f.personal(|c| c.put_at("inv.ics", &ics, &utc(start), &utc(start + 5 * WEEK_MS)));
}

fn row(run: &Run<'_, CalDavFixture>, uid: &str) -> Option<CalendarEvent> {
    run.rows().into_iter().find(|e| e.uid == uid)
}

fn calendar(run: &Run<'_, CalDavFixture>, f: &CalDavFixture) -> i64 {
    (run.store().calendars().unwrap().into_iter())
        .find(|c| c.remote_id == f.calendar())
        .unwrap()
        .id
}

/// Queues the account's answer on the stored occurrence `uid` as the app does.
fn answer(
    run: &Run<'_, CalDavFixture>,
    f: &CalDavFixture,
    uid: &str,
    scope: Scope,
    answer: Rsvp,
    request: &str,
) {
    let row = row(run, uid).expect("the occurrence is stored");
    let series = Some(row.details.series_id.clone()).filter(|s| !s.is_empty());
    let action = EventAction {
        request: request.into(),
        calendar: f.calendar(),
        uid: uid.into(),
        etag: row.details.etag.clone(),
        series: series.clone(),
        scope,
        change: Change::Answer(answer),
    };
    let local = LocalChange::Series {
        uid,
        series: series.as_deref().filter(|_| scope != Scope::This),
        following: (scope == Scope::Following).then(|| row.details.original_start_ms.unwrap()),
        answer: Some(answer),
    };
    run.store()
        .queue_calendar_action(calendar(run, f), &action, local)
        .unwrap();
}

/// The next `n` ends of queued changes, and whether a conflict was raised.
async fn outcomes(run: &mut Run<'_, CalDavFixture>, n: usize) -> (Vec<CalendarOutcome>, bool) {
    let events = run.events();
    let mut ends = Vec::new();
    let mut conflict = false;
    tokio::time::timeout(Duration::from_secs(60), async {
        while ends.len() < n {
            match events.recv().await.unwrap() {
                Event::CalendarAction { outcome, .. } => ends.push(outcome),
                Event::CalendarConflict { .. } => conflict = true,
                _ => {}
            }
        }
    })
    .await
    .expect("the queued changes did not end");
    (ends, conflict)
}

fn is_sent(outcome: &CalendarOutcome) -> bool {
    matches!(outcome, CalendarOutcome::Sent { .. })
}

/// The PUT and DELETE requests the host got, with the `If-Match` of each.
async fn writes(f: &CalDavFixture) -> Vec<(String, Option<String>)> {
    let requests = f.fake.requests(f.host()).await;
    let matches = f.fake.header(f.host(), "if-match").await;
    (requests.into_iter().zip(matches))
        .filter(|(r, _)| r.starts_with("PUT ") || r.starts_with("DELETE "))
        .collect()
}

fn server(f: &CalDavFixture) -> String {
    f.personal(|c| c.object("inv.ics")).unwrap().0
}

fn etag(f: &CalDavFixture) -> String {
    f.personal(|c| c.object("inv.ics")).unwrap().1
}

/// The PARTSTAT of `email` in the server's VEVENT `rid` (`None`: the master).
fn partstat(f: &CalDavFixture, email: &str, rid: Option<&str>) -> Option<hyperbox_ical::PartStat> {
    let text = server(f);
    let parsed = hyperbox_ical::parse(text.as_bytes(), "UTC").unwrap();
    let object = parsed.objects.into_iter().next()?;
    let event = match rid {
        None => object.master,
        Some(rid) => {
            (object.overrides.into_iter()).find(|o| o.recurrence_id.as_deref() == Some(rid))
        }
    }?;
    (event.attendees.into_iter())
        .find(|a| a.person.email.eq_ignore_ascii_case(email))
        .map(|a| a.status)
}

/// RSVP as on Google, on each layout: the invitation is the account's to answer; an answer to
/// one occurrence is one PUT under the copy's etag that sets only the account's PARTSTAT in a
/// new override; "Following" answers each later occurrence with no split; the other lines stay.
#[tokio::test]
async fn an_answer_goes_through_respond_on_each_layout() {
    use hyperbox_ical::PartStat::*;
    for (layout, f) in layouts().await {
        let start = tomorrow();
        invitation(&f, start);
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        let second = format!("inv_{}", utc(start + WEEK_MS));
        let details = row(&run, &second).unwrap().details;
        assert_eq!(details.role, Role::Guest, "{layout}");
        assert!(
            details.own_guest_copy,
            "{layout}: the app offers the answer"
        );
        assert_eq!(details.response, Some(Rsvp::Unanswered), "{layout}");

        let seen = etag(&f);
        answer(&run, &f, &second, Scope::This, Rsvp::Yes, E1);
        run.engine().send_calendar_actions(run.account);
        let (ends, raised) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{layout}: {ends:?}");
        assert!(!raised, "{layout}");
        let sent = writes(&f).await;
        assert_eq!(sent.len(), 1, "{layout}: {sent:?}");
        assert!(sent[0].0.starts_with("PUT ") && sent[0].0.ends_with("/inv.ics"));
        assert_eq!(sent[0].1.as_deref(), Some(seen.as_str()), "{layout}");
        let rid2 = utc(start + WEEK_MS);
        assert_eq!(partstat(&f, USER, Some(&rid2)), Some(Accepted), "{layout}");
        assert_eq!(partstat(&f, USER, None), Some(NeedsAction), "{layout}");
        assert_eq!(
            partstat(&f, "z@example.com", None),
            Some(Declined),
            "{layout}"
        );
        assert_eq!(
            partstat(&f, "boss@example.com", None),
            Some(Accepted),
            "{layout}"
        );
        assert!(server(&f).contains("CATEGORIES:Work"), "{layout}");
        assert_eq!(
            row(&run, &second).unwrap().details.response,
            Some(Rsvp::Yes)
        );
        // The server's copy after the answer is the base of the next write, before a refresh.
        let (stored, _) = (run.store())
            .calendar_object(calendar(&run, &f), "inv", ObjectCopy::Local)
            .unwrap()
            .unwrap();
        assert_eq!(stored.revision, Some(etag(&f)), "{layout}");
        let lf = |text: &str| text.replace("\r\n", "\n");
        assert_eq!(
            stored.raw.map(|t| lf(&t)),
            Some(lf(&server(&f))),
            "{layout}"
        );

        let third = format!("inv_{}", utc(start + 2 * WEEK_MS));
        answer(&run, &f, &third, Scope::Following, Rsvp::No, E2);
        run.engine().send_calendar_actions(run.account);
        let (ends, raised) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{layout}: {ends:?}");
        assert!(!raised, "{layout}");
        assert_eq!(
            f.personal(|c| c.named("inv")),
            ["inv.ics"],
            "{layout}: no split"
        );
        assert!(
            writes(&f)
                .await
                .iter()
                .all(|(r, _)| r.starts_with("PUT ") && r.ends_with("/inv.ics"))
        );
        for week in [2, 3] {
            let rid = utc(start + week * WEEK_MS);
            assert_eq!(
                partstat(&f, USER, Some(&rid)),
                Some(Declined),
                "{layout}: {week}"
            );
        }
        assert_eq!(partstat(&f, USER, Some(&rid2)), Some(Accepted), "{layout}");
        assert_eq!(partstat(&f, USER, None), Some(NeedsAction), "{layout}");

        run.refresh().await;
        assert_eq!(
            row(&run, &second).unwrap().details.response,
            Some(Rsvp::Yes)
        );
        let fourth = format!("inv_{}", utc(start + 3 * WEEK_MS));
        assert_eq!(row(&run, &fourth).unwrap().details.response, Some(Rsvp::No));
        assert!(!run.queued(), "{layout}");
        run.stop().await;

        let expected = match layout {
            "nextcloud" => Scheduling::Imip,
            _ => Scheduling::Server,
        };
        assert_eq!(f.caldav().scheduling().await, Ok(expected), "{layout}");
    }
}

/// The server stores the answer's PUT, and the app loses its answer: before the status line
/// (Fastmail, iCloud) and after it (Fastmail). The replay reads the server's copy, finds the
/// answer there and writes nothing again: one PUT, no conflict, and the row keeps the answer.
#[tokio::test]
async fn an_answer_cut_after_the_server_stored_it_is_written_once_and_is_no_conflict() {
    for (layout, after_status) in [("fastmail", false), ("fastmail", true), ("icloud", false)] {
        let f = match layout {
            "icloud" => CalDavFixture::icloud().await.writing(),
            _ => CalDavFixture::fastmail().await.writing(),
        };
        let start = tomorrow();
        invitation(&f, start);
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        let second = format!("inv_{}", utc(start + WEEK_MS));
        if after_status {
            f.fake.cut_after_status(f.host(), "inv.ics").await;
        } else {
            f.state().lose_answers = 1;
        }
        answer(&run, &f, &second, Scope::This, Rsvp::Maybe, E1);
        run.engine().send_calendar_actions(run.account);
        let (ends, raised) = outcomes(&mut run, 1).await;
        let case = format!("{layout}, after the status line: {after_status}");
        assert!(is_sent(&ends[0]), "{case}: {ends:?}");
        assert!(!raised, "{case}");
        assert_eq!(writes(&f).await.len(), 1, "{case}");
        let rid = utc(start + WEEK_MS);
        assert_eq!(
            partstat(&f, USER, Some(&rid)),
            Some(hyperbox_ical::PartStat::Tentative),
            "{case}"
        );
        run.refresh().await;
        assert_eq!(
            row(&run, &second).unwrap().details.response,
            Some(Rsvp::Maybe)
        );
        assert!(!run.queued(), "{case}");
        run.stop().await;
    }
}

/// The organizer changes the invitation while the answer waits: the answer reads the server's
/// current copy and goes on it. The organizer's change stays, and it is no conflict.
#[tokio::test]
async fn an_answer_goes_on_the_copy_another_device_changed() {
    let f = CalDavFixture::fastmail().await.writing();
    let start = tomorrow();
    invitation(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    answer(
        &run,
        &f,
        &format!("inv_{}", utc(start)),
        Scope::All,
        Rsvp::Yes,
        E1,
    );
    // The organizer renamed it after Hyperbox read it.
    let renamed = server(&f).replace("SUMMARY:Review", "SUMMARY:Review (room 4)");
    f.personal(|c| c.put_at("inv.ics", &renamed, &utc(start), &utc(start + 5 * WEEK_MS)));
    run.open().await;
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert!(!raised);
    let text = server(&f);
    assert!(text.contains("SUMMARY:Review (room 4)"), "{text}");
    assert_eq!(
        partstat(&f, USER, None),
        Some(hyperbox_ical::PartStat::Accepted)
    );
    assert_eq!(writes(&f).await.len(), 1);
    run.stop().await;
}

/// Waits until the account sent `n` mails, and gives every mail it sent.
async fn mailed(run: &mut Run<'_, CalDavFixture>, n: usize) -> Vec<String> {
    tokio::time::timeout(Duration::from_secs(60), async {
        while run.sent_mail().len() < n {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the mails did not leave the Outbox");
    (run.sent_mail().into_iter())
        .map(|raw| String::from_utf8_lossy(&raw).replace("\r\n ", ""))
        .collect()
}

/// The iCalendar part of a sent mail (7bit or base64, as the builder wrote it).
fn calendar_part(mail: &str) -> String {
    let at = mail
        .find("Content-Type: text/calendar")
        .expect("an iMIP part");
    let part = &mail[at..];
    let body = part.split("\r\n\r\n").nth(1).unwrap_or_default();
    let body = body.split("\r\n--").next().unwrap_or_default();
    if part[..part.find("\r\n\r\n").unwrap_or(0)].contains("base64") {
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(body.replace("\r\n", ""))
            .unwrap();
        String::from_utf8(bytes).unwrap()
    } else {
        body.to_owned()
    }
}

/// A server without scheduling (iMIP): the answer goes on the server's copy, and the REPLY
/// goes once by mail to the organizer, also when the app is cut off after the server stored
/// the PUT (before or after the status line), and when the change is sent again after its
/// mail entered the Outbox (the end of the change was not saved).
#[tokio::test]
async fn imip_reply_is_sent_once_after_a_cut() {
    for after_status in [false, true] {
        let f = CalDavFixture::nextcloud().await.writing();
        let start = tomorrow();
        invitation(&f, start);
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        let second = format!("inv_{}", utc(start + WEEK_MS));
        if after_status {
            f.fake.cut_after_status(f.host(), "inv.ics").await;
        } else {
            f.state().lose_answers = 1;
        }
        answer(&run, &f, &second, Scope::This, Rsvp::Yes, E1);
        run.engine().send_calendar_actions(run.account);
        let (ends, raised) = outcomes(&mut run, 1).await;
        let case = format!("after the status line: {after_status}");
        assert!(is_sent(&ends[0]), "{case}: {ends:?}");
        assert!(!raised, "{case}");
        assert_eq!(writes(&f).await.len(), 1, "{case}");
        let rid = utc(start + WEEK_MS);
        assert_eq!(
            partstat(&f, USER, Some(&rid)),
            Some(hyperbox_ical::PartStat::Accepted),
            "{case}"
        );
        let mails = mailed(&mut run, 1).await;
        assert_eq!(mails.len(), 1, "{case}");
        let mail = &mails[0];
        assert!(
            mail.contains("To: boss@example.com") || mail.contains("To: Boss <boss@example.com>"),
            "{mail}"
        );
        assert!(mail.contains("Subject: Accepted: Review"), "{mail}");
        let ics = calendar_part(mail);
        assert!(ics.contains("METHOD:REPLY"), "{ics}");
        assert!(ics.contains(&format!("RECURRENCE-ID:{rid}")), "{ics}");
        assert!(ics.contains("PARTSTAT=ACCEPTED"), "{ics}");
        assert!(
            !ics.contains("z@example.com"),
            "only the account's own line: {ics}"
        );

        // The app stopped after the mail entered the Outbox and before it saved the end: the
        // same change comes again. The server has the answer, and the mail went already.
        answer(&run, &f, &second, Scope::This, Rsvp::Yes, E1);
        run.engine().send_calendar_actions(run.account);
        let (ends, _) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{case}: {ends:?}");
        assert_eq!(writes(&f).await.len(), 1, "{case}: no second write");
        assert!(run.engine().outbox().await.unwrap().is_empty(), "{case}");
        assert_eq!(run.sent_mail().len(), 1, "{case}: the REPLY went once");
        run.stop().await;
    }
}

/// On a server without scheduling the organizer's changes go by mail: a new event with guests
/// is a REQUEST to each guest, an edit a REQUEST with a higher SEQUENCE, a delete a CANCEL.
/// A server that schedules (Fastmail) gets the same changes and no mail.
#[tokio::test]
async fn an_organizers_changes_go_by_mail_only_without_server_scheduling() {
    for (layout, f) in [
        ("nextcloud", CalDavFixture::nextcloud().await.writing()),
        ("fastmail", CalDavFixture::fastmail().await.writing()),
    ] {
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        let made = "6f1c2b9a-5d1e-4c3b-9a7f-2e8d4c1b0a9e";
        run.create(made, "Planning", tomorrow());
        run.engine().send_calendar_actions(run.account);
        let (ends, _) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{layout}: {ends:?}");
        run.refresh().await;
        run.edit_with_guests(
            made,
            "Planning",
            E1,
            &["dalia@example.com", "omar@example.com"],
        );
        run.engine().send_calendar_actions(run.account);
        let (ends, _) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{layout}: {ends:?}");
        run.refresh().await;
        run.edit_as(made, "Planning (room 4)", E2);
        run.engine().send_calendar_actions(run.account);
        let (ends, _) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{layout}: {ends:?}");
        run.refresh().await;
        run.delete_as(made, Scope::All, "00000000-0000-4000-8000-0000000000e3");
        run.engine().send_calendar_actions(run.account);
        let (ends, _) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{layout}: {ends:?}");
        if layout == "fastmail" {
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert!(
                run.sent_mail().is_empty(),
                "{layout}: the server tells the guests"
            );
            assert!(run.engine().outbox().await.unwrap().is_empty());
            run.stop().await;
            continue;
        }
        let mails = mailed(&mut run, 3).await;
        assert_eq!(mails.len(), 3, "{layout}");
        let parts: Vec<String> = mails.iter().map(|m| calendar_part(m)).collect();
        let sequence = |ics: &str| {
            ics.lines()
                .find_map(|l| l.trim().strip_prefix("SEQUENCE:"))
                .map_or(0, |n| n.parse::<u32>().unwrap())
        };
        assert!(parts[0].contains("METHOD:REQUEST"), "{}", parts[0]);
        assert!(mails[0].contains("dalia@example.com") && mails[0].contains("omar@example.com"));
        assert!(parts[1].contains("METHOD:REQUEST") && parts[1].contains("Planning (room 4)"));
        assert!(
            sequence(&parts[1]) > sequence(&parts[0]),
            "{}\n{}",
            parts[0],
            parts[1]
        );
        assert!(parts[2].contains("METHOD:CANCEL") && parts[2].contains("STATUS:CANCELLED"));
        assert!(sequence(&parts[2]) > sequence(&parts[1]));
        assert!(
            mails.iter().all(|m| m.contains(&format!("From: {USER}"))),
            "{}",
            mails[0]
        );
        run.stop().await;
    }
}

/// Fastmail names `calendar-auto-schedule`, and its principal cannot be read (a redirect to
/// another host, a principal on another host, a missing principal): the server may send the
/// invitations, so the engine sends no mail.
#[tokio::test]
async fn no_mail_goes_when_a_server_that_schedules_hides_its_principal() {
    let cases: [(&str, Breaks); 3] = [
        ("a redirect", |s| {
            let principal = s.principal.clone().unwrap();
            s.redirects
                .insert(principal, "https://evil.example.net/p/".into());
        }),
        ("another host", |s| {
            s.principal = Some("https://evil.example.net/p/".into())
        }),
        ("missing", |s| {
            s.principal = Some("/dav/principals/gone/".into())
        }),
    ];
    for (case, hide) in cases {
        let f = CalDavFixture::fastmail().await.writing();
        hide(&mut f.state());
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        let made = "6f1c2b9a-5d1e-4c3b-9a7f-2e8d4c1b0a9e";
        run.create(made, "Planning", tomorrow());
        run.engine().send_calendar_actions(run.account);
        let (ends, _) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{case}: {ends:?}");
        run.refresh().await;
        run.edit_with_guests(made, "Planning", E1, &["dalia@example.com"]);
        run.engine().send_calendar_actions(run.account);
        let (ends, _) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{case}: {ends:?}");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            run.sent_mail().is_empty(),
            "{case}: the server tells the guests"
        );
        assert!(run.engine().outbox().await.unwrap().is_empty(), "{case}");
        run.stop().await;
    }
}

/// The server refuses the scheduling question (`OPTIONS` 403) at the calendar list and at the
/// write: who sends is not known, so that change goes without a mail and is not marked. When
/// the server answers, the next list learns `Imip`, and the next change's REQUEST goes by mail.
#[tokio::test]
async fn no_mail_goes_until_the_server_says_who_schedules() {
    let f = CalDavFixture::nextcloud().await.writing();
    let start = tomorrow();
    let ics = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example.com//fake//EN\r\nBEGIN:VEVENT\r\n\
UID:org\r\nDTSTAMP:20261118T090000Z\r\nDTSTART:{}\r\nDTEND:{}\r\nSUMMARY:Sync\r\n\
ORGANIZER:mailto:{USER}\r\nATTENDEE;PARTSTAT=ACCEPTED:mailto:{USER}\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:dalia@example.com\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        utc(start),
        utc(start + HOUR_MS),
    );
    f.personal(|c| c.put_at("org.ics", &ics, &utc(start), &utc(start + HOUR_MS)));
    f.state().options_refused = true;
    let mut run = Run::start(&f).await;
    run.refreshed().await;

    run.edit_as("org", "Sync (moved)", E1);
    run.engine().send_calendar_actions(run.account);
    let (ends, _) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(run.sent_mail().is_empty(), "not known: no mail");
    assert!(run.engine().outbox().await.unwrap().is_empty());

    f.state().options_refused = false;
    run.refresh().await;
    run.edit_as("org", "Sync (room 4)", E2);
    run.engine().send_calendar_actions(run.account);
    let (ends, _) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    let mails = mailed(&mut run, 1).await;
    assert_eq!(mails.len(), 1);
    let ics = calendar_part(&mails[0]);
    assert!(
        ics.contains("METHOD:REQUEST") && ics.contains("Sync (room 4)"),
        "{ics}"
    );
    run.stop().await;
}
