//! Meetings with the whole engine on two computers, the real JMAP and CalDAV clients and the
//! Cloudflare mailbox Worker (`services/mailbox`) on a local server. The mailbox does not schedule: the
//! engine sends the invitations and takes the answers by mail, and trusts what Email Routing says of a
//! sender. Both computers get each mail and each change. The timed refresh of an account with a push
//! stream is a day away, so what one computer shows of the other came through that stream. Without
//! `HYPERBOX_MAILBOX_SERVER` these tests do nothing.
//!
//! ```sh
//! eval "$(node services/mailbox/test/serve.ts up)"
//! cargo test -p hyperbox-conformance --test cloudflare_invitations
//! kill "$HYPERBOX_MAILBOX_PID"
//! ```

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use hyperbox_caldav::{CalDav, Credentials, Net, Quirks, Srv};
use hyperbox_conformance::engine::imap_account;
use hyperbox_core::contract::calendar::{
    CalendarEvent, Change, Details, EventAction, EventEdit, GuestStatus, LocalChange, NewEvent,
    RepeatRule, Role, Rsvp, Scope, When,
};
use hyperbox_core::contract::model::{
    Account, AccountId, MailBackend, MessageId, ProfileId, SubmitBackend,
};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::PasswordSource;
use hyperbox_core::contract::store::{Page, Store};
use hyperbox_core::contract::{BoxFuture, Result};
use hyperbox_jmap::{Jmap, SignIn};
use hyperbox_store::SqliteStore;
use hyperbox_sync::{DEFAULT_POLL, Engine, Invitation, InvitationOutcome};
use reqwest::Url;
use serde_json::Value;

const PATIENCE: Duration = Duration::from_secs(30);
const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;
const WEEK_MS: i64 = 7 * DAY_MS;
const CALENDAR: &str = "/dav/calendars/calendar/";
const DALIA: &str = "dalia@example.net";
const OMAR: &str = "omar@example.net";
const BOSS: &str = "boss@example.org";

struct Secret(String);

impl PasswordSource for Secret {
    fn password(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

/// The requests for the mailbox go to the local server.
struct Local(Url);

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
        self.0.join(url.path()).unwrap()
    }
}

/// Waits for `look` to find something.
async fn until<T>(what: &str, mut look: impl AsyncFnMut() -> Option<T>) -> T {
    let waited = tokio::time::timeout(PATIENCE, async {
        loop {
            if let Some(found) = look().await {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });
    waited
        .await
        .unwrap_or_else(|_| panic!("not in time: {what}"))
}

fn utc(ms: i64) -> String {
    let time = jiff::Timestamp::from_millisecond(ms).unwrap();
    time.strftime("%Y%m%dT%H%M%SZ").to_string()
}

fn at(start: i64) -> When {
    When::Timed {
        start,
        end: start + HOUR_MS,
        timezone: "UTC".into(),
    }
}

fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// Tomorrow, at a full hour.
fn tomorrow() -> i64 {
    (now() + DAY_MS) / HOUR_MS * HOUR_MS
}

/// A UUID as the app makes it: of an event, or of a change.
fn uuid() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let next = NEXT.fetch_add(1, Ordering::SeqCst);
    format!("6f1c2b9a-5d1e-4c3b-9{next:03x}-{:012x}", now())
}

/// An iTIP message with one event, written now.
fn message(method: &str, uid: &str, start: i64, lines: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example.com//fake//EN\r\nMETHOD:{method}\r\n\
         BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:{}\r\nDTSTART:{}\r\nDTEND:{}\r\n{lines}\
         END:VEVENT\r\nEND:VCALENDAR\r\n",
        utc(now()),
        utc(start),
        utc(start + HOUR_MS),
    )
}

/// An event as the week shows it: when it starts, its title, and what Dalia answered.
type Shown = (i64, String, GuestStatus);

/// A message about an event that left the mailbox.
#[derive(Debug)]
struct Left {
    method: String,
    to: String,
    ics: String,
}

/// The app on one computer, with one account: the mailbox.
struct App {
    engine: Engine,
    account: AccountId,
    store: PathBuf,
    user: String,
    password: String,
    origin: Url,
    http: reqwest::Client,
    _dir: tempfile::TempDir,
}

impl App {
    async fn start(origin: &str) -> Self {
        let var = |key: &str| std::env::var(key).unwrap();
        let (user, password) = (
            var("HYPERBOX_MAILBOX_USER"),
            var("HYPERBOX_MAILBOX_PASSWORD"),
        );
        let session = var("HYPERBOX_MAILBOX_SESSION");
        let sign_in = SignIn::Password {
            user: user.clone(),
            password: Arc::new(Secret(password.clone())),
        };
        let jmap = Jmap::routed(sign_in, &session, &[], origin).unwrap();
        let origin = Url::parse(origin).unwrap();
        let home = Url::parse(&session).unwrap().join("/dav/calendars/");
        let caldav = CalDav::new(
            Arc::new(Local(origin.clone())),
            Credentials::new(user.clone(), password.clone()),
            home.unwrap(),
            Quirks::default(),
        );
        let caldav = caldav.unwrap().with_address(&user);
        let mut account = Account {
            address: user.clone(),
            profile: ProfileId::Generic,
            ..imap_account()
        };
        // The record of a real mailbox: its form says where the mail comes from.
        account.mail.backend = MailBackend::Jmap {
            session: "https://hyperbox-mail-0123456789ab.lina.workers.dev/.well-known/jmap".into(),
        };
        account.submit.backend = SubmitBackend::Jmap;

        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("mail.sqlite3");
        let engine = Engine::open(
            Box::new(SqliteStore::open(&store).unwrap()),
            dir.path().join("queue.sqlite3"),
            Duration::ZERO,
        );
        let engine = engine.await.unwrap();
        let account = engine.add_account(account).await.unwrap();
        let session = Session {
            calendar: Some(Arc::new(caldav)),
            ..Session::single(Arc::new(jmap.with_calendar_push()))
        };
        engine.start(account, session, DEFAULT_POLL).unwrap();
        let app = Self {
            engine,
            account,
            store,
            user,
            password,
            origin,
            http: reqwest::Client::new(),
            _dir: dir,
        };
        until("the calendar", async || app.calendar()).await;
        app
    }

    /// Two computers of the person, or `None` without the server.
    async fn two() -> Option<(Self, Self)> {
        let Ok(origin) = std::env::var("HYPERBOX_MAILBOX_SERVER") else {
            eprintln!(
                "no HYPERBOX_MAILBOX_SERVER: run `services/mailbox/test/serve.ts up` first; skipped"
            );
            return None;
        };
        Some(tokio::join!(Self::start(&origin), Self::start(&origin)))
    }

    fn store(&self) -> SqliteStore {
        SqliteStore::open(&self.store).unwrap()
    }

    /// The local calendar, once it is there.
    fn calendar(&self) -> Option<i64> {
        let calendars = self.store().calendars().unwrap();
        let calendar = calendars.iter().find(|c| c.remote_id == CALENDAR)?;
        Some(calendar.id)
    }

    /// The event `uid`, or each date of the series `uid` by the start that its rule gives.
    fn rows(&self, uid: &str) -> Vec<CalendarEvent> {
        let all =
            self.store()
                .calendar_events(i64::MIN / 2, i64::MAX / 2, "0000-01-01", "9999-12-31");
        let all = all.unwrap().into_iter().map(|(_, event)| event);
        let mut rows: Vec<_> = all
            .filter(|e| e.uid == uid || e.details.series_id == uid)
            .collect();
        rows.sort_by_key(|e| e.details.original_start_ms);
        rows
    }

    fn shown(&self, uid: &str) -> Vec<Shown> {
        let shown = |row: CalendarEvent| {
            let When::Timed { start, .. } = row.when else {
                panic!("a timed event");
            };
            let dalia = row.details.guests.iter().find(|g| g.email == DALIA);
            let status = dalia.map_or(GuestStatus::Unanswered, |g| g.status);
            (start, row.title, status)
        };
        self.rows(uid).into_iter().map(shown).collect()
    }

    /// Queues a change of `event` as the app does.
    fn queue(&self, event: &CalendarEvent, scope: Scope, change: Change, local: LocalChange) {
        let action = EventAction {
            request: uuid(),
            calendar: CALENDAR.into(),
            uid: event.uid.clone(),
            etag: event.details.etag.clone(),
            series: Some(event.details.series_id.clone()).filter(|s| !s.is_empty()),
            scope,
            change,
        };
        let calendar = self.calendar().unwrap();
        let queued = self.store().queue_calendar_action(calendar, &action, local);
        queued.unwrap();
        self.engine.send_calendar_actions(self.account);
    }

    /// A new event with guests, each week for `weeks`. Gives its uid.
    fn create(&self, title: &str, start: i64, weeks: i64, guests: &[&str]) -> String {
        let uid = uuid();
        let event = CalendarEvent {
            calendar: self.calendar().unwrap(),
            uid: uid.clone(),
            title: title.into(),
            when: at(start),
            details: Details {
                role: Role::Organizer,
                ..Details::default()
            },
        };
        let new = NewEvent {
            id: uid.clone(),
            title: title.into(),
            when: at(start),
            guests: guests.iter().map(|g| (*g).to_owned()).collect(),
            add_meet: false,
            repeat: (weeks > 1).then(|| RepeatRule {
                draft: format!(r#"{{"frequency":"WEEKLY","interval":1,"count":{weeks}}}"#),
                timezone: "UTC".into(),
            }),
        };
        let date = |week: i64| {
            let start = start + week * WEEK_MS;
            let mut date = event.clone();
            date.uid = format!("{uid}_{start}");
            date.when = at(start);
            date.details.series_id = uid.clone();
            date.details.original_start_ms = Some(start);
            date
        };
        let rows: Vec<_> = match weeks {
            1 => vec![event.clone()],
            _ => (0..weeks).map(date).collect(),
        };
        let local = LocalChange::Save(&rows);
        self.queue(&event, Scope::This, Change::Create(new), local);
        uid
    }

    /// The person drags `event` to another time.
    fn drag(&self, event: &CalendarEvent, start: i64) {
        let guests = event.details.guests.iter();
        let edit = EventEdit {
            title: None,
            when: Some(at(start)),
            guests: guests
                .filter(|g| g.status != GuestStatus::Organizer)
                .map(|g| g.email.clone())
                .collect(),
            removed_guests: Vec::new(),
            add_meet: false,
        };
        let moved = CalendarEvent {
            when: at(start),
            ..event.clone()
        };
        let local = LocalChange::Save(std::slice::from_ref(&moved));
        self.queue(event, Scope::This, Change::Edit(edit), local);
    }

    fn delete(&self, event: &CalendarEvent, scope: Scope) {
        let series = &event.details.series_id;
        let local = LocalChange::Series {
            uid: &event.uid,
            series: (scope == Scope::All && !series.is_empty()).then_some(series),
            following: None,
            answer: None,
        };
        self.queue(event, scope, Change::Delete, local);
    }

    /// The event on the server, on lines that are not folded.
    async fn on_server(&self, uid: &str) -> Option<String> {
        let url = self.origin.join(&format!("{CALENDAR}{uid}.ics")).unwrap();
        let get = self
            .http
            .get(url)
            .basic_auth(&self.user, Some(&self.password));
        let answer = get.send().await.unwrap();
        let found = answer.status().is_success();
        let text = answer.text().await.unwrap();
        found.then(|| text.replace("\r\n ", ""))
    }

    /// Each message about the event `uid` that left the mailbox, for each recipient.
    async fn left(&self, uid: &str) -> Vec<Left> {
        let url = self.origin.join("/test/left").unwrap();
        let left = self.http.get(url).send().await.unwrap();
        let left: Vec<Value> = serde_json::from_str(&left.text().await.unwrap()).unwrap();
        let of_event = |left: &Value| {
            let part = hyperbox_mime::invitation(left["raw"].as_str()?.as_bytes())?;
            let ics = String::from_utf8(part.ics).unwrap().replace("\r\n ", "");
            ics.contains(&format!("UID:{uid}\r\n")).then(|| Left {
                method: part.method.unwrap(),
                to: left["recipients"][0].as_str().unwrap().into(),
                ics,
            })
        };
        left.iter().filter_map(of_event).collect()
    }

    /// Waits until `to` got these messages about the event `uid`, in this order and no more. Gives
    /// the last one.
    async fn told(&self, to: &str, uid: &str, methods: &[&str]) -> String {
        until(&format!("{methods:?} to {to}"), async || {
            let mut left = self.left(uid).await;
            left.retain(|left| left.to == to);
            let got: Vec<_> = left.iter().map(|left| left.method.as_str()).collect();
            assert!(methods.starts_with(&got), "{to} got {got:?}");
            (got == methods).then(|| left.pop().unwrap().ics)
        })
        .await
    }

    /// A mail with an iMIP part comes in. Email Routing puts its result for the sender on top.
    async fn deliver(&self, name: &str, from: &str, dmarc: &str, ics: &str) {
        let domain = from.rsplit_once('@').unwrap().1;
        let method = ics.lines().find_map(|l| l.strip_prefix("METHOD:")).unwrap();
        let raw = format!(
            "Authentication-Results: mx.cloudflare.net; dkim=none; dmarc={dmarc} header.from={domain}\r\n \
             policy.dmarc=none; spf=none smtp.mailfrom={from}\r\n\
             Authentication-Results: mx.cloudflare.net; dmarc=pass header.from={domain}\r\n\
             From: {from}\r\nTo: {}\r\nSubject: {name}\r\nMessage-ID: <{name}@{domain}>\r\n\
             MIME-Version: 1.0\r\nContent-Type: text/calendar; charset=utf-8; method={method}\r\n\r\n{ics}",
            self.user
        );
        let url = self.origin.join("/test/deliver").unwrap();
        let answer = self.http.post(url).body(raw).send().await.unwrap();
        assert!(answer.status().is_success());
    }

    /// What the engine made of the mail with this subject.
    async fn taken(&self, subject: &str) -> Invitation {
        let page = Page {
            before: None,
            limit: 500,
        };
        until(&format!("the mail {subject}"), async || {
            let store = self.store();
            let id: Option<MessageId> = store
                .threads(&Query::default(), page)
                .unwrap()
                .into_iter()
                .flat_map(|row| store.thread(row.id).unwrap())
                .find(|(meta, _)| meta.subject == subject)
                .map(|(meta, _)| meta.id);
            self.engine.invitation(id?).await.unwrap()
        })
        .await
    }
}

/// Waits until each computer shows the event, or the dates of the series, like this.
async fn show(apps: &[&App], uid: &str, expected: &[Shown]) {
    let all = async || {
        while apps.iter().any(|app| app.shown(uid) != expected) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    if tokio::time::timeout(PATIENCE, all()).await.is_err() {
        let shown: Vec<_> = apps.iter().map(|app| app.shown(uid)).collect();
        panic!("the computers show {shown:?}, and not {expected:?}");
    }
}

/// The answer of Dalia by mail.
fn answer(app: &App, uid: &str, start: i64, status: &str, lines: &str) -> String {
    let lines = format!(
        "{lines}ORGANIZER:mailto:{}\r\nATTENDEE;PARTSTAT={status}:mailto:{DALIA}\r\n",
        app.user
    );
    message("REPLY", uid, start, &lines)
}

/// The person invites two guests, moves the meeting on the other computer and deletes it. Only
/// Dalia's own answer counts, and no guest gets a mail twice.
#[tokio::test]
async fn cloudflare_a_meeting_from_the_invitation_to_the_end() {
    let Some((one, other)) = App::two().await else {
        return;
    };
    let both = [&one, &other];
    let start = tomorrow();
    let row = |start, status| [(start, "Planning".to_owned(), status)];
    let uid = &one.create("Planning", start, 1, &[DALIA, OMAR]);
    show(&both, uid, &row(start, GuestStatus::Unanswered)).await;
    for guest in [DALIA, OMAR] {
        let invitation = one.told(guest, uid, &["REQUEST"]).await;
        assert!(invitation.contains("SUMMARY:Planning"), "{invitation}");
    }

    let forged = format!("forged-{uid}");
    let no = answer(&one, uid, start, "DECLINED", "SEQUENCE:0\r\n");
    one.deliver(&forged, DALIA, "fail", &no).await;
    for app in both {
        let forged = app.taken(&forged).await;
        assert_eq!(forged.outcome, InvitationOutcome::NotVouched);
    }
    let own = format!("reply-{uid}");
    let yes = answer(&one, uid, start, "ACCEPTED", "SEQUENCE:0\r\n");
    one.deliver(&own, DALIA, "pass", &yes).await;
    for app in both {
        let own = app.taken(&own).await;
        assert!(own.outcome == InvitationOutcome::Answer && own.verified);
    }
    show(&both, uid, &row(start, GuestStatus::Yes)).await;
    let text = one.on_server(uid).await.unwrap();
    assert!(text.contains("PARTSTAT=ACCEPTED"), "{text}");
    assert!(!text.contains("PARTSTAT=DECLINED"), "{text}");

    let later = start + 2 * HOUR_MS;
    other.drag(&other.rows(uid)[0], later);
    for guest in [DALIA, OMAR] {
        let moved = one.told(guest, uid, &["REQUEST", "REQUEST"]).await;
        assert!(moved.contains(&utc(later)), "{moved}");
    }
    show(&both, uid, &row(later, GuestStatus::Yes)).await;

    one.delete(&one.rows(uid)[0], Scope::This);
    show(&both, uid, &[]).await;
    for guest in [DALIA, OMAR] {
        one.told(guest, uid, &["REQUEST", "REQUEST", "CANCEL"])
            .await;
    }
    assert_eq!(one.on_server(uid).await, None);
    one.engine.shutdown().await;
    other.engine.shutdown().await;
}

/// Boss invites the person, who says yes from the mail on one computer, and then cancels the meeting.
#[tokio::test]
async fn cloudflare_an_invitation_from_the_mail_to_the_end() {
    let Some((one, other)) = App::two().await else {
        return;
    };
    let both = [&one, &other];
    let start = tomorrow();
    let uid = &uuid();
    let from_boss = |method: &str, sequence: u8, status: &str| {
        let lines = format!(
            "SUMMARY:Kickoff\r\nSEQUENCE:{sequence}\r\n{status}ORGANIZER:mailto:{BOSS}\r\n\
             ATTENDEE;PARTSTAT=ACCEPTED:mailto:{BOSS}\r\n\
             ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:{}\r\n",
            one.user
        );
        message(method, uid, start, &lines)
    };
    let request = format!("request-{uid}");
    one.deliver(&request, BOSS, "pass", &from_boss("REQUEST", 0, ""))
        .await;
    let invitation = one.taken(&request).await;
    assert_eq!(invitation.outcome, InvitationOutcome::Taken);
    assert_eq!(one.on_server(uid).await, None, "only the answer writes it");
    let yes = one
        .engine
        .answer_invitation(one.account, invitation.id.unwrap(), Rsvp::Yes, uuid());
    yes.await.unwrap();
    let reply = one.told(BOSS, uid, &["REPLY"]).await;
    assert!(reply.contains("PARTSTAT=ACCEPTED"), "{reply}");
    for app in both {
        until("the meeting in the week", async || {
            let rows = app.rows(uid);
            (rows.first()?.details.response == Some(Rsvp::Yes)).then_some(())
        })
        .await;
    }
    let text = one.on_server(uid).await.unwrap();
    assert_eq!(text.matches("PARTSTAT=ACCEPTED").count(), 2, "{text}");

    let cancel = from_boss("CANCEL", 1, "STATUS:CANCELLED\r\n");
    one.deliver(&format!("cancel-{uid}"), BOSS, "pass", &cancel)
        .await;
    show(&both, uid, &[]).await;
    assert_eq!(one.on_server(uid).await, None);
    one.told(BOSS, uid, &["REPLY"]).await;
    one.engine.shutdown().await;
    other.engine.shutdown().await;
}

/// A series keeps the one date that the person moved: through the answers of a guest, the deletion of
/// another date, and on a computer that reads the calendar for the first time.
#[tokio::test]
async fn cloudflare_a_series_keeps_its_changed_date() {
    let Some((one, other)) = App::two().await else {
        return;
    };
    let both = [&one, &other];
    let start = tomorrow();
    let row = |start: i64, status| (start, "Standup".to_owned(), status);
    let mut dates: Vec<_> = (0..4)
        .map(|week| row(start + week * WEEK_MS, GuestStatus::Unanswered))
        .collect();
    let uid = &one.create("Standup", start, 4, &[DALIA]);
    show(&both, uid, &dates).await;
    one.told(DALIA, uid, &["REQUEST"]).await;

    let (second, later) = (start + WEEK_MS, start + WEEK_MS + 2 * HOUR_MS);
    other.drag(&other.rows(uid)[1], later);
    dates[1].0 = later;
    show(&both, uid, &dates).await;
    let moved = one.told(DALIA, uid, &["REQUEST", "REQUEST"]).await;
    let second = format!("RECURRENCE-ID:{}\r\n", utc(second));
    assert!(moved.contains(&second), "{moved}");

    // Yes to the series, and no to the date that moved.
    let yes = answer(&one, uid, start, "ACCEPTED", "SEQUENCE:0\r\n");
    let no = format!("SEQUENCE:1\r\n{second}");
    let no = answer(&one, uid, later, "DECLINED", &no);
    one.deliver(&format!("yes-{uid}"), DALIA, "pass", &yes)
        .await;
    for week in [0, 2, 3] {
        dates[week].2 = GuestStatus::Yes;
    }
    show(&both, uid, &dates).await;
    one.deliver(&format!("no-{uid}"), DALIA, "pass", &no).await;
    dates[1].2 = GuestStatus::No;
    show(&both, uid, &dates).await;

    one.delete(&one.rows(uid)[2], Scope::This);
    dates.remove(2);
    show(&both, uid, &dates).await;
    one.told(DALIA, uid, &["REQUEST", "REQUEST", "CANCEL"])
        .await;
    let text = one.on_server(uid).await.unwrap();
    assert_eq!(text.matches("BEGIN:VEVENT").count(), 2, "{text}");
    let new = App::start(one.origin.as_str()).await;
    show(&[&new], uid, &dates).await;

    other.delete(&other.rows(uid)[0], Scope::All);
    show(&[&one, &other, &new], uid, &[]).await;
    one.told(DALIA, uid, &["REQUEST", "REQUEST", "CANCEL", "CANCEL"])
        .await;
    for app in [one, other, new] {
        app.engine.shutdown().await;
    }
}
