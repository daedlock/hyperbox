//! The calendar of the Cloudflare mailbox Worker (`services/mailbox`) on a local server, with the
//! real CalDAV client: the calendar suite, the writes through the engine, and discovery. Without
//! `HYPERBOX_MAILBOX_SERVER` these tests do nothing.
//!
//! ```sh
//! eval "$(node services/mailbox/test/serve.ts up)"
//! cargo test -p hyperbox-conformance --test cloudflare_calendar
//! kill "$HYPERBOX_MAILBOX_PID"
//! ```
//!
//! Each test has a mailbox of its own. The suite cuts and fails the reads of the client, between
//! the engine and [`CalDav`]; the server's own answers are never changed.

use std::collections::BTreeSet;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hyperbox_caldav::{
    CalDav, Calendar, Candidate, Credentials, Deleted, Discovery, Found, Href, Net, Put, Quirks,
    Srv, Written,
};
use hyperbox_conformance::caldav_calendar::ReadOnly;
use hyperbox_conformance::calendar_suite::{self, CalendarFixture, Read, Run};
use hyperbox_conformance::engine::imap_account;
use hyperbox_core::contract::calendar::{
    CalendarCapabilities, CalendarCursor, CalendarInfo, CalendarObject, CalendarPage,
    CalendarRange, CalendarSource, Coverage, ItemKey, Rsvp, Scheduling, Scope, WriteResult,
};
use hyperbox_core::contract::model::Account;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_sync::{CalendarOutcome, Event};
use reqwest::Url;
use tokio::sync::Notify;

const HOST: &str = "https://mail.example.com";
const HOME: &str = "https://mail.example.com/dav/calendars/";
const CALENDAR: &str = "/dav/calendars/calendar/";
const MADE: &str = "6f1c2b9a-5d1e-4c3b-9a7f-2e8d4c1b0a9e";
const E1: &str = "00000000-0000-4000-8000-0000000000e1";
const E2: &str = "00000000-0000-4000-8000-0000000000e2";
const E3: &str = "00000000-0000-4000-8000-0000000000e3";
const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;
const WEEK_MS: i64 = 7 * DAY_MS;

/// The requests for the mailbox's host go to one mailbox of the local server.
struct Local(String);

impl Net for Local {
    fn srv<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Vec<Srv>> {
        Box::pin(async { Vec::new() })
    }

    fn txt<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Vec<String>> {
        Box::pin(async { Vec::new() })
    }

    fn plain_http(&self) -> bool {
        true
    }

    fn route(&self, url: &Url) -> Url {
        assert_eq!(url.origin().ascii_serialization(), HOST);
        let query = url.query().map(|q| format!("?{q}")).unwrap_or_default();
        Url::parse(&format!("{}{}{query}", self.0, url.path())).unwrap()
    }
}

/// What the suite does to the reads of the client: `calendar` is read, and the next one fails or
/// gets no answer.
#[derive(Default)]
struct Reads {
    seen: Vec<Read>,
    /// After so many reads, so many fail.
    fail: Option<(usize, usize)>,
    cut: Option<(usize, Arc<Notify>)>,
}

struct Mailbox {
    server: String,
    user: &'static str,
    password: String,
    page_size: AtomicUsize,
    reads: Arc<Mutex<Reads>>,
    writes: bool,
}

impl Mailbox {
    /// A new mailbox, or `None` without the server.
    fn open() -> Option<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let Ok(server) = std::env::var("HYPERBOX_MAILBOX_SERVER") else {
            eprintln!(
                "no HYPERBOX_MAILBOX_SERVER: run `services/mailbox/test/serve.ts up` first; skipped"
            );
            return None;
        };
        let name = format!(
            "calendar_{}_{}_{}",
            std::process::id(),
            now(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        );
        Some(Self {
            server: format!("{server}/box/{name}"),
            user: Box::leak(std::env::var("HYPERBOX_MAILBOX_USER").unwrap().into()),
            password: std::env::var("HYPERBOX_MAILBOX_PASSWORD").unwrap(),
            page_size: AtomicUsize::new(100),
            reads: Arc::default(),
            writes: false,
        })
    }

    /// The engine sends its changes too.
    fn writing(mut self) -> Self {
        self.writes = true;
        self
    }

    fn credentials(&self) -> Credentials {
        Credentials::new(self.user, self.password.clone())
    }

    fn client(&self) -> CalDav {
        let net = Arc::new(Local(self.server.clone()));
        let home = Url::parse(HOME).unwrap();
        CalDav::new(net, self.credentials(), home, Quirks::default())
            .unwrap()
            .with_page_size(self.page_size.load(Ordering::SeqCst))
            .with_address(self.user)
    }

    /// One request of another app, or of a second computer: the status and the body.
    fn ask(&self, method: &str, path: &str, body: &str) -> (u16, String) {
        let url = Url::parse(&self.server).unwrap();
        let host = url.socket_addrs(|| None).unwrap()[0];
        let sign_in = STANDARD.encode(format!("{}:{}", self.user, self.password));
        let mut stream = TcpStream::connect(host).unwrap();
        write!(
            stream,
            "{method} {}{path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Basic {sign_in}\r\n\
             Content-Type: text/calendar\r\nContent-Length: {}\r\n\r\n{body}",
            url.path(),
            body.len()
        )
        .unwrap();
        let mut answer = BufReader::new(stream);
        let mut line = String::new();
        answer.read_line(&mut line).unwrap();
        let status = line.split(' ').nth(1).unwrap().parse().unwrap();
        // The server can keep the connection open, so only a text of a known length is read.
        let mut length = 0;
        while line != "\r\n" {
            line.clear();
            answer.read_line(&mut line).unwrap();
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        answer.read_exact(&mut body).unwrap();
        (status, String::from_utf8(body).unwrap())
    }

    /// Another app writes the object `name`.
    fn store(&self, name: &str, ics: &str) {
        let (status, body) = self.ask("PUT", &format!("{CALENDAR}{name}"), ics);
        assert!(matches!(status, 201 | 204), "{status} {body}");
    }

    /// The server's text of the object `name`.
    fn text(&self, name: &str) -> Option<String> {
        let (status, body) = self.ask("GET", &format!("{CALENDAR}{name}"), "");
        (status == 200).then_some(body)
    }

    async fn calendar(&self) -> Calendar {
        let mut all = self.client().calendars().await.unwrap();
        assert_eq!(all.len(), 1);
        all.remove(0)
    }
}

impl CalendarFixture for Mailbox {
    fn account(&self) -> Account {
        Account {
            address: self.user.into(),
            ..imap_account()
        }
    }

    fn source(&self) -> Arc<dyn CalendarSource> {
        let watched = Watched {
            caldav: self.client(),
            reads: Arc::clone(&self.reads),
        };
        match self.writes {
            true => Arc::new(watched),
            false => Arc::new(ReadOnly(watched)),
        }
    }

    fn calendar(&self) -> String {
        CALENDAR.into()
    }

    fn windowed(&self) -> bool {
        true
    }

    fn put(&self, uid: &str, title: &str, start_ms: i64) {
        let lines = format!("SUMMARY:{title}");
        self.store(&format!("{uid}.ics"), &event(uid, start_ms, &lines));
    }

    fn delete(&self, uid: &str) {
        let (status, _) = self.ask("DELETE", &format!("{CALENDAR}{uid}.ics"), "");
        assert_eq!(status, 204);
    }

    fn page_size(&self, n: usize) {
        self.page_size.store(n, Ordering::SeqCst);
    }

    fn fail_after(&self, reads: usize, times: usize) {
        self.reads.lock().unwrap().fail = Some((reads, times));
    }

    fn cut_after(&self, reads: usize) -> Arc<Notify> {
        let notify = Arc::new(Notify::new());
        self.reads.lock().unwrap().cut = Some((reads, Arc::clone(&notify)));
        notify
    }

    fn expire_cursors(&self) {
        assert_eq!(self.ask("POST", "/test/expire", "").0, 204);
    }

    fn reads(&self) -> Vec<Read> {
        self.reads.lock().unwrap().seen.clone()
    }
}

/// The client, with each read of the calendar noted, and cut or failed when the suite says so.
struct Watched {
    caldav: CalDav,
    reads: Arc<Mutex<Reads>>,
}

impl CalendarSource for Watched {
    fn capabilities(&self) -> CalendarCapabilities {
        self.caldav.capabilities()
    }

    fn calendars(&self) -> BoxFuture<'_, Result<Vec<CalendarInfo>>> {
        CalendarSource::calendars(&self.caldav)
    }

    fn changes<'a>(
        &'a self,
        calendar: &'a str,
        window: &'a CalendarRange,
        cursor: Option<&'a CalendarCursor>,
    ) -> BoxFuture<'a, Result<CalendarPage>> {
        Box::pin(async move {
            let kind = match cursor {
                None => Read::Snapshot,
                // The cursor of a page set holds the hrefs that are left.
                Some(cursor) if cursor.0.contains(r#""set":{"#) => Read::Next,
                Some(_) => Read::Delta,
            };
            let (at, cut) = {
                let mut reads = self.reads.lock().unwrap();
                reads.seen.push(kind);
                if let Some((after, times)) = reads.fail.take() {
                    reads.fail = match after {
                        0 => (times > 1).then_some((0, times - 1)),
                        _ => Some((after - 1, times)),
                    };
                    if after == 0 {
                        return Err(Error::Server {
                            message: "the test fails this read".into(),
                            retry_after: None,
                        });
                    }
                }
                let mut cut = None;
                if let Some((after, notify)) = reads.cut.take() {
                    if after == 0 {
                        cut = Some(notify);
                    } else {
                        reads.cut = Some((after - 1, notify));
                    }
                }
                (reads.seen.len() - 1, cut)
            };
            if let Some(notify) = cut {
                notify.notify_one();
                std::future::pending::<()>().await;
            }
            let page = CalendarSource::changes(&self.caldav, calendar, window, cursor).await?;
            // A moved window, or an old token, makes a snapshot of a read that began as a delta.
            if kind == Read::Delta && page.coverage != Coverage::Delta {
                self.reads.lock().unwrap().seen[at] = Read::Snapshot;
            }
            Ok(page)
        })
    }

    fn respond<'a>(
        &'a self,
        calendar: &'a str,
        key: &'a ItemKey,
        answer: Rsvp,
        notify: bool,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        self.caldav.respond(calendar, key, answer, notify)
    }

    fn put<'a>(
        &'a self,
        calendar: &'a str,
        object: &'a CalendarObject,
        previous: Option<&'a CalendarObject>,
        request: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        CalendarSource::put(&self.caldav, calendar, object, previous, request)
    }

    fn delete<'a>(
        &'a self,
        calendar: &'a str,
        uid: &'a str,
        revision: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        CalendarSource::delete(&self.caldav, calendar, uid, revision)
    }
}

fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

fn tomorrow() -> i64 {
    (now() + DAY_MS) / HOUR_MS * HOUR_MS
}

/// RFC 5545 UTC date-time.
fn utc(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .unwrap()
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string()
}

/// A calendar text with these VEVENT lines.
fn calendar_text(events: &[String]) -> String {
    let events: String = events
        .iter()
        .map(|lines| {
            format!("BEGIN:VEVENT\r\nDTSTAMP:20261118T090000Z\r\n{lines}\r\nEND:VEVENT\r\n")
        })
        .collect();
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example.com//test//EN\r\n{events}END:VCALENDAR\r\n"
    )
}

/// An event of an hour.
fn event(uid: &str, start_ms: i64, lines: &str) -> String {
    calendar_text(&[format!(
        "UID:{uid}\r\nDTSTART:{}\r\nDTEND:{}\r\n{lines}",
        utc(start_ms),
        utc(start_ms + HOUR_MS)
    )])
}

/// The next `n` ends of queued changes, and whether a conflict was raised.
async fn sent(run: &mut Run<'_, Mailbox>, n: usize) -> bool {
    run.engine().send_calendar_actions(run.account);
    let events = run.events();
    let mut ends = 0;
    let mut conflict = false;
    tokio::time::timeout(Duration::from_secs(60), async {
        while ends < n {
            match events.recv().await.unwrap() {
                Event::CalendarAction { outcome, .. } => {
                    assert!(
                        matches!(outcome, CalendarOutcome::Sent { .. }) || conflict,
                        "{outcome:?}"
                    );
                    ends += 1;
                }
                Event::CalendarConflict { .. } => conflict = true,
                _ => {}
            }
        }
    })
    .await
    .expect("the queued changes did not end");
    conflict
}

/// Each case of the calendar suite, as `calendar_suite!` makes them for a fake.
macro_rules! suite {
    ($($case:ident)*) => {
        $(
            #[tokio::test]
            async fn $case() {
                if let Some(mailbox) = Mailbox::open() {
                    calendar_suite::$case(&mailbox).await;
                }
            }
        )*
    };
}

suite! {
    cold_window_fill
    delta_page_cut_mid_way_resumes_from_saved_cursor
    snapshot_cut_between_pages_still_removes_the_deleted_event
    window_moved_fetches_the_new_months
    window_snapshot_keeps_a_created_row
    removed_of_unknown_key_is_a_no_op
    replayed_cursor_is_idempotent
    page_fault_mid_set_resumes_at_the_saved_page
    cursor_expired_does_one_snapshot_and_keeps_pending_rows
}

/// From the address of the host alone to the one calendar, which Hyperbox can write, and whose
/// invitations it sends itself.
#[tokio::test]
async fn cloudflare_calendar_is_found_and_sends_no_invitations() {
    let Some(mailbox) = Mailbox::open() else {
        return;
    };
    let net: Arc<dyn Net> = Arc::new(Local(mailbox.server.clone()));
    let discovery = Discovery::new(Arc::clone(&net), mailbox.credentials()).unwrap();
    let typed = Candidate::typed(&format!("{HOST}/.well-known/caldav")).unwrap();
    let Found::Service(service) = discovery.connect(typed).await.unwrap() else {
        panic!("a service");
    };
    assert_eq!(service.home.as_str(), HOME);
    let calendar = mailbox.calendar().await;
    assert_eq!(
        (calendar.href.as_str(), calendar.name.as_str()),
        (CALENDAR, "Calendar")
    );
    assert!(calendar.writable && calendar.sync.collection && calendar.sync.ctag);
    assert_eq!(
        mailbox.client().scheduling().await.unwrap(),
        Scheduling::Imip
    );

    let wrong = Credentials::new(mailbox.user, "not-the-right-password");
    let client = CalDav::new(net, wrong, service.home, service.quirks).unwrap();
    assert!(matches!(client.calendars().await, Err(Error::Auth(_))));
}

/// The table of `CalDav::put` and `CalDav::delete`, each line on the real server.
#[tokio::test]
async fn cloudflare_calendar_writes_only_over_the_version_that_was_seen() {
    let Some(mailbox) = Mailbox::open() else {
        return;
    };
    let (client, calendar) = (mailbox.client(), mailbox.calendar().await);
    let uid = "a/ü&<b>@example.com";
    let text = |title: &str| event(uid, tomorrow(), &format!("SUMMARY:{title}"));
    let create = Put::Create { uid };
    let Written::Stored(first) = client.put(&calendar, create, &text("One")).await.unwrap() else {
        panic!("stored");
    };
    assert_eq!(first.ics, text("One"));
    // A create whose answer was lost.
    let again = client.put(&calendar, create, &text("Two")).await.unwrap();
    assert_eq!(again, Written::AlreadyThere(first.clone()));

    let replace = |etag| Put::Replace {
        href: &first.href,
        etag,
    };
    let Written::Stored(second) = client
        .put(&calendar, replace(&first.etag), &text("Two & 3"))
        .await
        .unwrap()
    else {
        panic!("stored");
    };
    assert_eq!(second.ics, text("Two & 3"));
    let old = client
        .put(&calendar, replace(&first.etag), &text("Four"))
        .await
        .unwrap();
    assert_eq!(old, Written::Conflict(second.clone()));

    // The same uid under another name: the server says where it is.
    mailbox.store("other.ics", &event("moved", tomorrow(), "SUMMARY:Moved"));
    let Written::AlreadyThere(there) = client
        .put(
            &calendar,
            Put::Create { uid: "moved" },
            &event("moved", tomorrow(), "SUMMARY:Mine"),
        )
        .await
        .unwrap()
    else {
        panic!("already there");
    };
    assert_eq!(there.href, Href::new(format!("{CALENDAR}other.ics")));

    let refused = |ics: String| {
        let (client, calendar) = (&client, &calendar);
        async move { client.put(calendar, Put::Create { uid: "new" }, &ics).await }
    };
    let large = format!("DESCRIPTION:{}", "a".repeat(1 << 20));
    for (ics, says) in [
        (event("new", tomorrow(), &large), "too large"),
        (text("Todo").replace("VEVENT", "VTODO"), "cannot hold"),
        ("hello".into(), "does not accept"),
    ] {
        let Err(Error::Rejected(message)) = refused(ics).await else {
            panic!("{says}");
        };
        assert!(message.contains(says), "{message}");
    }

    let delete = |etag: String| {
        let (client, calendar, href) = (&client, &calendar, &first.href);
        async move { client.delete(calendar, href, &etag).await.unwrap() }
    };
    assert_eq!(
        delete(first.etag.clone()).await,
        Deleted::Conflict(second.clone())
    );
    assert_eq!(delete(second.etag.clone()).await, Deleted::Done);
    assert_eq!(delete(second.etag.clone()).await, Deleted::Done);
    let gone = client
        .put(&calendar, replace(&second.etag), &text("Five"))
        .await
        .unwrap();
    assert_eq!(gone, Written::Removed);
}

/// A create, an edit, a change of single dates of a series and a delete through the engine. The
/// next refresh gives the same rows.
#[tokio::test]
async fn cloudflare_calendar_gets_the_changes_of_the_engine() {
    let Some(mailbox) = Mailbox::open().map(Mailbox::writing) else {
        return;
    };
    let start = tomorrow();
    let rule = "SUMMARY:Standup\r\nRRULE:FREQ=WEEKLY;COUNT=4";
    mailbox.store("series.ics", &event("s1", start, rule));
    let mut run = Run::start(&mailbox).await;
    run.refreshed().await;
    assert_eq!(run.rows().len(), 4);

    run.create(MADE, "Lunch", start);
    assert!(!sent(&mut run, 1).await);
    run.refresh().await;
    run.edit(MADE, "Lunch, later");
    let date = |week: i64| format!("s1_{}", utc(start + week * WEEK_MS));
    run.edit_as(&date(1), "Planning", E1);
    run.delete_as(&date(2), Scope::This, E2);
    assert!(!sent(&mut run, 3).await);
    let made = mailbox.text(&format!("{MADE}.ics")).unwrap();
    assert!(made.contains("SUMMARY:Lunch\\, later"), "{made}");
    // The object has a name that is not its uid: the engine finds it by a query.
    let series = mailbox.text("series.ics").unwrap();
    assert_eq!(series.matches("BEGIN:VEVENT").count(), 2, "{series}");
    assert!(series.contains("EXDATE"), "{series}");
    let before = run.titles();
    run.refresh().await;
    assert_eq!(run.titles(), before);
    let titles: Vec<&str> = before.values().map(String::as_str).collect();
    assert_eq!(titles, ["Lunch, later", "Standup", "Planning", "Standup"]);

    run.delete_as(MADE, Scope::This, E3);
    assert!(!sent(&mut run, 1).await);
    assert_eq!(mailbox.text(&format!("{MADE}.ics")), None);
    run.refresh().await;
    assert_eq!(run.rows().len(), 3);
    assert!(!run.queued());
    run.stop().await;
}

/// Another app can write a uid with an escape or a space. The mailbox reads it as the engine does:
/// else a delete finds no event, counts as done, and the event stays.
#[tokio::test]
async fn cloudflare_calendar_finds_an_event_by_each_uid() {
    let Some(mailbox) = Mailbox::open().map(Mailbox::writing) else {
        return;
    };
    let written = ["a\\:b", "a\\nb", "a\\,b", "a\\\\b", "e1 ", " e2"];
    for (n, uid) in written.iter().enumerate() {
        let start = tomorrow() + n as i64 * HOUR_MS;
        mailbox.store(&format!("{n}.ics"), &event(uid, start, "SUMMARY:A"));
    }
    let mut run = Run::start(&mailbox).await;
    run.refreshed().await;
    let uids: Vec<String> = run.rows().into_iter().map(|row| row.uid).collect();
    assert_eq!(uids.len(), written.len(), "{uids:?}");
    for (uid, request) in uids.iter().zip([E1, E2, E3, "e4", "e5", "e6"]) {
        run.delete_as(uid, Scope::This, request);
    }
    assert!(!sent(&mut run, uids.len()).await);
    for (n, uid) in written.iter().enumerate() {
        assert_eq!(mailbox.text(&format!("{n}.ics")), None, "{uid:?}");
    }
    run.stop().await;
}

/// A text from a word processor has a vertical tab for a soft line break. XML cannot carry it, and
/// the mailbox refuses it, so the engine sends a space.
#[tokio::test]
async fn cloudflare_calendar_takes_a_title_with_a_soft_line_break() {
    let Some(mailbox) = Mailbox::open().map(Mailbox::writing) else {
        return;
    };
    let mut run = Run::start(&mailbox).await;
    run.refreshed().await;
    run.create(MADE, "Agenda\x0bfirst item", tomorrow());
    assert!(!sent(&mut run, 1).await);
    let made = mailbox.text(&format!("{MADE}.ics")).unwrap();
    assert!(made.contains("SUMMARY:Agenda first item\r\n"), "{made}");
    run.stop().await;
}

/// Another computer changes an event while an edit waits here: a conflict, and its change stays.
#[tokio::test]
async fn cloudflare_calendar_keeps_the_change_of_the_other_computer() {
    let Some(mailbox) = Mailbox::open().map(Mailbox::writing) else {
        return;
    };
    let start = tomorrow();
    CalendarFixture::put(&mailbox, "a", "A", start);
    let mut run = Run::start(&mailbox).await;
    run.refreshed().await;
    run.edit("a", "Mine");
    CalendarFixture::put(&mailbox, "a", "Theirs", start);
    assert!(sent(&mut run, 1).await, "a conflict");
    let text = mailbox.text("a.ics").unwrap();
    assert!(text.contains("SUMMARY:Theirs"), "{text}");
    run.stop().await;
}

/// The person invites a guest: the account sends the invitation, the change and the cancellation by
/// mail. And an answer to the invitation of another person is in the calendar.
#[tokio::test]
async fn cloudflare_calendar_leaves_invitations_to_the_mail() {
    let Some(mailbox) = Mailbox::open().map(Mailbox::writing) else {
        return;
    };
    let mut run = Run::start(&mailbox).await;
    run.refreshed().await;
    run.create(MADE, "Planning", tomorrow());
    assert!(!sent(&mut run, 1).await);
    run.refresh().await;
    run.edit_with_guests(MADE, "Planning", E1, &["dalia@example.com"]);
    assert!(!sent(&mut run, 1).await);
    run.refresh().await;
    run.delete_as(MADE, Scope::All, E2);
    assert!(!sent(&mut run, 1).await);
    tokio::time::timeout(Duration::from_secs(60), async {
        while run.sent_mail().len() < 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the mails did not leave");
    let mails = run.sent_mail();
    let methods = ["method=REQUEST", "method=CANCEL"];
    for (mail, method) in mails.iter().zip(methods) {
        let text = String::from_utf8_lossy(mail).replace('"', "");
        assert!(
            text.to_lowercase().contains(&method.to_lowercase()),
            "{text}"
        );
    }
    run.stop().await;

    let guest = format!(
        "SUMMARY:Review\r\nORGANIZER:mailto:dalia@example.com\r\n\
         ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:{}",
        mailbox.user
    );
    mailbox.store("r1.ics", &event("r1", tomorrow(), &guest));
    let key = ItemKey {
        uid: "r1".into(),
        recurrence_id: None,
    };
    let client = mailbox.client();
    let answered = client.respond(CALENDAR, &key, Rsvp::Yes, true).await;
    assert!(
        matches!(answered, Ok(WriteResult::Applied(_))),
        "{answered:?}"
    );
    let text = mailbox.text("r1.ics").unwrap();
    assert!(text.contains("PARTSTAT=ACCEPTED"), "{text}");
}

/// The mailbox lists each series that has a date in the range, by the dates that Hyperbox's own
/// expansion gives: time zones, daylight saving, COUNT, UNTIL, more dates and moved ones.
#[tokio::test]
async fn cloudflare_calendar_never_leaves_out_an_event_with_a_date_in_the_range() {
    let Some(mailbox) = Mailbox::open() else {
        return;
    };
    let times = [
        "DTSTART:20250110T233000Z\r\nDTEND:20250111T003000Z",
        "DTSTART;TZID=Pacific/Kiritimati:20250110T003000\r\nDURATION:PT30M",
        "DTSTART;TZID=Pacific/Pago_Pago:20250110T233000\r\nDURATION:PT1H",
        "DTSTART;TZID=America/New_York:20250110T013000\r\nDURATION:P2D",
        "DTSTART;VALUE=DATE:20250131\r\nDTEND;VALUE=DATE:20250202",
        "DTSTART;VALUE=DATE:20240229",
        "DTSTART:20250110T120000",
    ];
    let rules = [
        "SUMMARY:Once",
        "RRULE:FREQ=WEEKLY",
        "RRULE:FREQ=MONTHLY;BYMONTHDAY=31;COUNT=5",
        "RRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29;COUNT=3",
        "RRULE:FREQ=DAILY;INTERVAL=9;UNTIL=20250630T235959Z",
        "RRULE:FREQ=DAILY;INTERVAL=9;UNTIL=20250630",
        "RRULE:FREQ=MONTHLY;BYDAY=-1FR;UNTIL=20260301T000000Z\r\nEXDATE:20250131T120000Z",
        "RDATE:20250901T120000Z,20260901T120000Z",
    ];
    let mut objects = Vec::new();
    for (t, time) in times.iter().enumerate() {
        for (r, rule) in rules.iter().enumerate() {
            let uid = format!("e{t}{r}");
            let mut events = vec![format!("UID:{uid}\r\n{time}\r\n{rule}")];
            if r == 1 {
                // One date moved to before the series, another one far behind it.
                for (from, to) in [("20250124", "20230501"), ("20250131", "20350501")] {
                    let start = time.lines().next().unwrap();
                    let (name, value) = start.split_once(':').unwrap();
                    let id = name.replace("DTSTART", "RECURRENCE-ID");
                    let clock = value.get(8..).unwrap();
                    events.push(format!(
                        "UID:{uid}\r\n{id}:{from}{clock}\r\n{name}:{to}{clock}"
                    ));
                }
            }
            let text = calendar_text(&events);
            mailbox.store(&format!("{uid}.ics"), &text);
            objects.push((uid, text));
        }
    }
    let day = |text: &str| -> i64 { text.parse::<jiff::Timestamp>().unwrap().as_millisecond() };
    let mut found = 0;
    for (start, days) in [
        ("2023-04-30T00:00:00Z", 3),
        ("2025-01-09T10:00:00Z", 1),
        ("2025-01-10T23:00:00Z", 1),
        ("2025-06-28T00:00:00Z", 4),
        ("2025-09-01T12:30:00Z", 1),
        ("2026-02-27T00:00:00Z", 1),
        ("2028-02-28T12:00:00Z", 2),
        ("2032-02-29T00:00:00Z", 1),
        ("2035-04-30T00:00:00Z", 3),
    ] {
        let start_ms = day(start);
        let end_ms = start_ms + days * DAY_MS;
        let date = |ms| utc(ms).get(..8).map(dashed).unwrap();
        let range = CalendarRange {
            start_ms,
            end_ms,
            start_date: date(start_ms),
            end_date: date(end_ms),
        };
        let page = uids(&mailbox.client(), &range).await;
        for (uid, text) in &objects {
            let parsed = hyperbox_ical::parse(text.as_bytes(), "UTC").unwrap();
            let object = &parsed.objects[0];
            let master = object.master.as_ref().unwrap();
            let dates = hyperbox_ical::expand(master, &object.overrides, &range).occurrences;
            if !dates.is_empty() {
                found += 1;
                assert!(page.contains(uid), "{start}: {uid} has {dates:?}\n{text}");
            }
        }
        // The list is a list of the range, and not of the whole calendar.
        assert!(page.len() < objects.len(), "{start}: {}", page.len());
    }
    assert!(found > 60, "{found} events have a date");
}

fn dashed(date: &str) -> String {
    format!("{}-{}-{}", &date[..4], &date[4..6], &date[6..])
}

/// The uids of a snapshot of `range`.
async fn uids(client: &CalDav, range: &CalendarRange) -> BTreeSet<String> {
    let page = CalendarSource::changes(client, CALENDAR, range, None)
        .await
        .unwrap();
    assert!(!page.more);
    assert_eq!((page.coverage, page.skipped), (Coverage::Window, 0));
    page.objects.into_iter().map(|o| o.uid).collect()
}

/// Two hundred events, some of them large: the client reads them in pages, byte for byte.
#[tokio::test]
async fn cloudflare_calendar_gives_many_and_large_events() {
    let Some(mailbox) = Mailbox::open() else {
        return;
    };
    let (client, calendar) = (mailbox.client(), mailbox.calendar().await);
    let mut texts = Vec::new();
    for n in 0..200 {
        let size = if n % 50 == 0 { 1_000_000 } else { n };
        let lines = format!("DESCRIPTION:{}", "&é".repeat(size / 3));
        let uid = format!("n{n}");
        let text = event(&uid, tomorrow(), &lines);
        mailbox.store(&format!("{uid}.ics"), &text);
        texts.push(text);
    }
    let mut run = client
        .changes(&calendar, None, &Default::default())
        .await
        .unwrap();
    let mut objects = Vec::new();
    let mut pages = 0;
    while let Some(page) = run.next().await.unwrap() {
        assert!(page.removed.is_empty() && page.skipped.is_empty());
        objects.extend(page.objects.into_iter().map(|o| o.ics));
        pages += 1;
    }
    assert_eq!(pages, 2);
    objects.sort();
    texts.sort();
    assert!(objects == texts);
}
