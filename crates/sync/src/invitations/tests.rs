use super::answer::reply;
use super::*;
use hyperbox_core::contract::calendar::{NextAction, Rsvp};
use hyperbox_core::contract::model::ProfileId;

const A: AccountId = AccountId(1);
const OWN: &str = "omar@example.org";
/// 22 November 2026, 16:00 UTC: after every fixture's DTSTAMP.
const NOW: i64 = 1_795_363_200_000;
const DAY: i64 = 86_400_000;

const GOOGLE: &[u8] = include_bytes!("../../tests/fixtures/imip/google-request.eml");
const GOOGLE_CANCEL: &[u8] = include_bytes!("../../tests/fixtures/imip/google-cancel.eml");
const OUTLOOK: &[u8] = include_bytes!("../../tests/fixtures/imip/outlook-request.eml");
const OUTLOOK_REPLY: &[u8] = include_bytes!("../../tests/fixtures/imip/outlook-reply.eml");
const FASTMAIL: &[u8] = include_bytes!("../../tests/fixtures/imip/fastmail-request.eml");
const APPLE: &[u8] = include_bytes!("../../tests/fixtures/imip/apple-request.eml");
const APPLE_CANCEL: &[u8] = include_bytes!("../../tests/fixtures/imip/apple-cancel.eml");

fn open() -> (tempfile::TempDir, Queue) {
    let dir = tempfile::tempdir().unwrap();
    let queue = Queue::open(&dir.path().join("queue")).unwrap();
    (dir, queue)
}

fn mail(raw: &[u8]) -> Mail {
    let (meta, _) = hyperbox_mime::parse(raw, A, "r1", None).unwrap();
    Mail::of(raw, meta.message_id.as_deref(), &meta.from.email, "r1").unwrap()
}

/// The receiving servers of the fixtures and of [`crafted`]. Outlook's results name none.
const SERVERS: [&str; 4] = [
    "mx.google.com",
    "mx4.messagingengine.com",
    "dmarc.icloud.com",
    "mx.example.org",
];

/// The receiving server of the account that got `raw`: the id of its topmost
/// Authentication-Results header, else a server that vouches for the sender.
fn server(raw: &[u8], mail: &Mail) -> Option<&'static str> {
    let text = String::from_utf8_lossy(raw);
    let top = (text.lines()).find_map(|l| l.strip_prefix("Authentication-Results:"));
    let named = |id: &&str| top.is_some_and(|t| t.trim_start().starts_with(&format!("{id};")));
    (SERVERS.into_iter()).find(|id| named(id) || mail.auth.vouched(id).is_some())
}

/// What `raw` did, read back as the reader reads it.
fn take(queue: &mut Queue, raw: &[u8], now: i64) -> Invitation {
    let mail = mail(raw);
    let trusted = server(raw, &mail);
    assert!(queue.take_invitation(A, OWN, &mail, trusted, now).unwrap());
    queue.invitation(A, &mail.key).unwrap().unwrap()
}

/// The same mail under a new Message-ID: a replay, or a copy the organizer sent again.
fn again(raw: &[u8], id: &str) -> Vec<u8> {
    let text = String::from_utf8_lossy(raw);
    let lines: Vec<String> = (text.split("\r\n"))
        .map(
            |l| match l.to_ascii_lowercase().starts_with("message-id:") {
                true => format!("Message-ID: <{id}@example.com>"),
                false => l.to_owned(),
            },
        )
        .collect();
    lines.join("\r\n").into_bytes()
}

/// A single-part iMIP mail from `from`; `vouched`: the receiving server says DMARC pass.
fn crafted(from: &str, vouched: bool, id: &str, method: &str, event: &str) -> Vec<u8> {
    let domain = from.rsplit_once('@').unwrap().1;
    let result = if vouched { "pass" } else { "fail" };
    format!(
        "Authentication-Results: mx.example.org; dmarc={result} header.from={domain}\r\n\
         From: {from}\r\nTo: {OWN}\r\nSubject: Plan\r\nMessage-ID: <{id}@example.com>\r\n\
         MIME-Version: 1.0\r\nContent-Type: text/calendar; method={method}\r\n\r\n\
         BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nMETHOD:{method}\r\n\
         BEGIN:VEVENT\r\nUID:plan@example.com\r\nDTSTART:20261210T090000Z\r\n\
         DTEND:20261210T100000Z\r\nSUMMARY:Plan\r\n{event}END:VEVENT\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

fn event(sequence: u32, organizer: &str, attendees: &[&str]) -> String {
    let mut text = format!(
        "DTSTAMP:2026112{}T000000Z\r\nSEQUENCE:{sequence}\r\nORGANIZER{organizer}\r\n",
        sequence.min(9)
    );
    for who in attendees {
        text.push_str(&format!("ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:{who}\r\n"));
    }
    text
}

fn own_answer(invitation: &Invitation) -> PartStat {
    let copy = invitation.copy.as_ref().unwrap();
    let events = copy.master.iter().chain(&copy.overrides);
    let mine = events
        .flat_map(|e| &e.attendees)
        .find(|a| a.person.email == OWN);
    mine.unwrap().status
}

/// While the receiving server is unknown, the From address names the sender of the copy
/// for the reader, and the invitation says it is not verified.
#[test]
fn an_unknown_server_shows_the_invitation_unverified() {
    let (_dir, mut queue) = open();
    let google = mail(GOOGLE);
    assert!(queue.take_invitation(A, OWN, &google, None, NOW).unwrap());
    let taken = queue.invitation(A, &google.key).unwrap().unwrap();
    assert_eq!(taken.outcome, Outcome::Taken);
    assert!(!taken.verified);
    assert!(taken.id.is_some());
    let apple = mail(APPLE);
    assert!((queue.take_invitation(A, OWN, &apple, Some("dmarc.icloud.com"), NOW)).unwrap());
    assert!(queue.invitation(A, &apple.key).unwrap().unwrap().verified);
}

#[test]
fn each_provider_invitation_becomes_a_copy() {
    let (_dir, mut queue) = open();
    for (raw, title) in [
        (GOOGLE, "Design review"),
        (OUTLOOK, "Budget sync"),
        (FASTMAIL, "Team standup"),
        (APPLE, "Lunch"),
    ] {
        let taken = take(&mut queue, raw, NOW);
        assert_eq!(taken.outcome, Outcome::Taken, "{title}");
        assert_eq!(taken.method, Method::Request);
        let copy = taken.copy.as_ref().unwrap();
        assert_eq!(copy.master.as_ref().unwrap().title, title);
        assert_eq!(own_answer(&taken), PartStat::NeedsAction);
        assert!(taken.id.is_some());
        assert!(!taken.organizer_changed);
        assert_eq!(taken.sent_by, None);
    }
    // The organizer's alarm never comes in.
    let google = queue.invitation(A, &mail(GOOGLE).key).unwrap().unwrap();
    let text = google.copy.unwrap().to_ics().unwrap();
    assert!(!text.contains("VALARM"), "{text}");
}

#[test]
fn a_mail_is_taken_once_and_the_accounts_own_mail_never() {
    let (_dir, mut queue) = open();
    let google = mail(GOOGLE);
    let trusted = server(GOOGLE, &google);
    assert!(
        queue
            .take_invitation(A, OWN, &google, trusted, NOW)
            .unwrap()
    );
    assert!(
        !queue
            .take_invitation(A, OWN, &google, trusted, NOW)
            .unwrap()
    );
    let mine = crafted(
        OWN,
        true,
        "own",
        "REQUEST",
        &event(0, ":mailto:omar@example.org", &["lina@example.com"]),
    );
    let mine = mail(&mine);
    assert!(!queue.take_invitation(A, OWN, &mine, trusted, NOW).unwrap());
    assert_eq!(queue.invitation(A, &mine.key).unwrap(), None);
}

/// A replayed or late REQUEST after the CANCEL is older, not a first REQUEST. The
/// tombstone goes after 90 days.
#[test]
fn a_replayed_request_after_a_cancel_is_older() {
    let (_dir, mut queue) = open();
    let first = take(&mut queue, APPLE, NOW);
    let cancelled = take(&mut queue, APPLE_CANCEL, NOW);
    assert_eq!(cancelled.outcome, Outcome::Cancelled);
    assert_eq!(cancelled.copy, None);
    assert_eq!(cancelled.id, first.id);
    let replay = take(&mut queue, &again(APPLE, "replay"), NOW);
    assert_eq!(replay.outcome, Outcome::Older);
    assert_eq!(replay.copy, None);
    let late = take(&mut queue, &again(APPLE, "late"), NOW + 91 * DAY);
    assert_eq!(late.outcome, Outcome::Taken);
}

/// A full sync reads the newest mail first: the CANCEL comes before its REQUEST.
#[test]
fn a_cancel_read_before_its_request_keeps_the_request_out() {
    let (_dir, mut queue) = open();
    let cancelled = take(&mut queue, GOOGLE_CANCEL, NOW);
    assert_eq!(cancelled.outcome, Outcome::Cancelled);
    let request = take(&mut queue, GOOGLE, NOW);
    assert_eq!(request.outcome, Outcome::Older);
    assert_eq!(request.copy, None);
}

#[test]
fn a_sender_the_server_does_not_vouch_for_changes_nothing() {
    let (_dir, mut queue) = open();
    let lina = ":mailto:lina@example.com";
    let unvouched = crafted(
        "lina@example.com",
        false,
        "u1",
        "REQUEST",
        &event(0, lina, &[OWN]),
    );
    let taken = take(&mut queue, &unvouched, NOW);
    assert_eq!(taken.outcome, Outcome::NotVouched);
    assert_eq!((taken.id, taken.copy), (None, None));
    // The ORGANIZER text names Lina, but the server vouches for Mallory.
    let claimed = crafted(
        "mallory@evil.example",
        true,
        "u2",
        "REQUEST",
        &event(0, lina, &[OWN]),
    );
    assert_eq!(take(&mut queue, &claimed, NOW).outcome, Outcome::NotVouched);
}

/// A stranger's REQUEST with the UID of the real organizer's event gets its own row, and
/// a stranger cannot change or cancel the real one.
#[test]
fn a_stranger_with_the_same_uid_never_touches_the_real_event() {
    let (_dir, mut queue) = open();
    let lina = ":mailto:lina@example.com";
    let real = take(
        &mut queue,
        &crafted(
            "lina@example.com",
            true,
            "r1",
            "REQUEST",
            &event(1, lina, &[OWN]),
        ),
        NOW,
    );
    assert_eq!(real.outcome, Outcome::Taken);
    let mallory = ":mailto:mallory@evil.example";
    let own_row = take(
        &mut queue,
        &crafted(
            "mallory@evil.example",
            true,
            "s1",
            "REQUEST",
            &event(5, mallory, &[OWN]),
        ),
        NOW,
    );
    assert_eq!(own_row.outcome, Outcome::Taken);
    assert_ne!(own_row.id, real.id);
    let cancel = crafted(
        "mallory@evil.example",
        true,
        "s2",
        "CANCEL",
        &event(9, lina, &[OWN]),
    );
    assert_eq!(take(&mut queue, &cancel, NOW).outcome, Outcome::NotVouched);
    let still = queue
        .invitation(
            A,
            &mail(&crafted("lina@example.com", true, "r1", "REQUEST", "")).key,
        )
        .unwrap()
        .unwrap();
    assert_eq!(still.copy.unwrap().master.unwrap().sequence, 1);
}

/// RFC 5546 6.1.3: the organizer names a new one. The copy moves to the new organizer's
/// key, and that organizer's later messages find it.
#[test]
fn a_new_organizer_takes_the_copy_and_the_reader_is_told() {
    let (_dir, mut queue) = open();
    let lina = ":mailto:lina@example.com";
    let dalia = ":mailto:dalia@example.net";
    let first = take(
        &mut queue,
        &crafted(
            "lina@example.com",
            true,
            "o1",
            "REQUEST",
            &event(0, lina, &[OWN]),
        ),
        NOW,
    );
    let moved = take(
        &mut queue,
        &crafted(
            "lina@example.com",
            true,
            "o2",
            "REQUEST",
            &event(1, dalia, &[OWN]),
        ),
        NOW,
    );
    assert_eq!(moved.outcome, Outcome::Taken);
    assert!(moved.organizer_changed);
    assert_eq!(moved.id, first.id);
    let next = take(
        &mut queue,
        &crafted(
            "dalia@example.net",
            true,
            "o3",
            "REQUEST",
            &event(2, dalia, &[OWN]),
        ),
        NOW,
    );
    assert_eq!(next.outcome, Outcome::Taken);
    assert_eq!(next.id, first.id);
    assert!(!next.organizer_changed);
    let old = take(
        &mut queue,
        &crafted(
            "lina@example.com",
            true,
            "o4",
            "CANCEL",
            &event(3, lina, &[OWN]),
        ),
        NOW,
    );
    assert_eq!(old.outcome, Outcome::NotVouched);
}

/// Only the delegate of the first accepted message may send for the organizer: a SENT-BY
/// that the organizer's later message names adds no trust.
#[test]
fn only_the_delegate_of_the_first_message_is_trusted() {
    let (_dir, mut queue) = open();
    let by = |who: &str| format!(";SENT-BY=\"mailto:{who}\":mailto:lina@example.com");
    let first = take(
        &mut queue,
        &crafted(
            "pa@example.com",
            true,
            "d1",
            "REQUEST",
            &event(0, &by("pa@example.com"), &[OWN]),
        ),
        NOW,
    );
    assert_eq!(first.outcome, Outcome::Taken);
    assert_eq!(first.sent_by.as_deref(), Some("pa@example.com"));
    let named = take(
        &mut queue,
        &crafted(
            "lina@example.com",
            true,
            "d2",
            "REQUEST",
            &event(1, &by("eve@example.com"), &[OWN]),
        ),
        NOW,
    );
    assert_eq!(named.outcome, Outcome::Taken);
    assert_eq!(named.sent_by, None);
    let eve = take(
        &mut queue,
        &crafted(
            "eve@example.com",
            true,
            "d3",
            "REQUEST",
            &event(2, &by("eve@example.com"), &[OWN]),
        ),
        NOW,
    );
    assert_eq!(eve.outcome, Outcome::NotVouched);
    let pa = take(
        &mut queue,
        &crafted(
            "pa@example.com",
            true,
            "d4",
            "REQUEST",
            &event(3, &by("pa@example.com"), &[OWN]),
        ),
        NOW,
    );
    assert_eq!(pa.outcome, Outcome::Taken);
    assert_eq!(pa.sent_by.as_deref(), Some("pa@example.com"));
    // A copy that the organizer brought itself trusts no delegate it named.
    let (_dir, mut queue) = open();
    take(
        &mut queue,
        &crafted(
            "lina@example.com",
            true,
            "e1",
            "REQUEST",
            &event(0, &by("pa@example.com"), &[OWN]),
        ),
        NOW,
    );
    let pa = take(
        &mut queue,
        &crafted(
            "pa@example.com",
            true,
            "e2",
            "REQUEST",
            &event(1, &by("pa@example.com"), &[OWN]),
        ),
        NOW,
    );
    assert_eq!(pa.outcome, Outcome::NotVouched);
}

/// The organizer removed the account: for it, the REQUEST is a cancellation, and a replay
/// of the old REQUEST is older.
#[test]
fn an_update_without_the_account_cancels_it_for_the_account() {
    let (_dir, mut queue) = open();
    let lina = ":mailto:lina@example.com";
    take(
        &mut queue,
        &crafted(
            "lina@example.com",
            true,
            "x1",
            "REQUEST",
            &event(0, lina, &[OWN, "kim@example.com"]),
        ),
        NOW,
    );
    let removed = take(
        &mut queue,
        &crafted(
            "lina@example.com",
            true,
            "x2",
            "REQUEST",
            &event(1, lina, &["kim@example.com"]),
        ),
        NOW,
    );
    assert_eq!(removed.outcome, Outcome::Cancelled);
    assert_eq!(removed.copy, None);
    let replay = take(
        &mut queue,
        &crafted(
            "lina@example.com",
            true,
            "x3",
            "REQUEST",
            &event(0, lina, &[OWN, "kim@example.com"]),
        ),
        NOW,
    );
    assert_eq!(replay.outcome, Outcome::Older);
    let stranger = take(
        &mut queue,
        &crafted(
            "lina@example.com",
            true,
            "x4",
            "REQUEST",
            &event(0, ":mailto:lina@example.com", &["kim@example.com"]),
        ),
        NOW,
    );
    assert_eq!(stranger.outcome, Outcome::Older);
    let (_dir, mut queue) = open();
    let other = take(
        &mut queue,
        &crafted(
            "lina@example.com",
            true,
            "y1",
            "REQUEST",
            &event(0, lina, &["kim@example.com"]),
        ),
        NOW,
    );
    assert_eq!((other.outcome, other.id), (Outcome::NotInvited, None));
}

#[test]
fn a_reply_is_recorded_with_its_answer() {
    let (_dir, mut queue) = open();
    let reply = take(&mut queue, OUTLOOK_REPLY, NOW);
    assert_eq!(reply.method, Method::Reply);
    assert_eq!(reply.outcome, Outcome::Answer);
    assert_eq!(
        reply.answers,
        [("dalia@example.net".to_owned(), PartStat::Accepted)]
    );
    assert_eq!((reply.id, reply.copy), (None, None));
    let event = "DTSTAMP:20261120T000000Z\r\nORGANIZER:mailto:omar@example.org\r\n\
                 ATTENDEE;PARTSTAT=DECLINED:mailto:dalia@example.net\r\n";
    let forged = crafted("mallory@evil.example", true, "f1", "REPLY", event);
    assert_eq!(take(&mut queue, &forged, NOW).outcome, Outcome::NotVouched);
}

#[test]
fn a_part_method_that_is_not_the_objects_is_unusable() {
    let (_dir, mut queue) = open();
    let text = String::from_utf8_lossy(OUTLOOK).replace(
        "text/calendar; charset=\"utf-8\"; method=REQUEST",
        "text/calendar; charset=\"utf-8\"; method=CANCEL",
    );
    assert_eq!(
        take(&mut queue, text.as_bytes(), NOW).outcome,
        Outcome::Unusable
    );
}

/// A store whose primary calendar holds Boss's event `plan@example.com` as Google keeps
/// it: no iCalendar text, the organizer is a guest of the item.
fn google_calendar() -> Box<dyn Store> {
    use hyperbox_core::contract::calendar::{
        CalendarInfo, CalendarItem, CalendarRange, CalendarUpdate, Coverage, Details, Event, Guest,
        ItemKey, ObjectInfo, When,
    };
    let mut store = hyperbox_store::SqliteStore::in_memory().unwrap();
    let account = (store.add_account(&hyperbox_conformance::engine::gmail_account())).unwrap();
    assert_eq!(account, A);
    let range = CalendarRange {
        start_ms: NOW,
        end_ms: NOW + 30 * DAY,
        start_date: "2026-11-22".into(),
        end_date: "2026-12-22".into(),
    };
    let sync = store.begin_calendar_sync(A, range).unwrap();
    let info = CalendarInfo {
        remote_id: "primary".into(),
        primary: true,
        writable: true,
        ..Default::default()
    };
    let guest = |email: &str, status, is_self| Guest {
        email: email.into(),
        name: String::new(),
        status,
        is_self,
    };
    let mut update = CalendarUpdate::new(info, 1);
    update.coverage = Some(Coverage::Window);
    update.items = vec![CalendarItem {
        key: ItemKey {
            uid: "plan@example.com".into(),
            recurrence_id: None,
        },
        kind: ItemKind::Single,
        instance: Some("g-plan".into()),
        event: Event {
            title: "Plan".into(),
            when: When::Timed {
                start: NOW + 18 * DAY,
                end: NOW + 18 * DAY + 3_600_000,
                timezone: "UTC".into(),
            },
            details: Details {
                guests: vec![
                    guest("Boss@Example.com", GuestStatus::Organizer, false),
                    guest(OWN, GuestStatus::Unanswered, true),
                ],
                ..Default::default()
            },
        },
    }];
    update.objects = vec![ObjectInfo {
        uid: "plan@example.com".into(),
        revision: None,
        handle: "g-plan".into(),
        raw: None,
    }];
    assert!(store.apply_calendar_sync(&sync, &[update]).unwrap());
    Box::new(store)
}

/// On Google and Graph the organizer comes from the items. A
/// stranger's REQUEST that reuses the UID of Boss's event, answered No, never answers
/// Boss's event: the REPLY goes to the stranger by mail. Boss's own REQUEST is answered on
/// the calendar (`Change::Answer`).
#[test]
fn a_strangers_reused_uid_never_answers_a_google_event() {
    let (_dir, mut queue) = open();
    let mallory = ":mailto:mallory@evil.example";
    let from_mallory = crafted(
        "mallory@evil.example",
        true,
        "x1",
        "REQUEST",
        &event(0, mallory, &[OWN]),
    );
    let stranger = take(&mut queue, &from_mallory, NOW).id.unwrap();
    let from_boss = crafted(
        "boss@example.com",
        true,
        "b1",
        "REQUEST",
        &event(0, ":mailto:boss@example.com", &[OWN]),
    );
    let boss = take(&mut queue, &from_boss, NOW).id.unwrap();
    let mut s = State {
        store: google_calendar(),
        queue,
    };
    let a = answer(&mut s, A, stranger, Rsvp::No, "answer-1", NOW, 0).unwrap();
    assert_eq!((a.queued.len(), a.calendar), (1, false));
    assert!(matches!(
        s.store.next_calendar_action(A, NOW).unwrap(),
        NextAction::Idle
    ));
    let claimed = s.queue.claim_due(A, NOW).unwrap().unwrap();
    assert_eq!(claimed.draft.to.len(), 1);
    assert_eq!(claimed.draft.to[0].email, "mallory@evil.example");
    let a = answer(&mut s, A, boss, Rsvp::Yes, "answer-2", NOW, 0).unwrap();
    assert_eq!((a.queued.len(), a.calendar), (0, true));
    let NextAction::Due(action) = s.store.next_calendar_action(A, NOW).unwrap() else {
        panic!("Boss's event takes the answer");
    };
    assert!(matches!(action.action.change, Change::Answer(Rsvp::Yes)));
}

/// A cancellation of an event that no calendar has waits for it, for a day. A calendar that takes
/// its mail itself (Google) has nothing to wait for.
#[test]
fn a_change_waits_a_day_for_its_event() {
    let (_dir, queue) = open();
    let mut s = State {
        store: google_calendar(),
        queue,
    };
    let boss = event(1, ":mailto:boss@example.com", &[OWN]);
    let held = crafted("boss@example.com", true, "c1", "CANCEL", &boss);
    let other = String::from_utf8(crafted("boss@example.com", true, "c2", "CANCEL", &boss));
    let other = other.unwrap().replace("plan@example.com", "x@example.com");
    for raw in [held, other.into_bytes()] {
        let mail = mail(&raw);
        assert!(!receive(&mut s, A, OWN, Some("mx.example.org"), &mail, NOW).unwrap());
    }
    let waits = |s: &State| -> Vec<String> {
        let waits = s.queue.waits(A).unwrap();
        waits.into_iter().map(|(_, asked, _)| asked.uid).collect()
    };
    assert_eq!(waits(&s), ["x@example.com"]);
    // The second time is over the day, but one calendar did not answer: it can have the event.
    for (at, whole) in [(NOW + DAY - 1, true), (NOW + DAY, false)] {
        place_waiting(&mut s, A, at, whole).unwrap();
        assert_eq!(waits(&s), ["x@example.com"]);
    }
    place_waiting(&mut s, A, NOW + DAY, true).unwrap();
    assert!(waits(&s).is_empty());
    assert!(matches!(
        s.store.next_calendar_action(A, NOW).unwrap(),
        NextAction::Idle
    ));
}

/// The answer by mail: one REPLY to the organizer per request, and the copy keeps the
/// answer. A cancelled copy takes no answer.
#[test]
fn an_answer_queues_one_reply_and_the_copy_keeps_it() {
    let (_dir, mut queue) = open();
    let id = take(&mut queue, GOOGLE, NOW).id.unwrap();
    let build = |object: &Object| {
        let reply = reply(object, OWN, PartStat::Accepted, NOW);
        let mails = crate::calendar::imip::mails(reply.as_slice(), OWN, NOW);
        Ok(crate::calendar::imip::outbox(A, OWN, mails, NOW))
    };
    let answering = |answer, request| Answering {
        own: OWN,
        answer,
        request,
        now_ms: NOW,
        calendar: None,
        hold_ms: 0,
    };
    let yes = answering(PartStat::Accepted, "answer-1");
    let (ids, _) = queue.answer_invitation(A, id, &yes, build).unwrap();
    assert_eq!(ids.len(), 1);
    let (again, _) = queue.answer_invitation(A, id, &yes, build).unwrap();
    assert!(again.is_empty());
    assert_eq!(queue.outbox(0).unwrap().len(), 1);
    let claimed = queue.claim_due(A, NOW).unwrap().unwrap();
    let draft = &claimed.draft;
    assert_eq!(draft.to[0].email, "lina@example.com");
    assert_eq!(draft.subject, "Accepted: Design review");
    let ics = String::from_utf8_lossy(&draft.attachments[0].data).into_owned();
    assert!(ics.contains("METHOD:REPLY"), "{ics}");
    assert!(ics.contains("PARTSTAT=ACCEPTED"), "{ics}");
    assert!(
        !ics.contains("lina@example.com;") && ics.matches("ATTENDEE").count() == 1,
        "{ics}"
    );
    let taken = queue.invitation(A, &mail(GOOGLE).key).unwrap().unwrap();
    assert_eq!(own_answer(&taken), PartStat::Accepted);
    take(&mut queue, GOOGLE_CANCEL, NOW);
    let no = answering(PartStat::Declined, "answer-2");
    let cancelled = queue.answer_invitation(A, id, &no, build);
    assert!(
        matches!(cancelled, Err(Error::Rejected(_))),
        "{cancelled:?}"
    );
    assert_eq!(queue.outbox(0).unwrap().len(), 1);
}

/// A CANCEL and a REPLY leave no copy, but the card still names the event: the
/// mail's own title, time and UID.
#[test]
fn a_cancel_and_a_reply_give_the_card_their_event() {
    let (_dir, mut queue) = open();
    let cancelled = take(&mut queue, GOOGLE_CANCEL, NOW);
    assert_eq!(
        (cancelled.outcome, cancelled.copy.is_none()),
        (Outcome::Cancelled, true)
    );
    let event = cancelled.event.expect("the cancelled event");
    assert_eq!(event.master.as_ref().unwrap().title, "Design review");
    let reply = take(&mut queue, OUTLOOK_REPLY, NOW);
    let answered = reply.event.expect("the answered event");
    assert!(!answered.uid.is_empty());
    let request = take(&mut queue, GOOGLE, NOW + 1);
    assert_eq!(request.event, request.copy);
}

/// An answer waits the undo-send time in the Outbox. A changed answer in that time
/// takes the waiting REPLY out, so Yes then No sends one mail; after that time the first
/// REPLY is on its way and stays.
#[test]
fn a_changed_answer_in_the_hold_time_sends_one_mail() {
    let (_dir, mut queue) = open();
    let id = take(&mut queue, GOOGLE, NOW).id.unwrap();
    let answer = |queue: &mut Queue, partstat, request, now| {
        let build = |object: &Object| {
            let reply = reply(object, OWN, partstat, now);
            let mails = crate::calendar::imip::mails(reply.as_slice(), OWN, now);
            Ok(crate::calendar::imip::outbox(A, OWN, mails, now))
        };
        let answering = Answering {
            own: OWN,
            answer: partstat,
            request,
            now_ms: now,
            calendar: None,
            hold_ms: 10_000,
        };
        queue.answer_invitation(A, id, &answering, build).unwrap()
    };
    let (yes, _) = answer(&mut queue, PartStat::Accepted, "a1", NOW);
    assert!(queue.claim_due(A, NOW + 9_999).unwrap().is_none(), "held");
    let (no, dropped) = answer(&mut queue, PartStat::Declined, "a2", NOW + 5_000);
    assert_eq!(dropped, yes);
    let outbox = queue.outbox(0).unwrap();
    assert_eq!(outbox.len(), 1);
    let taken = queue.invitation(A, &mail(GOOGLE).key).unwrap().unwrap();
    assert_eq!(taken.replies.as_deref(), Some(no.as_slice()));
    let claimed = queue.claim_due(A, NOW + 15_000).unwrap().unwrap();
    assert_eq!(claimed.draft.subject, "Declined: Design review");
    let (_, dropped) = answer(&mut queue, PartStat::Accepted, "a3", NOW + 16_000);
    assert!(dropped.is_empty(), "a REPLY on its way stays");
    assert_eq!(queue.outbox(0).unwrap().len(), 2);
}

/// No goes by mail and waits; in the hold time a calendar takes the
/// event, and Yes goes through the calendar. The waiting No leaves the Outbox, so only the
/// calendar's answer goes. A REPLY on its way stays.
#[test]
fn an_answer_through_the_calendar_takes_out_a_waiting_mail_answer() {
    let (_dir, mut queue) = open();
    let id = take(&mut queue, GOOGLE, NOW).id.unwrap();
    let answer = |queue: &mut Queue, partstat, request, now| {
        let build = |object: &Object| {
            let reply = reply(object, OWN, partstat, now);
            let mails = crate::calendar::imip::mails(reply.as_slice(), OWN, now);
            Ok(crate::calendar::imip::outbox(A, OWN, mails, now))
        };
        let answering = Answering {
            own: OWN,
            answer: partstat,
            request,
            now_ms: now,
            calendar: None,
            hold_ms: 10_000,
        };
        queue.answer_invitation(A, id, &answering, build).unwrap()
    };
    let (no, _) = answer(&mut queue, PartStat::Declined, "a1", NOW);
    let copy = queue.invitation_copy(A, id).unwrap().object.unwrap();
    let dropped = queue
        .invitation_answered(A, id, &copy, NOW + 5_000)
        .unwrap();
    assert_eq!(dropped, no);
    assert!(queue.outbox(0).unwrap().is_empty());

    let (no, _) = answer(&mut queue, PartStat::Declined, "a2", NOW + 6_000);
    assert!(queue.claim_due(A, NOW + 17_000).unwrap().is_some());
    let dropped = queue
        .invitation_answered(A, id, &copy, NOW + 18_000)
        .unwrap();
    assert!(dropped.is_empty(), "a REPLY on its way stays");
    assert_eq!(queue.outbox(0).unwrap().len(), no.len());
}

/// Untrusted mail and iCalendar: random changes to every fixture never panic, and text
/// that looks like SQL is stored as text.
#[test]
fn untrusted_invitations_never_panic_and_never_reach_sql() {
    let (_dir, mut queue) = open();
    let lina = ":mailto:lina@example.com";
    let sql = crafted(
        "lina@example.com",
        true,
        "q1",
        "REQUEST",
        &event(0, lina, &[OWN]),
    )
    .into_iter()
    .collect::<Vec<u8>>();
    let sql = String::from_utf8(sql).unwrap().replace(
        "UID:plan@example.com",
        "UID:x'); DROP TABLE invitations; --",
    );
    let taken = take(&mut queue, sql.as_bytes(), NOW);
    assert_eq!(taken.outcome, Outcome::Taken);
    assert_eq!(taken.copy.unwrap().uid, "x'); DROP TABLE invitations; --");
    let mut seed = 0x9e37_79b9_u32;
    let mut n = 0;
    for raw in [
        GOOGLE,
        GOOGLE_CANCEL,
        OUTLOOK,
        OUTLOOK_REPLY,
        FASTMAIL,
        APPLE,
        APPLE_CANCEL,
    ] {
        for round in 0..60 {
            let mut noisy = raw.to_vec();
            for _ in 0..(1 + round % 12) {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let at = seed as usize % noisy.len();
                let bytes = b"\r\n:;=\"\\ ,ABZ09-";
                noisy[at] = bytes[(seed >> 8) as usize % bytes.len()];
            }
            n += 1;
            let (meta_id, from) = match hyperbox_mime::parse(&noisy, A, "r", None) {
                Ok((meta, _)) => (meta.message_id, meta.from.email),
                Err(_) => continue,
            };
            let id = meta_id.map(|m| format!("{m}-{n}"));
            let Some(mail) = Mail::of(&noisy, id.as_deref(), &from, &format!("r{n}")) else {
                continue;
            };
            for trusted in [None, Some("mx.example.org")] {
                queue.take_invitation(A, OWN, &mail, trusted, NOW).unwrap();
            }
        }
    }
}

/// Email Routing writes its results on each mail of a mailbox on Cloudflare. Another server on a generic
/// profile can get mail from anywhere, so what a mail says of itself there proves nothing.
#[test]
fn only_a_documented_receiving_server_is_trusted() {
    let mut account = hyperbox_conformance::engine::imap_account();
    let mut trusted = |profile, session: Option<&str>| {
        account.profile = profile;
        if let Some(session) = session {
            let session = session.to_owned();
            account.mail.backend = MailBackend::Jmap { session };
        }
        trusted_server(&account)
    };
    assert_eq!(trusted(ProfileId::Google, None), Some("mx.google.com"));
    assert_eq!(trusted(ProfileId::Generic, None), None);
    let mailbox = "https://hyperbox-mail-0123456789ab.lina.workers.dev/.well-known/jmap";
    let other = "https://jmap.example.com/.well-known/jmap";
    let generic = ProfileId::Generic;
    assert_eq!(trusted(generic, Some(mailbox)), Some("mx.cloudflare.net"));
    assert_eq!(trusted(generic, Some(other)), None);
}

/// Email Routing writes the first Authentication-Results header. When another one is there, its own is
/// missing, and the one below with its id is what the sender wrote.
#[test]
fn a_result_of_email_routing_counts_only_as_the_first_header() {
    let raw = crafted("boss@example.com", true, "c1", "CANCEL", "");
    let text = String::from_utf8(raw).unwrap();
    let routed = text.replace("mx.example.org", "mx.cloudflare.net");
    let below = format!("Authentication-Results: mx.example.org; spf=pass\r\n{routed}");
    let sender = |raw: &str| {
        let mail = mail(raw.as_bytes());
        let (sender, checked) = mail.sender(Some("mx.cloudflare.net"));
        assert!(checked);
        sender.map(str::to_owned)
    };
    assert_eq!(sender(&routed).as_deref(), Some("boss@example.com"));
    assert_eq!(sender(&below), None);
}
