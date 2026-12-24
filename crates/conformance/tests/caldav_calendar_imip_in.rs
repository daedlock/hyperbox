//! Invitations from mail on a CalDAV calendar (contract v16d) through the
//! engine. On a server without scheduling (the old Nextcloud layout) the engine applies a
//! guest's REPLY to the organizer's copy and the organizer's CANCEL to the guest's copy, and
//! the person's Yes writes the invitation to the calendar with the answer (No after it removes
//! it); a server that schedules (Fastmail) does this itself, and the engine writes nothing. A
//! sender that the receiving server does not vouch for changes nothing. A newer copy on the
//! server takes the message again; a cut after the write writes nothing twice and loses no
//! answer. CalDAV learns who schedules at its first calendar list (ADR 0006 v16c): a queued
//! message goes after a restart with no other write.
//!
//! The account's receiving server: the cases put the account on Google's
//! profile ([`google`]), which documents `mx.google.com`. On a profile that documents none
//! (Fastmail) the engine fails closed: no mail changes the calendar, also after a burst of
//! mails that name one server; a look-alike or lower Authentication-Results header vouches
//! for nobody. An
//! answer to a stranger's invitation that reuses the UID of another organizer's event never
//! touches that event; a guest's REPLY never changes the account's own guest copy.
use std::time::Duration;

use hyperbox_conformance::caldav_calendar::{CalDavFixture, USER};
use hyperbox_conformance::calendar_suite::Run;
use hyperbox_core::contract::calendar::Rsvp;
use hyperbox_core::contract::model::ProfileId;
use hyperbox_core::contract::store::Store;
use hyperbox_ical::PartStat;
use hyperbox_sync::{CalendarOutcome, Event, Invitation, InvitationOutcome};

const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;
const BOSS: &str = "boss@example.com";
const DALIA: &str = "dalia@example.com";

fn tomorrow() -> i64 {
    (jiff::Timestamp::now().as_millisecond() + DAY_MS) / HOUR_MS * HOUR_MS
}

fn utc(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .unwrap()
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string()
}

/// One VEVENT in a VCALENDAR, with a METHOD when `method` is set.
fn calendar(method: Option<&str>, start: i64, event: &str) -> String {
    let method = method
        .map(|m| format!("METHOD:{m}\r\n"))
        .unwrap_or_default();
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example.com//fake//EN\r\n{method}\
BEGIN:VEVENT\r\nDTSTART:{}\r\nDTEND:{}\r\n{event}END:VEVENT\r\nEND:VCALENDAR\r\n",
        utc(start),
        utc(start + HOUR_MS),
    )
}

/// The account's own event `org` on the server: Dalia has not answered yet.
fn organized(f: &CalDavFixture, start: i64, summary: &str) {
    organized_as(f, start, summary, "ORGANIZER");
}

/// [`organized`] with the ORGANIZER line `organizer` (its name and parameters).
fn organized_as(f: &CalDavFixture, start: i64, summary: &str, organizer: &str) {
    let ics = calendar(
        None,
        start,
        &format!(
            "UID:org\r\nDTSTAMP:20261118T090000Z\r\nSUMMARY:{summary}\r\nSEQUENCE:0\r\n\
{organizer}:mailto:{USER}\r\nATTENDEE;PARTSTAT=ACCEPTED:mailto:{USER}\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:{DALIA}\r\n"
        ),
    );
    f.personal(|c| c.put_at("org.ics", &ics, &utc(start), &utc(start + HOUR_MS)));
}

/// Dalia's REPLY to `org`.
fn reply(start: i64) -> String {
    calendar(
        Some("REPLY"),
        start,
        &format!(
            "UID:org\r\nDTSTAMP:20261119T090000Z\r\nSEQUENCE:0\r\nORGANIZER:mailto:{USER}\r\n\
ATTENDEE;PARTSTAT=ACCEPTED:mailto:{DALIA}\r\n"
        ),
    )
}

/// Boss's event `inv` on the server, which the account accepted on another device.
fn invited(f: &CalDavFixture, start: i64) {
    let ics = calendar(
        None,
        start,
        &format!(
            "UID:inv\r\nDTSTAMP:20261118T090000Z\r\nSUMMARY:Review\r\nSEQUENCE:0\r\n\
ORGANIZER:mailto:{BOSS}\r\nATTENDEE;PARTSTAT=ACCEPTED:mailto:{BOSS}\r\n\
ATTENDEE;PARTSTAT=ACCEPTED:mailto:{USER}\r\n"
        ),
    );
    f.personal(|c| c.put_at("inv.ics", &ics, &utc(start), &utc(start + HOUR_MS)));
}

fn cancel(start: i64) -> String {
    calendar(
        Some("CANCEL"),
        start,
        &format!(
            "UID:inv\r\nDTSTAMP:20261119T090000Z\r\nSEQUENCE:1\r\nSTATUS:CANCELLED\r\n\
ORGANIZER:mailto:{BOSS}\r\nATTENDEE:mailto:{USER}\r\n"
        ),
    )
}

/// Boss's invitation `new-inv`, which the server does not have.
fn request(start: i64) -> String {
    calendar(
        Some("REQUEST"),
        start,
        &format!(
            "UID:new-inv\r\nDTSTAMP:20261119T090000Z\r\nSUMMARY:Kickoff\r\nSEQUENCE:0\r\n\
ORGANIZER;CN=Boss:mailto:{BOSS}\r\nATTENDEE;PARTSTAT=ACCEPTED:mailto:{BOSS}\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:{USER}\r\n"
        ),
    )
}

/// The receiving server that Google's profile documents.
const SERVER: &str = "mx.google.com";

/// The account of `f` on Google's profile, whose receiving server is [`SERVER`].
fn google(f: CalDavFixture) -> CalDavFixture {
    f.with_profile(ProfileId::Google)
}

/// A mail from `from` with `ics` as its iMIP part. `vouched`: the receiving server's
/// Authentication-Results show DMARC pass for the From domain.
fn mail(id: &str, from: &str, vouched: bool, ics: &str) -> Vec<u8> {
    let domain = from.rsplit_once('@').unwrap().1;
    let result = if vouched { "pass" } else { "fail" };
    let results = format!("Authentication-Results: {SERVER}; dmarc={result} header.from={domain}");
    mail_with(id, from, &[&results], ics)
}

/// A mail from `from` with the header lines `results` on top and `ics` as its iMIP part.
fn mail_with(id: &str, from: &str, results: &[&str], ics: &str) -> Vec<u8> {
    let method = (ics.lines())
        .find_map(|l| l.strip_prefix("METHOD:"))
        .unwrap()
        .trim();
    let results: String = results.iter().map(|r| format!("{r}\r\n")).collect();
    format!(
        "{results}From: {from}\r\nTo: {USER}\r\nSubject: Calendar\r\n\
Message-ID: <{id}@example.com>\r\nMIME-Version: 1.0\r\n\
Content-Type: text/calendar; charset=UTF-8; method={method}\r\n\r\n{ics}"
    )
    .into_bytes()
}

/// The stored Message of the mail `remote`, once it is stored.
async fn stored(
    run: &Run<'_, CalDavFixture>,
    remote: &str,
) -> hyperbox_core::contract::model::MessageId {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let store = run.store();
            let threads = store
                .threads_for_remote(run.account, &[remote.to_owned()])
                .unwrap();
            let message = (threads.first())
                .map(|t| store.thread(*t).unwrap())
                .and_then(|m| m.into_iter().find(|(m, _)| m.remote_id == remote))
                .map(|(meta, _)| meta.id);
            if let Some(id) = message {
                return id;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the mail was not stored")
}

/// The invitation of the mail `remote`, once the engine took it.
async fn taken(run: &Run<'_, CalDavFixture>, remote: &str) -> Invitation {
    let id = stored(run, remote).await;
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(invitation) = run.engine().invitation(id).await.unwrap() {
                return invitation;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the mail was not taken")
}

/// The next `n` ends of queued calendar changes.
async fn outcomes(run: &mut Run<'_, CalDavFixture>, n: usize) -> Vec<CalendarOutcome> {
    let events = run.events();
    let mut ends = Vec::new();
    tokio::time::timeout(Duration::from_secs(60), async {
        while ends.len() < n {
            if let Event::CalendarAction { outcome, .. } = events.recv().await.unwrap() {
                ends.push(outcome);
            }
        }
    })
    .await
    .expect("the queued changes did not end");
    ends
}

fn is_sent(outcome: &CalendarOutcome) -> bool {
    matches!(outcome, CalendarOutcome::Sent { .. })
}

/// The PUT and DELETE requests the host got.
async fn writes(f: &CalDavFixture) -> Vec<String> {
    (f.fake.requests(f.host()).await.into_iter())
        .filter(|r| r.starts_with("PUT ") || r.starts_with("DELETE "))
        .collect()
}

/// The server's text and etag of the object `name`.
fn object(f: &CalDavFixture, name: &str) -> Option<(String, String)> {
    f.personal(|c| c.object(name))
}

/// The PARTSTAT of `email` in the server's object `name`.
fn partstat(f: &CalDavFixture, name: &str, email: &str) -> Option<PartStat> {
    let text = object(f, name)?.0;
    let parsed = hyperbox_ical::parse(text.as_bytes(), "UTC").unwrap();
    let master = parsed.objects.into_iter().next()?.master?;
    (master.attendees.into_iter())
        .find(|a| a.person.email.eq_ignore_ascii_case(email))
        .map(|a| a.status)
}

/// The mails the account sent, waiting until there are `n`.
async fn mailed(run: &Run<'_, CalDavFixture>, n: usize) -> Vec<String> {
    tokio::time::timeout(Duration::from_secs(60), async {
        while run.sent_mail().len() < n {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the mails did not leave the Outbox");
    (run.sent_mail().into_iter())
        .map(|raw| String::from_utf8_lossy(&raw).into_owned())
        .collect()
}

/// A guest's REPLY sets the guest's answer on the organizer's copy, without a mail: on a
/// server without scheduling the engine writes it once; a server that schedules gets no write.
#[tokio::test]
async fn a_reply_updates_the_organizers_copy_only_without_server_scheduling() {
    for (layout, f) in [
        (
            "nextcloud",
            google(CalDavFixture::nextcloud().await.writing()),
        ),
        (
            "fastmail",
            google(CalDavFixture::fastmail().await.writing()),
        ),
    ] {
        let start = tomorrow();
        organized(&f, start, "Planning");
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        run.deliver("m1", mail("reply-1", DALIA, true, &reply(start)));
        let invitation = taken(&run, "m1").await;
        assert_eq!(invitation.outcome, InvitationOutcome::Answer, "{layout}");
        let ends = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{layout}: {ends:?}");
        let expected = match layout {
            "nextcloud" => (1, PartStat::Accepted),
            _ => (0, PartStat::NeedsAction),
        };
        let written = writes(&f).await;
        assert_eq!(written.len(), expected.0, "{layout}: {written:?}");
        assert_eq!(partstat(&f, "org.ics", DALIA), Some(expected.1), "{layout}");
        assert_eq!(
            partstat(&f, "org.ics", USER),
            Some(PartStat::Accepted),
            "{layout}"
        );
        assert!(
            run.sent_mail().is_empty(),
            "{layout}: a REPLY sends no mail"
        );
        run.stop().await;
    }
}

/// The mail comes as its headers, and its body later: the answer is on the calendar at once, not with
/// the next timed refresh.
#[tokio::test]
async fn a_reply_that_the_engine_downloads_updates_the_copy_at_once() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    organized(&f, start, "Planning");
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.deliver_headers("m1", mail("reply-1", DALIA, true, &reply(start)));
    let ends = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert_eq!(partstat(&f, "org.ics", DALIA), Some(PartStat::Accepted));
    run.stop().await;
}

/// The mail is here before the calendar has the event: another computer made it, and power-saver
/// holds the refresh, also over a restart. The refresh that brings the event brings the answer, and
/// the cancellation takes the event away.
#[tokio::test]
async fn a_mail_that_comes_before_its_event_changes_it_after_the_refresh() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.engine().set_power_saver(true);
    organized(&f, start, "Planning");
    invited(&f, start);
    run.deliver_all(vec![
        ("m1".into(), mail("reply-1", DALIA, true, &reply(start))),
        ("m2".into(), mail("cancel-1", BOSS, true, &cancel(start))),
    ]);
    for mail in ["m1", "m2"] {
        taken(&run, mail).await;
    }
    assert!(!run.queued() && writes(&f).await.is_empty());
    run.stop().await;

    run.open().await;
    let ends = outcomes(&mut run, 2).await;
    assert!(ends.iter().all(is_sent), "{ends:?}");
    assert_eq!(partstat(&f, "org.ics", DALIA), Some(PartStat::Accepted));
    assert_eq!(object(&f, "inv.ics"), None);
    run.refresh().await;
    assert_eq!(writes(&f).await.len(), 2, "each mail is written once");
    run.stop().await;
}

/// Another calendar of the account does not answer. The refresh brought the event all the same, so
/// the answer that waited for it goes.
#[tokio::test]
async fn a_mail_that_waits_for_its_event_does_not_wait_for_another_calendar() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.engine().set_power_saver(true);
    organized(&f, start, "Planning");
    run.deliver("m1", mail("reply-1", DALIA, true, &reply(start)));
    taken(&run, "m1").await;
    run.stop().await;

    f.fake.edit("cloud.example.com", "shared/", |c| {
        c.fail = Some((0, usize::MAX))
    });
    run.open().await;
    let ends = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert_eq!(partstat(&f, "org.ics", DALIA), Some(PartStat::Accepted));
    run.stop().await;
}

/// The organizer's copy names a delegate (SENT-BY). The engine leaves it out for the check
/// only: the written copy with the guest's answer keeps it.
#[tokio::test]
async fn a_reply_keeps_the_organizers_sent_by() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    organized_as(
        &f,
        start,
        "Planning",
        "ORGANIZER;SENT-BY=\"mailto:assistant@example.com\"",
    );
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.deliver("m1", mail("reply-1", DALIA, true, &reply(start)));
    taken(&run, "m1").await;
    let ends = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert_eq!(writes(&f).await.len(), 1);
    assert_eq!(partstat(&f, "org.ics", DALIA), Some(PartStat::Accepted));
    let text = object(&f, "org.ics").unwrap().0.replace("\r\n ", "");
    assert!(
        text.contains("SENT-BY=\"mailto:assistant@example.com\"")
            || text.contains("SENT-BY=mailto:assistant@example.com"),
        "{text}"
    );
    run.stop().await;
}

/// A REPLY that came while the server did not answer who schedules waits in the queue. After
/// a restart, the first calendar list teaches it, and the REPLY is written with no other
/// write of the session.
#[tokio::test]
async fn after_a_restart_the_first_list_lets_a_queued_reply_go() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    organized(&f, start, "Planning");
    f.state().options_refused = true;
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.deliver("m1", mail("reply-1", DALIA, true, &reply(start)));
    taken(&run, "m1").await;
    run.engine().send_calendar_actions(run.account);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(run.queued(), "not known: the REPLY waits");
    assert!(writes(&f).await.is_empty());
    run.stop().await;

    f.state().options_refused = false;
    run.open().await;
    let ends = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    let written = writes(&f).await;
    assert_eq!(written.len(), 1, "the REPLY only: {written:?}");
    assert_eq!(partstat(&f, "org.ics", DALIA), Some(PartStat::Accepted));
    assert!(run.sent_mail().is_empty(), "a REPLY sends no mail");
    run.stop().await;
}

/// The organizer's CANCEL removes the guest's copy from the calendar, and the week after the
/// refresh that the drain asks for.
#[tokio::test]
async fn a_cancel_from_the_organizer_removes_the_copy() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    invited(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    assert!(run.rows().iter().any(|r| r.uid == "inv"));
    run.deliver("m1", mail("cancel-1", BOSS, true, &cancel(start)));
    taken(&run, "m1").await;
    let ends = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert_eq!(object(&f, "inv.ics"), None);
    let written = writes(&f).await;
    assert_eq!(written.len(), 1, "{written:?}");
    assert!(written[0].starts_with("DELETE "), "{written:?}");
    // The drain asks for the refresh: the week loses the event without a person's refresh.
    run.refreshed().await;
    assert!(!run.rows().iter().any(|r| r.uid == "inv"));
    run.stop().await;
}

/// A REPLY and a CANCEL whose sender the receiving server does not vouch for (DMARC fail)
/// queue nothing and change nothing.
#[tokio::test]
async fn a_forged_sender_changes_nothing() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    organized(&f, start, "Planning");
    invited(&f, start + DAY_MS);
    let before = (object(&f, "org.ics"), object(&f, "inv.ics"));
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.deliver("m1", mail("reply-1", DALIA, false, &reply(start)));
    taken(&run, "m1").await;
    run.deliver("m2", mail("cancel-1", BOSS, false, &cancel(start + DAY_MS)));
    taken(&run, "m2").await;
    assert!(!run.queued(), "nothing is queued");
    run.engine().send_calendar_actions(run.account);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(writes(&f).await.is_empty());
    assert_eq!((object(&f, "org.ics"), object(&f, "inv.ics")), before);
    run.stop().await;
}

/// The person's Yes to an invitation from mail writes it to the calendar with the answer and
/// sends one REPLY, also when the app asks twice; No after it removes it and sends a REPLY.
#[tokio::test]
async fn yes_writes_the_invitation_and_no_after_it_removes_it() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.deliver("m1", mail("request-1", BOSS, true, &request(start)));
    let invitation = taken(&run, "m1").await;
    assert_eq!(invitation.outcome, InvitationOutcome::Taken);
    let id = invitation.id.unwrap();
    assert_eq!(
        object(&f, "new-inv.ics"),
        None,
        "a REQUEST alone writes nothing"
    );
    for _ in 0..2 {
        (run.engine())
            .answer_invitation(run.account, id, Rsvp::Yes, "yes-1".into())
            .await
            .unwrap();
    }
    let ends = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert_eq!(partstat(&f, "new-inv.ics", USER), Some(PartStat::Accepted));
    assert_eq!(partstat(&f, "new-inv.ics", BOSS), Some(PartStat::Accepted));
    let mails = mailed(&run, 1).await;
    assert_eq!(mails.len(), 1, "one REPLY");
    assert!(mails[0].contains("Accepted: Kickoff"), "{}", mails[0]);
    run.refresh().await;
    assert!(run.rows().iter().any(|r| r.uid == "new-inv"));

    (run.engine())
        .answer_invitation(run.account, id, Rsvp::No, "no-1".into())
        .await
        .unwrap();
    let ends = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert_eq!(object(&f, "new-inv.ics"), None);
    let mails = mailed(&run, 2).await;
    assert_eq!(mails.len(), 2);
    assert!(mails[1].contains("Declined: Kickoff"), "{}", mails[1]);
    run.refresh().await;
    assert!(!run.rows().iter().any(|r| r.uid == "new-inv"));
    run.stop().await;
}

/// Another device changed the organizer's copy after the engine read it: the write meets the
/// newer copy (412), and the REPLY goes on that copy; the other device's change stays.
#[tokio::test]
async fn a_newer_copy_takes_the_reply_and_keeps_its_change() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    organized(&f, start, "Planning");
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    organized(&f, start, "Planning (room 4)");
    run.deliver("m1", mail("reply-1", DALIA, true, &reply(start)));
    taken(&run, "m1").await;
    let ends = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    let written = writes(&f).await;
    assert_eq!(written.len(), 2, "one refused, one stored: {written:?}");
    let text = object(&f, "org.ics").unwrap().0;
    assert!(text.contains("SUMMARY:Planning (room 4)"), "{text}");
    assert_eq!(partstat(&f, "org.ics", DALIA), Some(PartStat::Accepted));
    run.stop().await;
}

/// The app stops after the server stored the Yes and before the engine saved the end: after
/// the restart the event is not written again, the answer stays, and the REPLY goes once.
#[tokio::test]
async fn a_yes_cut_after_the_write_is_written_once_and_keeps_its_answer() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.deliver("m1", mail("request-1", BOSS, true, &request(start)));
    let id = taken(&run, "m1").await.id.unwrap();
    f.fake.cut_after_status(f.host(), "new-inv.ics").await;
    (run.engine())
        .answer_invitation(run.account, id, Rsvp::Yes, "yes-1".into())
        .await
        .unwrap();
    let stored = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(stored) = object(&f, "new-inv.ics") {
                return stored;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the server did not store the Yes");
    run.stop().await;
    assert!(run.queued(), "the end was not saved");

    run.open().await;
    let ends = outcomes(&mut run, 1).await;
    assert!(ends.iter().all(is_sent), "{ends:?}");
    assert!(!run.queued());
    assert_eq!(object(&f, "new-inv.ics"), Some(stored), "not written again");
    assert_eq!(partstat(&f, "new-inv.ics", USER), Some(PartStat::Accepted));
    let mails = mailed(&run, 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(run.sent_mail().len(), 1, "one REPLY: {mails:?}");
    run.stop().await;
}

/// An invitation that the calendar holds already (the server put it there) is answered there
/// (`Change::Answer`): the server's copy takes the answer, and one REPLY goes.
#[tokio::test]
async fn an_invitation_the_calendar_holds_is_answered_there() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    let held = calendar(
        None,
        start,
        &format!(
            "UID:new-inv\r\nDTSTAMP:20261119T090000Z\r\nSUMMARY:Kickoff\r\nSEQUENCE:0\r\n\
ORGANIZER;CN=Boss:mailto:{BOSS}\r\nATTENDEE;PARTSTAT=ACCEPTED:mailto:{BOSS}\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:{USER}\r\n"
        ),
    );
    f.personal(|c| c.put_at("held.ics", &held, &utc(start), &utc(start + HOUR_MS)));
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.deliver("m1", mail("request-1", BOSS, true, &request(start)));
    let id = taken(&run, "m1").await.id.unwrap();
    (run.engine())
        .answer_invitation(run.account, id, Rsvp::Yes, "yes-1".into())
        .await
        .unwrap();
    let ends = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert_eq!(partstat(&f, "held.ics", USER), Some(PartStat::Accepted));
    assert_eq!(object(&f, "new-inv.ics"), None, "no second copy");
    let mails = mailed(&run, 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(run.sent_mail().len(), 1, "one REPLY: {mails:?}");
    assert!(mails[0].contains("Accepted: Kickoff"), "{}", mails[0]);
    run.stop().await;
}

/// The sender writes a header with a look-alike authserv-id under the
/// receiving server's own result (DMARC fail). The organizer's CANCEL that it carries
/// changes nothing.
#[tokio::test]
async fn a_look_alike_authserv_id_changes_nothing() {
    for spoof in ["mx.google.com.attacker.example", "spoof.google.com"] {
        let f = google(CalDavFixture::nextcloud().await.writing());
        let start = tomorrow();
        invited(&f, start);
        let before = object(&f, "inv.ics");
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        let results = [
            format!("Authentication-Results: {SERVER}; dmarc=fail header.from=example.com"),
            format!("Authentication-Results: {spoof}; dmarc=pass header.from=example.com"),
        ];
        let results: Vec<&str> = results.iter().map(String::as_str).collect();
        run.deliver("m1", mail_with("cancel-1", BOSS, &results, &cancel(start)));
        let invitation = taken(&run, "m1").await;
        assert_ne!(invitation.outcome, InvitationOutcome::Cancelled, "{spoof}");
        assert!(!run.queued(), "{spoof}: nothing is queued");
        run.engine().send_calendar_actions(run.account);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(writes(&f).await.is_empty(), "{spoof}");
        assert_eq!(object(&f, "inv.ics"), before, "{spoof}");
        run.stop().await;
    }
}

/// A lower header with the server's exact id under the server's own
/// result (DMARC fail) is the sender's: it changes nothing.
#[tokio::test]
async fn a_lower_header_with_the_exact_id_changes_nothing() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    invited(&f, start);
    let before = object(&f, "inv.ics");
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let results = [
        "Authentication-Results: mx.google.com; dmarc=fail header.from=example.com",
        "Authentication-Results: mx.google.com; dmarc=pass header.from=example.com",
    ];
    run.deliver("m1", mail_with("cancel-1", BOSS, &results, &cancel(start)));
    taken(&run, "m1").await;
    assert!(!run.queued(), "nothing is queued");
    run.engine().send_calendar_actions(run.account);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(writes(&f).await.is_empty());
    assert_eq!(object(&f, "inv.ics"), before);
    run.stop().await;
}

/// A profile that documents no receiving server (Fastmail) and a mail
/// server that writes no Authentication-Results. The organizer's CANCEL with a header that
/// says DMARC pass changes nothing. The invitation still shows, not verified.
#[tokio::test]
async fn a_server_without_results_changes_nothing() {
    let f = CalDavFixture::nextcloud().await.writing();
    let start = tomorrow();
    invited(&f, start);
    let before = object(&f, "inv.ics");
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let plain = (0..20)
        .map(|n| {
            let raw = format!(
                "From: p{n}@d{}.example.org\r\nTo: {USER}\r\nSubject: Hello\r\n\
Message-ID: <plain-{n}@example.com>\r\n\r\nHello\r\n",
                n % 5
            );
            (format!("plain-{n}"), raw.into_bytes())
        })
        .collect();
    run.deliver_all(plain);
    stored(&run, "plain-19").await;
    run.deliver("m1", mail("cancel-1", BOSS, true, &cancel(start)));
    let invitation = taken(&run, "m1").await;
    assert!(!invitation.verified);
    assert!(!run.queued(), "nothing is queued");
    run.engine().send_calendar_actions(run.account);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(writes(&f).await.is_empty());
    assert_eq!(object(&f, "inv.ics"), before);
    run.stop().await;
}

/// On a profile that documents no receiving server, a burst of 20
/// mails from 5 domains that all name the attacker's server with DMARC pass teaches nothing.
/// The forged CANCEL of Boss's event after it shows unverified, and the calendar keeps the
/// event.
#[tokio::test]
async fn a_burst_of_mails_teaches_no_server() {
    let f = CalDavFixture::nextcloud().await.writing();
    let start = tomorrow();
    invited(&f, start);
    let before = object(&f, "inv.ics");
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let attacker = "mx.attacker.example";
    let burst = (0..20)
        .map(|n| {
            let domain = format!("spam{}.attacker.example", n % 5);
            let raw = format!(
                "Authentication-Results: {attacker}; dmarc=pass header.from={domain}\r\n\
From: x{n}@{domain}\r\nTo: {USER}\r\nSubject: Hello\r\n\
Message-ID: <burst-{n}@example.com>\r\n\r\nHello\r\n"
            );
            (format!("burst-{n}"), raw.into_bytes())
        })
        .collect();
    run.deliver_all(burst);
    stored(&run, "burst-19").await;
    let results = format!("Authentication-Results: {attacker}; dmarc=pass header.from=example.com");
    run.deliver(
        "m1",
        mail_with("cancel-1", BOSS, &[&results], &cancel(start)),
    );
    let invitation = taken(&run, "m1").await;
    assert!(!invitation.verified, "the person acts on it");
    assert!(!run.queued(), "nothing is queued");
    run.engine().send_calendar_actions(run.account);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(writes(&f).await.is_empty());
    assert_eq!(object(&f, "inv.ics"), before);
    run.stop().await;
}

/// A vouched stranger sends a REQUEST with the UID of Boss's event. The
/// person answers it No, then Yes: Boss's event does not change, and no mail goes to Boss;
/// the answers go to the stranger.
#[tokio::test]
async fn an_answer_to_a_strangers_reused_uid_never_touches_the_real_event() {
    const EVIL: &str = "evil@evil.example";
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    invited(&f, start);
    let before = object(&f, "inv.ics");
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let stranger = calendar(
        Some("REQUEST"),
        start,
        &format!(
            "UID:inv\r\nDTSTAMP:20261119T090000Z\r\nSUMMARY:Free money\r\nSEQUENCE:0\r\n\
ORGANIZER:mailto:{EVIL}\r\nATTENDEE;PARTSTAT=ACCEPTED:mailto:{EVIL}\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:{USER}\r\n"
        ),
    );
    run.deliver("m1", mail("request-1", EVIL, true, &stranger));
    let invitation = taken(&run, "m1").await;
    assert_eq!(invitation.outcome, InvitationOutcome::Taken);
    let id = invitation.id.unwrap();
    for (n, answer) in [(1, Rsvp::No), (2, Rsvp::Yes)] {
        (run.engine())
            .answer_invitation(run.account, id, answer, format!("answer-{n}"))
            .await
            .unwrap();
        let mails = mailed(&run, n).await;
        assert!(mails[n - 1].contains("Free money"), "{}", mails[n - 1]);
    }
    run.engine().send_calendar_actions(run.account);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!run.queued());
    assert!(writes(&f).await.is_empty());
    assert_eq!(object(&f, "inv.ics"), before, "Boss's event is unchanged");
    let mails = run.sent_mail();
    assert_eq!(mails.len(), 2);
    for raw in mails {
        let text = String::from_utf8_lossy(&raw).into_owned();
        let to = (text.lines()).find(|l| l.to_ascii_lowercase().starts_with("to:"));
        assert!(
            to.is_some_and(|to| to.contains(EVIL) && !to.contains(BOSS)),
            "{text}"
        );
    }
    run.stop().await;
}

/// A guest's REPLY changes only a copy that the account organizes:
/// Boss answers for himself on the account's guest copy of his event, and nothing changes.
#[tokio::test]
async fn a_reply_never_changes_the_accounts_guest_copy() {
    let f = google(CalDavFixture::nextcloud().await.writing());
    let start = tomorrow();
    invited(&f, start);
    let before = object(&f, "inv.ics");
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let declined = calendar(
        Some("REPLY"),
        start,
        &format!(
            "UID:inv\r\nDTSTAMP:20261119T090000Z\r\nSEQUENCE:0\r\nORGANIZER:mailto:{BOSS}\r\n\
ATTENDEE;PARTSTAT=DECLINED:mailto:{BOSS}\r\n"
        ),
    );
    run.deliver("m1", mail("reply-1", BOSS, true, &declined));
    taken(&run, "m1").await;
    run.engine().send_calendar_actions(run.account);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!run.queued());
    assert!(writes(&f).await.is_empty());
    assert_eq!(object(&f, "inv.ics"), before);
    assert_eq!(partstat(&f, "inv.ics", BOSS), Some(PartStat::Accepted));
    run.stop().await;
}

/// A Yes to an invitation from mail says which calendar holds the copy
/// only when the calendar took it: a server that schedules itself (Fastmail) writes nothing,
/// and the invitation names no calendar after the send.
#[tokio::test]
async fn a_yes_names_the_calendar_only_when_it_took_the_copy() {
    for (layout, f) in [
        (
            "nextcloud",
            google(CalDavFixture::nextcloud().await.writing()),
        ),
        (
            "fastmail",
            google(CalDavFixture::fastmail().await.writing()),
        ),
    ] {
        let start = tomorrow();
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        run.deliver("m1", mail("request-1", BOSS, true, &request(start)));
        let id = taken(&run, "m1").await.id.unwrap();
        (run.engine())
            .answer_invitation(run.account, id, Rsvp::Yes, "yes-1".into())
            .await
            .unwrap();
        let ends = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{layout}: {ends:?}");
        let written = object(&f, "new-inv.ics").is_some();
        let calendar = taken(&run, "m1").await.calendar;
        assert_eq!(calendar.is_some(), written, "{layout}: {calendar:?}");
        assert_eq!(written, layout == "nextcloud", "{layout}");
        run.stop().await;
    }
}
