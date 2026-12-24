//! `hyperbox-jmap` against the Cloudflare mailbox Worker (`services/mailbox`): its real request
//! handler on a local server, over fakes of R2 and the Durable Object. Without
//! `HYPERBOX_MAILBOX_SERVER` these tests do nothing.
//!
//! ```sh
//! eval "$(node services/mailbox/test/serve.ts up)"
//! cargo test -p hyperbox-jmap --test cloudflare
//! kill "$HYPERBOX_MAILBOX_PID"
//! ```
//!
//! The tests share one mailbox and run at the same time, so each one finds its own mail by a
//! subject that no other test and no earlier run has. Start a new server for each run: a mailbox
//! that holds the mail of earlier runs takes longer to read.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hyperbox_core::contract::model::{
    AccountId, Address, Draft, DraftAttachment, FlagChanges, Flags, FolderRole,
};
use hyperbox_core::contract::source::{
    Action, Applied, CALENDAR_PUSH, Change, Changes, MailSource, MailSubmission, PasswordSource,
    RemoteSummary, SentCopy, SyncCursor,
};
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_jmap::{Jmap, SignIn};
use serde_json::{Value, json};

struct Server {
    origin: String,
    session: String,
    user: String,
    password: String,
}

impl Server {
    fn from_env() -> Option<Self> {
        let var = |key: &str| std::env::var(key).ok();
        let Some(origin) = var("HYPERBOX_MAILBOX_SERVER") else {
            eprintln!(
                "no HYPERBOX_MAILBOX_SERVER: run `services/mailbox/test/serve.ts up` first; skipped"
            );
            return None;
        };
        Some(Self {
            origin,
            session: var("HYPERBOX_MAILBOX_SESSION")?,
            user: var("HYPERBOX_MAILBOX_USER")?,
            password: var("HYPERBOX_MAILBOX_PASSWORD")?,
        })
    }

    fn client(&self, password: &str) -> Jmap {
        let sign_in = SignIn::Password {
            user: self.user.clone(),
            password: Arc::new(Secret(password.to_owned())),
        };
        Jmap::routed(sign_in, &self.session, &[], &self.origin).unwrap()
    }

    /// One delivery by Email Routing.
    async fn deliver(&self, raw: impl Into<Vec<u8>>) {
        self.deliver_ago(0, raw).await;
    }

    /// A delivery that came `days` ago.
    async fn deliver_ago(&self, days: u32, raw: impl Into<Vec<u8>>) {
        let answer = reqwest::Client::new()
            .post(format!("{}/test/deliver?days={days}", self.origin))
            .body(raw.into())
            .send()
            .await
            .unwrap();
        assert!(answer.status().is_success(), "{}", answer.status());
    }

    /// The messages with `subject` that left through Email Sending.
    async fn left(&self, subject: &str) -> Vec<Value> {
        let answer = reqwest::get(format!("{}/test/left", self.origin))
            .await
            .unwrap();
        let left: Vec<Value> = serde_json::from_str(&answer.text().await.unwrap()).unwrap();
        left.into_iter()
            .filter(|l| {
                l["raw"].as_str().unwrap_or("").contains(subject) || l["mail"]["subject"] == subject
            })
            .collect()
    }

    /// The same, when there are `count` of them: the Worker sends some after its answer.
    async fn left_to(&self, subject: &str, count: usize) -> Vec<Value> {
        for _ in 0..100 {
            let left = self.left(subject).await;
            if left.len() >= count {
                return left;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("not all of them left: {:?}", self.left(subject).await);
    }

    /// A message of this mailbox as the app builds it.
    fn draft(&self, subject: &str, to: &[&str]) -> Draft {
        let address = |email: &str| Address {
            name: None,
            email: email.into(),
        };
        Draft {
            from: Some(Address {
                name: Some("Ada Müller".into()),
                email: self.user.clone(),
            }),
            to: to.iter().map(|t| address(t)).collect(),
            subject: subject.into(),
            text: "Café at 12".into(),
            ..Draft::default()
        }
    }
}

fn file(name: &str, mime_type: &str, data: &[u8], content_id: Option<&str>) -> DraftAttachment {
    DraftAttachment {
        name: name.into(),
        mime_type: mime_type.into(),
        data: data.to_vec(),
        content_id: content_id.map(Into::into),
    }
}

/// The iTIP message of an event, as the app attaches it.
fn invite(method: &str) -> DraftAttachment {
    let text = format!("BEGIN:VCALENDAR\r\nMETHOD:{method}\r\nEND:VCALENDAR\r\n");
    let kind = format!("text/calendar; method={method}");
    file("invite.ics", &kind, text.as_bytes(), None)
}

/// Who got a message that left as a raw send.
fn recipient(left: &Value) -> &str {
    left["recipients"][0].as_str().unwrap()
}

/// What comes after the header section.
fn body_of(raw: &[u8]) -> &[u8] {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    &raw[end + 4..]
}

/// The bytes of a try, with a Message-ID that is the same for each try of one subject.
fn built(draft: &Draft, date: i64) -> Vec<u8> {
    let name: String = draft
        .subject
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '.' })
        .take(100)
        .collect();
    hyperbox_mime::build(draft, date, &format!("{name}@example.com")).unwrap()
}

struct Secret(String);

impl PasswordSource for Secret {
    fn password(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

/// A subject of this test and this run only.
fn unique(name: &str) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    format!("{name} {}", now.as_nanos())
}

fn mail(subject: &str) -> String {
    let id = subject.replace(' ', ".");
    format!(
        "From: Sam <sam@example.com>\r\nTo: Ada <ada@example.com>\r\nSubject: {subject}\r\n\
         Date: Tue, 22 Dec 2026 09:00:00 +0000\r\nMessage-ID: <{id}@example.com>\r\n\
         MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
         --b\r\nContent-Type: text/plain; charset=utf-8\r\n\
         Content-Transfer-Encoding: quoted-printable\r\n\r\nCaf=C3=A9 at 12\r\n\
         --b\r\nContent-Type: text/plain; name=\"a.txt\"\r\n\
         Content-Disposition: attachment; filename=\"a.txt\"\r\n\r\nthe file\r\n--b--\r\n"
    )
}

fn subject_of(summary: &RemoteSummary) -> String {
    String::from_utf8_lossy(&summary.headers)
        .lines()
        .find_map(|l| l.strip_prefix("Subject: "))
        .unwrap_or_default()
        .to_owned()
}

/// The pages of a sync, one after the other.
struct Pages<'a> {
    jmap: &'a Jmap,
    cursor: Option<SyncCursor>,
    restarts: usize,
}

impl<'a> Pages<'a> {
    fn new(jmap: &'a Jmap, cursor: Option<SyncCursor>) -> Self {
        Self {
            jmap,
            cursor,
            restarts: 0,
        }
    }

    /// `None`: another test destroyed the Email that the page before ended at, so the first sync
    /// starts again, as in the app, and what the pages gave until now counts no more.
    async fn next(&mut self, limit: usize) -> Option<Changes> {
        match self.jmap.sync(self.cursor.as_ref(), limit).await {
            Err(Error::CursorExpired(_)) if self.cursor.as_ref().and_then(anchor).is_some() => {
                self.restarts += 1;
                assert!(self.restarts < 10, "the first sync never ends");
                self.cursor = None;
                None
            }
            page => {
                let page = page.unwrap();
                self.cursor = Some(page.cursor.clone());
                Some(page)
            }
        }
    }
}

/// Every change after `cursor`, in pages of `limit`, and the cursor after them.
async fn sync(jmap: &Jmap, cursor: Option<SyncCursor>, limit: usize) -> (Vec<Change>, SyncCursor) {
    let mut pages = Pages::new(jmap, cursor);
    let mut all = Vec::new();
    loop {
        let Some(page) = pages.next(limit).await else {
            all.clear();
            continue;
        };
        all.extend(page.changes);
        if !page.more {
            return (all, page.cursor);
        }
    }
}

/// The folders of each Email after `changes`, in the order that the app makes them.
fn folders_after(changes: Vec<Change>) -> BTreeMap<String, Vec<String>> {
    let mut mail = BTreeMap::new();
    for change in changes {
        match change {
            Change::Summary(s) => {
                mail.insert(s.remote_id, s.folders);
            }
            Change::Folders { remote_id, folders } => {
                // A change of an Email that the first sync did not give yet is of no use.
                mail.entry(remote_id).and_modify(|f| *f = folders);
            }
            Change::Deleted { remote_id } => {
                mail.remove(&remote_id);
            }
            _ => {}
        }
    }
    mail
}

/// The Email that a first sync's next page starts after.
fn anchor(cursor: &SyncCursor) -> Option<String> {
    let cursor: Value = serde_json::from_str(&cursor.0).unwrap();
    cursor["first"]["anchor"].as_str().map(str::to_owned)
}

fn summaries(changes: Vec<Change>) -> BTreeMap<String, RemoteSummary> {
    changes
        .into_iter()
        .filter_map(|c| match c {
            Change::Summary(s) => Some((subject_of(&s), s)),
            _ => None,
        })
        .collect()
}

/// The new Emails with `subject`, also two of them.
fn with_subject(changes: Vec<Change>, subject: &str) -> Vec<RemoteSummary> {
    changes
        .into_iter()
        .filter_map(|c| match c {
            Change::Summary(s) if subject_of(&s) == subject => Some(s),
            _ => None,
        })
        .collect()
}

async fn folder(jmap: &Jmap, role: FolderRole) -> String {
    let folders = jmap.folders().await.unwrap();
    let found = folders.iter().find(|f| f.role == Some(role));
    found
        .unwrap_or_else(|| panic!("no {role:?}"))
        .remote_id
        .clone()
}

#[tokio::test]
async fn cloudflare_signs_in_and_lists_the_folders() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    jmap.connect().await.unwrap();
    let folders = jmap.folders().await.unwrap();
    let got: Vec<_> = folders.iter().map(|f| (f.name.as_str(), f.role)).collect();
    assert_eq!(
        got,
        [
            ("Inbox", Some(FolderRole::Inbox)),
            ("Drafts", Some(FolderRole::Drafts)),
            ("Sent", Some(FolderRole::Sent)),
            ("Archive", Some(FolderRole::Archive)),
            ("Spam", Some(FolderRole::Spam)),
            ("Trash", Some(FolderRole::Trash)),
        ]
    );
}

#[tokio::test]
async fn cloudflare_refuses_a_wrong_password_as_auth() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client("not-the-password");
    for _ in 0..10 {
        assert!(matches!(jmap.connect().await, Err(Error::Auth(_))));
    }
    // Too many of them: this client waits, and the others sign in.
    let got = jmap.connect().await;
    assert!(
        matches!(got, Err(Error::Server { retry_after: Some(s), .. }) if s > 60),
        "{got:?}"
    );
    server.client(&server.password).connect().await.unwrap();
}

#[tokio::test]
async fn cloudflare_first_sync_pages_all_the_mail_and_reads_its_bodies() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let run = unique("First sync");
    for n in 0..7 {
        server.deliver(mail(&format!("{run} {n}"))).await;
    }
    let jmap = server.client(&server.password);
    let inbox = folder(&jmap, FolderRole::Inbox).await;
    let mail_now = summaries(sync(&jmap, None, 2).await.0);
    for n in 0..7 {
        let summary = &mail_now[&format!("{run} {n}")];
        assert_eq!(summary.folders, std::slice::from_ref(&inbox));
        assert_eq!(summary.flags, Flags::default());
        assert_eq!(summary.snippet, "Café at 12");
        assert!(summary.provider_thread.is_some() && summary.received.is_some());
    }
    assert!(jmap.sync_total().await.unwrap().unwrap() >= 7);
    let raw = mail(&format!("{run} 3"));
    let one = &mail_now[&format!("{run} 3")];
    assert_eq!(one.size, raw.len() as u64);
    assert_eq!(jmap.body(&one.remote_id).await.unwrap(), raw.as_bytes());
}

#[tokio::test]
async fn cloudflare_changes_bring_new_mail_flags_moves_and_trash() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let (_, cursor) = sync(&jmap, None, 50).await;
    let subject = unique("Changes");
    server.deliver(mail(&subject)).await;
    let (changes, cursor) = sync(&jmap, Some(cursor), 50).await;
    let new = summaries(changes).remove(&subject).unwrap();
    assert!(new.arrived);

    let id = new.remote_id;
    let (inbox, archive, trash) = (
        folder(&jmap, FolderRole::Inbox).await,
        folder(&jmap, FolderRole::Archive).await,
        folder(&jmap, FolderRole::Trash).await,
    );
    let flags = Action::SetFlags {
        remote_id: id.clone(),
        changes: FlagChanges {
            seen: Some(true),
            starred: Some(true),
            answered: Some(false),
        },
    };
    let archived = Action::Move {
        remote_id: id.clone(),
        add: vec![archive.clone()],
        remove: vec![inbox],
    };
    for action in [&flags, &archived] {
        assert_eq!(jmap.apply(action).await.unwrap(), Applied::Unchanged);
    }
    let (changes, _) = sync(&jmap, Some(cursor), 1).await;
    let want = Flags {
        seen: true,
        starred: true,
        ..Flags::default()
    };
    assert!(changes.contains(&Change::Flags {
        remote_id: id.clone(),
        flags: want
    }));
    assert!(changes.contains(&Change::Folders {
        remote_id: id.clone(),
        folders: vec![archive]
    }));

    let trashed = Action::Trash {
        remote_id: id.clone(),
    };
    jmap.apply(&trashed).await.unwrap();
    let now = jmap
        .recheck_members(&[id.clone(), "m999999999".into()])
        .await
        .unwrap();
    assert!(now.contains(&Change::Folders {
        remote_id: id,
        folders: vec![trash]
    }));
    assert!(now.contains(&Change::Deleted {
        remote_id: "m999999999".into()
    }));
    // A message that is gone has nothing left to change.
    let gone = Action::Trash {
        remote_id: "m999999999".into(),
    };
    assert_eq!(jmap.apply(&gone).await.unwrap(), Applied::Unchanged);
}

#[tokio::test]
async fn cloudflare_stores_a_copy_and_pages_its_folder() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let sent = folder(&jmap, FolderRole::Sent).await;
    let run = unique("Copy");
    let seen = Flags {
        seen: true,
        ..Flags::default()
    };
    for n in 0..3 {
        let raw = mail(&format!("{run} {n}"));
        jmap.append(&sent, raw.as_bytes(), seen).await.unwrap();
    }
    let mut subjects = Vec::new();
    let mut cursor = None;
    loop {
        let page = jmap.folder_page(&sent, cursor.as_ref(), 2).await.unwrap();
        for change in page.changes {
            let Change::Summary(s) = change else {
                panic!("a folder page has summaries only");
            };
            assert!(s.flags.seen);
            subjects.push(subject_of(&s));
        }
        if !page.more {
            break;
        }
        cursor = Some(page.cursor);
    }
    let want: Vec<String> = (0..3).rev().map(|n| format!("{run} {n}")).collect();
    subjects.retain(|s| s.starts_with(&run));
    assert_eq!(subjects, want);
}

#[tokio::test]
async fn cloudflare_reads_an_attachment() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let subject = unique("Attachment");
    server.deliver(mail(&subject)).await;
    let id = summaries(sync(&jmap, None, 50).await.0)[&subject]
        .remote_id
        .clone();
    assert_eq!(jmap.attachment(&id, "2").await.unwrap(), b"the file");
}

#[tokio::test]
async fn cloudflare_pushes_a_delivery_on_the_event_stream() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let watched = [folder(&jmap, FolderRole::Inbox).await];
    let count = AtomicUsize::new(0);
    let changed = |_: &str| {
        count.fetch_add(1, Ordering::SeqCst);
    };
    let watch = jmap.watch(&watched, &changed);
    let change = async {
        // The opening itself is one call; the other tests' changes can add more.
        while count.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
        let before = count.load(Ordering::SeqCst);
        server.deliver(mail(&unique("Pushed"))).await;
        for _ in 0..500 {
            if count.load(Ordering::SeqCst) > before {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    };
    tokio::select! {
        end = watch => panic!("the stream ended: {end:?}"),
        got = change => assert!(got, "no push in 5 s"),
    }
}

/// The stream says a change of the calendar, and mail that comes is none. No other test changes the
/// calendar of this mailbox; their mail comes at the same time.
#[tokio::test]
async fn cloudflare_pushes_a_change_of_the_calendar() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password).with_calendar_push();
    let watched = [folder(&jmap, FolderRole::Inbox).await];
    let (mail_count, calendar_count) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let changed = |what: &str| {
        let count = if what == CALENDAR_PUSH {
            &calendar_count
        } else {
            &mail_count
        };
        count.fetch_add(1, Ordering::SeqCst);
    };
    let reaches = async |count: &AtomicUsize, wanted: usize| {
        for _ in 0..500 {
            if count.load(Ordering::SeqCst) >= wanted {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("no push in 5 s");
    };
    let change = async {
        // The opening itself is one call for each.
        reaches(&calendar_count, 1).await;
        let before = mail_count.load(Ordering::SeqCst);
        server.deliver(mail(&unique("Pushed"))).await;
        reaches(&mail_count, before + 1).await;
        assert_eq!(calendar_count.load(Ordering::SeqCst), 1);
        let uid = unique("event").replace(' ', "-");
        let event = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
             DTSTART:20261222T120000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        let put = reqwest::Client::new()
            .put(format!(
                "{}/dav/calendars/calendar/{uid}.ics",
                server.origin
            ))
            .basic_auth(&server.user, Some(&server.password))
            .header("content-type", "text/calendar")
            .body(event);
        assert_eq!(put.send().await.unwrap().status(), 201);
        reaches(&calendar_count, 2).await;
    };
    tokio::select! {
        end = jmap.watch(&watched, &changed) => panic!("the stream ended: {end:?}"),
        () = change => {}
    }
}

#[tokio::test]
async fn cloudflare_sends_once_and_keeps_the_sent_copy() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let (_, cursor) = sync(&jmap, None, 50).await;
    let subject = unique("Sent");
    let draft = server.draft(&subject, &["lina@example.com"]);
    let sent = jmap
        .send(&built(&draft, 1_797_930_000), None)
        .await
        .unwrap();
    assert!(matches!(sent, SentCopy::ServerKept(Some(_))), "{sent:?}");
    // A later try of the same message, with another Date.
    let again = jmap
        .send(&built(&draft, 1_797_930_060), None)
        .await
        .unwrap();
    // The copy gets a new id when another test's sync reads it in the middle of the send.
    let SentCopy::ServerKept(Some(id)) = &again else {
        panic!("{again:?}");
    };
    let left = server.left(&subject).await;
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0]["recipients"], json!(["lina@example.com"]));

    let copy = summaries(sync(&jmap, Some(cursor), 50).await.0)
        .remove(&subject)
        .unwrap();
    assert_eq!(&copy.remote_id, id);
    assert_eq!(copy.folders, [folder(&jmap, FolderRole::Sent).await]);
    assert!(copy.flags.seen && !copy.flags.draft);
    let body = String::from_utf8(jmap.body(id).await.unwrap()).unwrap();
    assert!(
        body.contains(&format!(
            "Message-ID: {}\r\n",
            left[0]["id"].as_str().unwrap()
        )),
        "{body}"
    );
}

#[tokio::test]
async fn cloudflare_sends_to_several_people_with_files_and_a_hidden_recipient() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let subject = unique("Several");
    let draft = Draft {
        bcc: server.draft("", &["blind@example.com"]).to,
        html: Some("<p>Café <img src=\"cid:pic@example.com\"></p>".into()),
        in_reply_to: Some("q@example.com".into()),
        references: vec!["p@example.com".into(), "q@example.com".into()],
        attachments: vec![
            file("pic.png", "image/png", b"file", Some("pic@example.com")),
            file(
                "Grüße aus Köln, der ganze Bericht des Jahres.pdf",
                "application/pdf",
                b"file",
                None,
            ),
        ],
        ..server.draft(&subject, &["lina@example.com", "omar@example.com"])
    };
    jmap.send(&built(&draft, 1_797_930_000), None)
        .await
        .unwrap();
    let left = server.left(&subject).await;
    assert_eq!(left.len(), 1, "{left:?}");
    let mail = &left[0]["mail"];
    assert_eq!(
        mail["from"],
        json!({ "name": "Ada Müller", "email": server.user })
    );
    assert_eq!(mail["to"], json!(["lina@example.com", "omar@example.com"]));
    assert_eq!(mail["bcc"], json!(["blind@example.com"]));
    assert_eq!(mail["text"].as_str().unwrap().trim_end(), draft.text);
    assert_eq!(
        mail["html"].as_str().unwrap().trim_end(),
        draft.html.unwrap()
    );
    assert_eq!(
        mail["headers"],
        json!({ "In-Reply-To": "<q@example.com>", "References": "<p@example.com> <q@example.com>" })
    );
    let files: Vec<_> = mail["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["filename"].as_str().unwrap(),
                a["disposition"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        files,
        [
            ("pic.png", "inline"),
            (
                "Grüße aus Köln, der ganze Bericht des Jahres.pdf",
                "attachment"
            ),
        ]
    );
}

#[tokio::test]
async fn cloudflare_send_errors_say_whether_the_message_may_have_left() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let error = async |fault: &str, to: &[&str]| {
        let subject = unique(&format!("Error [{fault}]"));
        let error = jmap
            .send(&built(&server.draft(&subject, to), 1_797_930_000), None)
            .await
            .unwrap_err();
        (error, server.left(&subject).await.len())
    };
    for to in [
        &["lina@example.com"][..],
        &["lina@example.com", "omar@example.com"],
    ] {
        let got = error("before E_RATE_LIMIT_EXCEEDED", to).await;
        assert!(matches!(got, (Error::Server { .. }, 0)), "{got:?}");
        let got = error("before E_RECIPIENT_SUPPRESSED", to).await;
        assert!(matches!(got, (Error::Rejected(_), 0)), "{got:?}");
        let got = error("after E_INTERNAL_SERVER_ERROR", to).await;
        assert!(matches!(got, (Error::SendUnconfirmed, 1)), "{got:?}");
    }
}

#[tokio::test]
async fn cloudflare_first_sync_is_exact_while_mail_comes_and_goes() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let run = unique("Race");
    for n in 0..8 {
        server.deliver(mail(&format!("{run} {n}"))).await;
    }
    let all = summaries(sync(&jmap, None, 50).await.0);
    let id = |n: usize| all[&format!("{run} {n}")].remote_id.clone();

    // Another device. Between its first pages, mail comes, moves and is destroyed on both sides of
    // the place where it reads.
    let device = server.client(&server.password);
    let mut pages = Pages::new(&device, None);
    let mut changes = Vec::new();
    let mut round = 0;
    loop {
        let Some(page) = pages.next(2).await else {
            changes.clear();
            continue;
        };
        changes.extend(page.changes);
        if round < 3 {
            server.deliver(mail(&format!("{run} new {round}"))).await;
            let at = anchor(&page.cursor);
            let gone = [7, 0, 5].map(id)[round].clone();
            if at.as_ref() != Some(&gone) {
                jmap.destroy(&[gone]).await.unwrap();
            }
            let trashed = Action::Trash {
                remote_id: [6, 1, 4].map(id)[round].clone(),
            };
            jmap.apply(&trashed).await.unwrap();
            round += 1;
        }
        if !page.more {
            break;
        }
    }

    let now = summaries(sync(&jmap, None, 50).await.0);
    let got = folders_after(changes);
    let mine: BTreeMap<_, _> = now
        .into_iter()
        .filter(|(subject, _)| subject.starts_with(&run))
        .map(|(_, s)| (s.remote_id, s.folders))
        .collect();
    assert!(mine.len() >= 8, "{mine:?}");
    for (id, folders) in &mine {
        assert_eq!(got.get(id), Some(folders), "{id}");
    }
    for id in (0..8).map(id).filter(|id| !mine.contains_key(id)) {
        assert!(!got.contains_key(&id), "{id} is destroyed");
    }
}

#[tokio::test]
async fn cloudflare_a_cursor_with_no_place_expires() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let subject = unique("Anchor");
    server.deliver(mail(&subject)).await;
    let mut pages = Pages::new(&jmap, None);
    let (id, cursor) = loop {
        let Some(page) = pages.next(1).await else {
            continue;
        };
        if let Some(found) = summaries(page.changes).remove(&subject) {
            break (found.remote_id, page.cursor);
        }
    };
    assert_eq!(anchor(&cursor).as_ref(), Some(&id));
    jmap.destroy(std::slice::from_ref(&id)).await.unwrap();
    // Gone already is a success too.
    jmap.destroy(&[id]).await.unwrap();
    let got = jmap.sync(Some(&cursor), 1).await;
    assert!(matches!(got, Err(Error::CursorExpired(_))), "{got:?}");

    // A state of a mailbox that was deleted and made again, and one that is not reached yet.
    let (_, cursor) = sync(&jmap, None, 200).await;
    let mut state: Value = serde_json::from_str(&cursor.0).unwrap();
    let own = state["email"].as_str().unwrap().to_owned();
    let (store, _) = own.split_once('-').unwrap();
    for other in ["00000000-1".to_owned(), format!("{store}-999999999")] {
        state["email"] = json!(other);
        let got = jmap.sync(Some(&SyncCursor(state.to_string())), 50).await;
        assert!(
            matches!(got, Err(Error::CursorExpired(_))),
            "{other}: {got:?}"
        );
    }
}

#[tokio::test]
async fn cloudflare_a_window_and_the_older_mail_are_all_the_mail_once() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let run = unique("Window");
    for days in [0, 10, 29, 31, 40, 400] {
        let raw = mail(&format!("{run} {days}"));
        server.deliver_ago(days, raw).await;
    }
    let jmap = server.client(&server.password).with_window(30);
    let mine = |changes: Vec<Change>| -> Vec<String> {
        let of_run = |s: String| s.strip_prefix(&format!("{run} ")).map(str::to_owned);
        changes
            .iter()
            .filter_map(|c| match c {
                Change::Summary(s) => of_run(subject_of(s)),
                _ => None,
            })
            .collect()
    };
    // Newest first, each one once.
    assert_eq!(mine(sync(&jmap, None, 3).await.0), ["0", "10", "29"]);
    let (mut older, mut cursor) = (Vec::new(), None);
    loop {
        let page = jmap.older(cursor.as_ref(), 2).await.unwrap();
        older.extend(page.changes);
        if !page.more {
            break;
        }
        cursor = Some(page.cursor);
    }
    assert_eq!(mine(older), ["31", "40", "400"]);
}

/// One Email that the client cannot read would stop the sync of the whole mailbox.
#[tokio::test]
async fn cloudflare_hostile_mail_syncs_and_keeps_its_bytes() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let (_, cursor) = sync(&jmap, None, 200).await;
    let run = unique("hostile");
    let every: Vec<u8> = (0..=255).collect();
    let hostile: Vec<Vec<u8>> = vec![
        // No header section, no body, and nothing at all.
        [b"\r\n", run.as_bytes()].concat(),
        format!("Subject: {run} no body").into_bytes(),
        Vec::new(),
        // Old one-byte text, every byte value, and line ends of LF only.
        [
            b"Subject: Caf\xe9 ",
            run.as_bytes(),
            b"\r\n\r\ncaf\xe9 \xff",
        ]
        .concat(),
        [
            b"Subject: ",
            &every[..],
            b"\r\nX: ",
            run.as_bytes(),
            b"\r\n\r\n",
            &every[..],
        ]
        .concat(),
        format!("Subject: {run} lf\nTo: a\n\nline\n.\nline\n").into_bytes(),
        // Half of a character by an entity, and a field that looks like the end of the section.
        format!(
            "Subject: {run}\r\n \r\n\t\r\nBad Name: x\r\n: x\r\nContent-Type: text/html\r\n\r\n\
             <p>&#xD83D; &#55357; &#0; &#x110000;</p>"
        )
        .into_bytes(),
        // Past every limit of the header section and of the nesting.
        format!(
            "Subject: {run} many\r\nReferences:{}\r\n{}\r\nbody",
            " <a@example.com>".repeat(20_000),
            "X-Long: \u{1f600}\r\n".repeat(9_000)
        )
        .into_bytes(),
        format!(
            "Subject: {run} deep\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n{}",
            "--b\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n".repeat(3_000)
        )
        .into_bytes(),
    ];
    for raw in &hostile {
        server.deliver(raw.clone()).await;
    }
    let (changes, _) = sync(&jmap, Some(cursor), 4).await;
    let mut new: Vec<RemoteSummary> = Vec::new();
    for change in changes {
        if let Change::Summary(s) = change {
            assert!(s.headers.ends_with(b"\r\n"), "{:?}", s.headers);
            new.push(s);
        }
    }
    for (n, raw) in hostile.iter().enumerate() {
        let mut found = false;
        for s in new.iter().filter(|s| s.size == raw.len() as u64) {
            found |= jmap.body(&s.remote_id).await.unwrap() == *raw;
        }
        assert!(found, "message {n}");
    }
}

#[tokio::test]
async fn cloudflare_keeps_a_large_message_and_each_byte_of_its_files() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let (_, cursor) = sync(&jmap, None, 200).await;
    let subject = unique("Large");
    let mut draft = server.draft(&subject, &["ada@example.com"]);
    let data: Vec<u8> = (0..12_000_000_u32)
        .map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    draft.attachments = vec![file("all.bin", "application/octet-stream", &data, None)];
    let raw = built(&draft, 1_797_930_000);
    server.deliver(raw.clone()).await;
    let new = summaries(sync(&jmap, Some(cursor), 50).await.0)
        .remove(&subject)
        .unwrap();
    assert_eq!(new.size, raw.len() as u64);
    assert!(jmap.body(&new.remote_id).await.unwrap() == raw);
    assert!(jmap.attachment(&new.remote_id, "2").await.unwrap() == data);
}

/// The answer is lost after the message left: the client cannot know, and the person tries again.
#[tokio::test]
async fn cloudflare_a_cut_answer_is_unconfirmed_and_the_next_try_sends_nothing() {
    let Some(server) = Server::from_env() else {
        return;
    };
    for to in [
        &["lina@example.com"][..],
        &["lina@example.com", "omar@example.com"],
    ] {
        let jmap = server.client(&server.password);
        let (_, cursor) = sync(&jmap, None, 200).await;
        let subject = unique("Cut [cut]");
        let draft = server.draft(&subject, to);
        let got = jmap.send(&built(&draft, 1_797_930_000), None).await;
        assert!(matches!(got, Err(Error::SendUnconfirmed)), "{got:?}");
        assert_eq!(server.left(&subject).await.len(), 1);

        // The app was started again meanwhile, and builds the message with another Date.
        let again = server.client(&server.password);
        let sent = again.send(&built(&draft, 1_797_930_900), None).await;
        let Ok(SentCopy::ServerKept(Some(id))) = sent else {
            panic!("{sent:?}");
        };
        assert_eq!(server.left(&subject).await.len(), 1);
        let copies = with_subject(sync(&jmap, Some(cursor), 50).await.0, &subject);
        assert_eq!(copies.len(), 1, "{copies:?}");
        assert_eq!(copies[0].remote_id, id);
        assert_eq!(copies[0].folders, [folder(&jmap, FolderRole::Sent).await]);
    }
}

/// A client reads the header of an Email once. One that synced the draft in the middle of the send
/// must still get the Message-ID that the message left with: a reply to it names that one.
#[tokio::test]
async fn cloudflare_a_sync_during_a_send_ends_with_the_message_id_that_left() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let (sender, other) = (
        server.client(&server.password),
        server.client(&server.password),
    );
    let (_, cursor) = sync(&other, None, 200).await;
    let subject = unique("Read [slow]");
    let raw = built(
        &server.draft(&subject, &["lina@example.com"]),
        1_797_930_000,
    );
    let during = async {
        let mut cursor = cursor;
        // The draft is there from before the message leaves, a second later.
        for _ in 0..90 {
            let (changes, next) = sync(&other, Some(cursor), 50).await;
            cursor = next;
            if let Some(draft) = with_subject(changes, &subject).pop() {
                return (draft, cursor);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the draft did not show");
    };
    let (sent, (draft, cursor)) = tokio::join!(sender.send(&raw, None), during);
    sent.unwrap();
    assert!(draft.flags.draft);

    let (changes, _) = sync(&other, Some(cursor), 50).await;
    let gone = changes
        .iter()
        .any(|c| matches!(c, Change::Deleted { remote_id } if *remote_id == draft.remote_id));
    assert!(gone, "{changes:?}");
    let copies = with_subject(changes, &subject);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(copies[0].folders, [folder(&other, FolderRole::Sent).await]);
    let left = server.left(&subject).await;
    let field = format!("Message-ID: {}\r\n", left[0]["id"].as_str().unwrap());
    let headers = String::from_utf8_lossy(&copies[0].headers);
    assert!(headers.contains(&field), "{headers}");
}

#[tokio::test]
async fn cloudflare_two_devices_that_send_one_message_send_it_once() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let (one, two) = (
        server.client(&server.password),
        server.client(&server.password),
    );
    let (_, cursor) = sync(&one, None, 200).await;
    let subject = unique("Twice [slow]");
    let draft = server.draft(&subject, &["lina@example.com", "omar@example.com"]);
    let (first, second) = (built(&draft, 1_797_930_000), built(&draft, 1_797_930_060));
    let (a, b) = tokio::join!(one.send(&first, None), two.send(&second, None));
    // The one that came second does not know the end of the first.
    let ended = [&a, &b];
    let sent = ended.iter().filter(|r| r.is_ok()).count();
    let unconfirmed = ended
        .iter()
        .filter(|r| matches!(r, Err(Error::SendUnconfirmed)))
        .count();
    assert_eq!((sent, unconfirmed), (1, 1), "{a:?} {b:?}");
    assert_eq!(server.left(&subject).await.len(), 1);
    let copies = with_subject(sync(&one, Some(cursor), 50).await.0, &subject);
    assert_eq!(copies.len(), 1, "{copies:?}");
}

/// After an end that nobody knows, only the person can send again; the draft of the first try goes.
#[tokio::test]
async fn cloudflare_a_new_try_after_an_unknown_end_sends_and_leaves_one_copy() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let (_, cursor) = sync(&jmap, None, 200).await;
    let subject = unique("Unknown [after E_DELIVERY_FAILED]");
    let draft = server.draft(&subject, &["lina@example.com"]);
    let raw = built(&draft, 1_797_930_000);
    let got = jmap.send(&raw, None).await;
    assert!(matches!(got, Err(Error::SendUnconfirmed)), "{got:?}");
    let (changes, cursor) = sync(&jmap, Some(cursor), 50).await;
    let tried = with_subject(changes, &subject).remove(0);
    assert!(tried.flags.draft);
    assert_eq!(tried.folders, [folder(&jmap, FolderRole::Drafts).await]);

    let got = jmap.send(&raw, None).await;
    assert!(matches!(got, Err(Error::SendUnconfirmed)), "{got:?}");
    assert_eq!(server.left(&subject).await.len(), 2);
    let (changes, _) = sync(&jmap, Some(cursor), 50).await;
    assert!(
        changes.contains(&Change::Deleted {
            remote_id: tried.remote_id
        }),
        "{changes:?}"
    );
    assert_eq!(with_subject(changes, &subject).len(), 1);
}

#[tokio::test]
async fn cloudflare_a_refused_message_leaves_no_draft_and_can_be_sent_later() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let (_, cursor) = sync(&jmap, None, 200).await;
    let subject = unique("Refused");
    let mut draft = server.draft(&subject, &["lina@example.com", "omar@example.com"]);
    // A signed message has no form that goes to several people.
    let raw = String::from_utf8(built(&draft, 1_797_930_000)).unwrap();
    let signed = raw.replace("Content-Type: text/plain", "Content-Type: multipart/signed");
    assert_ne!(raw, signed);
    let got = jmap.send(signed.as_bytes(), None).await;
    assert!(matches!(got, Err(Error::Rejected(_))), "{got:?}");
    assert_eq!(server.left(&subject).await.len(), 0);
    let (changes, cursor) = sync(&jmap, Some(cursor), 50).await;
    assert_eq!(with_subject(changes, &subject), []);

    draft.to.truncate(1);
    jmap.send(&built(&draft, 1_797_930_060), None)
        .await
        .unwrap();
    assert_eq!(server.left(&subject).await.len(), 1);
    let (changes, _) = sync(&jmap, Some(cursor), 50).await;
    assert_eq!(with_subject(changes, &subject).len(), 1);
}

#[tokio::test]
async fn cloudflare_an_answer_to_a_sent_message_is_in_its_thread() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let (_, cursor) = sync(&jmap, None, 200).await;
    let subject = unique("Question");
    let draft = server.draft(&subject, &["lina@example.com"]);
    jmap.send(&built(&draft, 1_797_930_000), None)
        .await
        .unwrap();
    let left = server.left(&subject).await;
    let answer = mail(&format!("Re: {subject}")).replace(
        "MIME-Version",
        &format!(
            "In-Reply-To: {}\r\nMIME-Version",
            left[0]["id"].as_str().unwrap()
        ),
    );
    server.deliver(answer).await;
    let new = summaries(sync(&jmap, Some(cursor), 50).await.0);
    let (sent, answer) = (&new[&subject], &new[&format!("Re: {subject}")]);
    assert!(sent.provider_thread.is_some());
    assert_eq!(sent.provider_thread, answer.provider_thread);
}

/// An invitation goes to each guest as the app built it. The client has its answer after the first
/// one, and one Sent copy; the answers of all the guests are in its thread.
#[tokio::test]
async fn cloudflare_an_invitation_goes_to_each_guest_as_it_is() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let (_, cursor) = sync(&jmap, None, 200).await;
    let subject = unique("Invitation");
    let guests = ["lina@example.com", "omar@example.com", "zoe@example.com"];
    let mut draft = server.draft(&subject, &guests);
    draft.attachments = vec![invite("REQUEST")];
    let raw = built(&draft, 1_797_930_000);
    let sent = jmap.send(&raw, None).await.unwrap();
    let left = server.left_to(&subject, guests.len()).await;
    let to: Vec<&str> = left.iter().map(recipient).collect();
    assert_eq!(to, guests);
    for one in &left {
        let bytes: Vec<u8> = one["raw"]
            .as_str()
            .unwrap()
            .chars()
            .map(|c| u8::try_from(u32::from(c)).unwrap())
            .collect();
        assert_eq!(body_of(&bytes), body_of(&raw));
    }
    // The same message again: everybody has it.
    let again = jmap.send(&built(&draft, 1_797_930_060), None).await;
    assert!(
        matches!(again, Ok(SentCopy::ServerKept(Some(_)))),
        "{sent:?} {again:?}"
    );

    for (n, one) in left.iter().enumerate() {
        let id = one["id"].as_str().unwrap();
        let answer = mail(&format!("{subject} answer {n}")).replace(
            "MIME-Version",
            &format!("In-Reply-To: {id}\r\nMIME-Version"),
        );
        server.deliver(answer).await;
    }
    let new = summaries(sync(&jmap, Some(cursor), 50).await.0);
    let copy = &new[&subject];
    let field = format!("Message-ID: {}\r\n", left[0]["id"].as_str().unwrap());
    assert!(String::from_utf8_lossy(&copy.headers).contains(&field));
    assert!(copy.provider_thread.is_some());
    for n in 0..guests.len() {
        let answer = &new[&format!("{subject} answer {n}")];
        assert_eq!(answer.provider_thread, copy.provider_thread, "{n}");
    }
    assert_eq!(server.left(&subject).await.len(), guests.len());
}

/// A guest that did not get the invitation is named in one mail in the Inbox. The app must not take
/// that mail for an answer, so it is an Automated Message.
#[tokio::test]
async fn cloudflare_the_person_hears_which_guest_did_not_get_the_invitation() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    for (fault, word) in [
        ("before E_RECIPIENT_SUPPRESSED", "refused"),
        ("after E_INTERNAL_SERVER_ERROR", "Nobody knows"),
    ] {
        let (_, cursor) = sync(&jmap, None, 200).await;
        let subject = unique("Guest");
        let mut draft = server.draft(&subject, &["lina@example.com", "omar@example.com"]);
        draft.text = format!("[{fault} omar@example.com]");
        draft.attachments = vec![invite("CANCEL")];
        let started = Instant::now();
        jmap.send(&built(&draft, 1_797_930_000), None)
            .await
            .unwrap();
        let inbox = folder(&jmap, FolderRole::Inbox).await;
        let (mut new, mut cursor) = (Vec::new(), cursor);
        let is_copy = |s: &&RemoteSummary| subject_of(s) == subject;
        let notices = loop {
            let (changes, next) = sync(&jmap, Some(cursor), 50).await;
            cursor = next;
            new.extend(changes.into_iter().filter_map(|c| match c {
                Change::Summary(s) => Some(s),
                _ => None,
            }));
            let copy = new.iter().find(is_copy).unwrap();
            let in_thread = new
                .iter()
                .filter(|s| s.provider_thread == copy.provider_thread && !is_copy(s));
            let notices: Vec<_> = in_thread.cloned().collect();
            if !notices.is_empty() {
                break notices;
            }
            assert!(started.elapsed() < Duration::from_secs(10), "no notice");
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        let [notice] = &notices[..] else {
            panic!("{notices:?}");
        };
        assert_eq!(notice.folders, [inbox]);
        assert!(!notice.flags.seen && !notice.flags.draft);
        let raw = jmap.body(&notice.remote_id).await.unwrap();
        let (meta, _) = hyperbox_mime::parse(&raw, AccountId(1), "m1", None).unwrap();
        assert!(meta.automated);
        assert_eq!(
            meta.subject,
            format!("Your message may not have reached everyone: {subject}")
        );
        let body = String::from_utf8(raw).unwrap();
        assert!(body.contains(word), "{body}");
        assert!(body.contains("- omar@example.com\r\n"), "{body}");
        assert!(!body.contains("- lina@example.com"), "{body}");
    }
}

/// Nobody knows if the first guest got it. The person sends it again, and the others get it, also
/// when that guest never has another end.
#[tokio::test]
async fn cloudflare_one_guest_does_not_keep_the_invitation_from_the_others() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let subject = unique("First guest");
    let guests = ["lina@example.com", "omar@example.com", "zoe@example.com"];
    let mut draft = server.draft(&subject, &guests);
    draft.text = "[before E_DELIVERY_FAILED lina@example.com]".into();
    draft.attachments = vec![invite("REQUEST")];
    let raw = built(&draft, 1_797_930_000);
    let first = jmap.send(&raw, None).await;
    assert!(matches!(first, Err(Error::SendUnconfirmed)), "{first:?}");
    assert!(server.left(&subject).await.is_empty());
    jmap.send(&raw, None).await.unwrap();
    let left = server.left_to(&subject, 2).await;
    let to: Vec<&str> = left.iter().map(recipient).collect();
    assert_eq!(to, guests[1..]);
}

/// What the app builds goes to one person byte for byte, and to several with the same content.
#[tokio::test]
async fn cloudflare_the_same_content_goes_to_one_and_to_several() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let jmap = server.client(&server.password);
    let every: Vec<u8> = (0..=255).cycle().take(5_000).collect();
    let eml = mail("Forwarded").into_bytes();
    let content = Draft {
        text: "Hello,\n\nCafé at 12 😀\n> quoted  \n.\nFrom here\n-- \nAda".into(),
        html: Some(format!(
            "<p>Café 😀 = \"x\"</p><p>{}</p><img src=\"cid:pic@example.com\">",
            "long ".repeat(400)
        )),
        attachments: vec![
            file("pic.png", "image/png", &every, Some("pic@example.com")),
            file("all bytes.bin", "application/octet-stream", &every, None),
            file("notes.txt", "text/plain", "é\nline\n".as_bytes(), None),
            file("mail.eml", "message/rfc822", &eml, None),
            file("empty.txt", "text/plain", b"", None),
        ],
        ..Draft::default()
    };

    let subject = unique("One");
    let draft = Draft {
        attachments: content.attachments.clone(),
        html: content.html.clone(),
        text: content.text.clone(),
        ..server.draft(&subject, &["lina@example.com"])
    };
    let raw = built(&draft, 1_797_930_000);
    jmap.send(&raw, None).await.unwrap();
    let left = server.left(&subject).await;
    // One character is one byte.
    let bytes: Vec<u8> = left[0]["raw"]
        .as_str()
        .unwrap()
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap())
        .collect();
    assert_eq!(body_of(&bytes), body_of(&raw));
    let copy = with_subject(sync(&jmap, None, 200).await.0, &subject).remove(0);
    let stored = jmap.body(&copy.remote_id).await.unwrap();
    assert_eq!(body_of(&stored), body_of(&raw));

    let subject = format!("{} Grüße, 😀 {}", unique("Several"), "long ".repeat(30));
    let subject = subject.trim();
    let named = |name: &str, email: &str| Address {
        name: Some(name.into()),
        email: email.into(),
    };
    let draft = Draft {
        to: vec![
            named("Haddad, Lina", "lina@example.com"),
            named("Zoë \"Z\" Müller, Dr.", "zoe@example.com"),
        ],
        cc: vec![named("Omar", "omar@example.com")],
        reply_to: vec![named("Team, Ada", "team@example.com")],
        references: (0..100)
            .map(|n| format!("{n}.{}@example.com", "r".repeat(40)))
            .collect(),
        in_reply_to: Some("99@example.com".into()),
        ..Draft {
            subject: subject.into(),
            from: server.draft("", &[]).from,
            ..content
        }
    };
    jmap.send(&built(&draft, 1_797_930_000), None)
        .await
        .unwrap();
    let left = server.left(subject).await;
    assert_eq!(left.len(), 1, "{left:?}");
    let mail = &left[0]["mail"];
    assert_eq!(
        mail["to"],
        json!([
            { "name": "Haddad, Lina", "email": "lina@example.com" },
            { "name": "Zoë \"Z\" Müller, Dr.", "email": "zoe@example.com" },
        ])
    );
    assert_eq!(
        mail["cc"],
        json!([{ "name": "Omar", "email": "omar@example.com" }])
    );
    assert!(mail["bcc"].is_null());
    assert_eq!(
        mail["replyTo"],
        json!({ "name": "Team, Ada", "email": "team@example.com" })
    );
    let refs = mail["headers"]["References"].as_str().unwrap();
    assert!(refs.len() <= 2048 && refs.starts_with("<0.") && refs.contains("<99."));
    let text = |key: &str| {
        mail[key]
            .as_str()
            .unwrap()
            .replace("\r\n", "\n")
            .trim_end_matches('\n')
            .to_owned()
    };
    assert_eq!(text("text"), draft.text);
    assert_eq!(text("html"), draft.html.unwrap());
    let files = mail["attachments"].as_array().unwrap();
    assert_eq!(files.len(), draft.attachments.len());
    for (got, want) in files.iter().zip(&draft.attachments) {
        let bytes: Vec<u8> = got["content"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b.as_u64().unwrap() as u8)
            .collect();
        assert!(bytes == want.data, "{}: {} bytes", want.name, bytes.len());
        assert_eq!(got["filename"], want.name);
        assert_eq!(got["contentId"].as_str(), want.content_id.as_deref());
    }
}

/// Every kind of change calls the app, also while two devices listen.
#[tokio::test]
async fn cloudflare_pushes_a_change_of_one_device_to_the_other() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let (jmap, other) = (
        server.client(&server.password),
        server.client(&server.password),
    );
    let subject = unique("Pushed flag");
    server.deliver(mail(&subject)).await;
    let id = summaries(sync(&jmap, None, 200).await.0)[&subject]
        .remote_id
        .clone();
    let watched = [folder(&other, FolderRole::Inbox).await];
    let (_, cursor) = sync(&other, None, 200).await;
    let pushed = tokio::sync::Notify::new();
    let changed = |_: &str| pushed.notify_one();
    let listen = async {
        // The app syncs at each call, and finds the flag at one of them.
        let mut cursor = cursor;
        loop {
            pushed.notified().await;
            let (changes, next) = sync(&other, Some(cursor), 50).await;
            cursor = next;
            let starred = |c: &Change| matches!(c, Change::Flags { remote_id, flags } if *remote_id == id && flags.starred);
            if changes.iter().any(starred) {
                return;
            }
        }
    };
    let star = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let flags = Action::SetFlags {
            remote_id: id.clone(),
            changes: FlagChanges {
                starred: Some(true),
                ..FlagChanges::default()
            },
        };
        jmap.apply(&flags).await.unwrap();
    };
    let heard = async { tokio::join!(listen, star) };
    tokio::select! {
        end = other.watch(&watched, &changed) => panic!("the stream ended: {end:?}"),
        got = tokio::time::timeout(Duration::from_secs(20), heard) => assert!(got.is_ok(), "no push"),
    }
}
