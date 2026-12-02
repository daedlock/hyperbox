use std::collections::HashMap;
use std::sync::Arc;

use hyperbox_caldav::{CalDav, Calendar, Deleted, Href, Object, Put, Scheduling, Written};
use hyperbox_conformance::caldav::{Collection, FakeCalDav, ServerQuirks, event};
use hyperbox_core::contract::{Error, Result};

use crate::{client, discover};

const FASTMAIL: &str = "lina@fastmail.com";
const ICLOUD: &str = "lina@icloud.com";
const GENERIC: &str = "lina@example.com";
const PERSONAL: &str = "personal/";
const UID: &str = "a1b2@example.com";
/// The name the client writes to.
const SENT: &str = "a1b2%40example.com.ics";
/// The name the server keeps and lists: it decodes the request path.
const NAME: &str = "a1b2@example.com.ics";

/// A change to the fake server that hides its principal, by the case it shows.
type Breaks = fn(&mut hyperbox_conformance::caldav::DavState);

struct Account {
    fake: Arc<FakeCalDav>,
    caldav: CalDav,
    calendars: Vec<Calendar>,
    host: &'static str,
}

impl Account {
    async fn fastmail() -> Self {
        Self::fastmail_with(|_| {}).await
    }

    async fn fastmail_with(quirks: impl FnOnce(&mut ServerQuirks)) -> Self {
        let fake = FakeCalDav::fastmail(FASTMAIL).await;
        fake.edit("caldav.fastmail.com", PERSONAL, |c| quirks(&mut c.quirks));
        Self::new(fake, FASTMAIL, "caldav.fastmail.com").await
    }

    async fn icloud() -> Self {
        let fake = FakeCalDav::icloud(ICLOUD).await;
        Self::new(fake, ICLOUD, "p34-caldav.icloud.com").await
    }

    async fn generic() -> Self {
        let fake = FakeCalDav::self_hosted(GENERIC).await;
        Self::new(fake, GENERIC, "dav.example.com").await
    }

    async fn new(fake: FakeCalDav, address: &str, host: &'static str) -> Self {
        let fake = Arc::new(fake);
        let service = discover(&fake, address).await;
        let caldav = client(&fake, address, &service);
        let calendars = caldav.calendars().await.unwrap();
        fake.forget_requests(host).await;
        Self {
            fake,
            caldav,
            calendars,
            host,
        }
    }

    fn calendar(&self, path_end: &str) -> &Calendar {
        self.calendars
            .iter()
            .find(|c| c.href.ends_with(path_end))
            .unwrap()
    }

    fn edit<R>(&self, collection: &str, f: impl FnOnce(&mut Collection) -> R) -> R {
        self.fake.edit(self.host, collection, f)
    }

    /// The server's text (with LF line ends) and etag of an object of the personal calendar.
    fn stored(&self, name: &str) -> Option<(String, String)> {
        self.edit(PERSONAL, |c| c.object(name))
            .map(|(text, etag)| (lf(&text), etag))
    }

    /// The requests since the last call, with the precondition each one sent.
    async fn requests(&self) -> Vec<String> {
        let requests = self.fake.requests(self.host).await;
        let if_match = self.fake.header(self.host, "if-match").await;
        let if_none = self.fake.header(self.host, "if-none-match").await;
        self.fake.forget_requests(self.host).await;
        requests
            .into_iter()
            .zip(if_match.into_iter().zip(if_none))
            .map(|(request, condition)| match condition {
                (Some(etag), _) => format!("{request} If-Match {etag}"),
                (_, Some(any)) => format!("{request} If-None-Match {any}"),
                _ => request,
            })
            .collect()
    }

    async fn create(&self, ics: &str) -> Result<Written> {
        self.create_uid(UID, ics).await
    }

    async fn create_uid(&self, uid: &str, ics: &str) -> Result<Written> {
        self.caldav
            .put(self.calendar(PERSONAL), Put::Create { uid }, ics)
            .await
            .map(lf_written)
    }

    async fn replace(&self, href: &Href, etag: &str, ics: &str) -> Written {
        self.caldav
            .put(self.calendar(PERSONAL), Put::Replace { href, etag }, ics)
            .await
            .map(lf_written)
            .unwrap()
    }

    async fn delete(&self, href: &Href, etag: &str) -> Result<Deleted> {
        self.caldav
            .delete(self.calendar(PERSONAL), href, etag)
            .await
            .map(|deleted| match deleted {
                Deleted::Conflict(object) => Deleted::Conflict(lf_object(object)),
                done => done,
            })
    }

    fn path(&self, name: &str) -> Href {
        Href::new(format!("{}{name}", self.calendar(PERSONAL).href))
    }
}

/// A multiget's calendar data is XML text, whose line ends the parser turns into LF unless the
/// server writes `&#13;`: the tests compare text with LF line ends.
fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn lf_object(object: Object) -> Object {
    Object {
        ics: lf(&object.ics),
        ..object
    }
}

fn lf_written(written: Written) -> Written {
    match written {
        Written::Stored(o) => Written::Stored(lf_object(o)),
        Written::AlreadyThere(o) => Written::AlreadyThere(lf_object(o)),
        Written::Conflict(o) => Written::Conflict(lf_object(o)),
        Written::Removed => Written::Removed,
    }
}

fn stored(written: Written) -> Object {
    match written {
        Written::Stored(object) => object,
        other => panic!("not stored: {other:?}"),
    }
}

fn rejected(result: Result<Written>) -> String {
    match result {
        Err(Error::Rejected(message)) => {
            assert!(!message.contains('/'), "{message}");
            message
        }
        other => panic!("not rejected: {other:?}"),
    }
}

#[tokio::test]
async fn create_replace_and_delete_work_on_fastmail_icloud_and_a_generic_server() {
    for account in [
        Account::fastmail().await,
        Account::icloud().await,
        Account::generic().await,
    ] {
        let first = event(UID, "Lunch");
        let created = stored(account.create(&first).await.unwrap());
        let (text, etag) = account.stored(NAME).expect("created");
        assert_eq!(created.href, account.path(SENT));
        assert_eq!(
            (created.ics.as_str(), created.etag.as_str()),
            (text.as_str(), etag.as_str())
        );
        assert_eq!(text, lf(&first));

        let second = event(UID, "Lunch, moved");
        let replaced = stored(account.replace(&created.href, &created.etag, &second).await);
        let (text, etag) = account.stored(NAME).expect("replaced");
        assert_eq!(
            (replaced.ics.as_str(), replaced.etag.as_str()),
            (text.as_str(), etag.as_str())
        );
        assert_eq!(text, lf(&second));
        assert_ne!(replaced.etag, created.etag);

        let deleted = account.delete(&replaced.href, &replaced.etag).await;
        assert_eq!(deleted, Ok(Deleted::Done));
        assert_eq!(account.stored(NAME), None);
    }
}

#[tokio::test]
async fn a_write_sends_its_precondition_and_reads_the_object_back_in_one_report() {
    let account = Account::fastmail().await;
    let created = stored(account.create(&event(UID, "Lunch")).await.unwrap());
    let replaced = stored(
        account
            .replace(&created.href, &created.etag, &event(UID, "Moved"))
            .await,
    );
    account
        .delete(&replaced.href, &replaced.etag)
        .await
        .unwrap();

    let path = account.path(SENT);
    let path = path.as_str();
    let calendar = &account.calendar(PERSONAL).href;
    assert_eq!(
        account.requests().await,
        [
            format!("PUT {path} If-None-Match *"),
            format!("REPORT calendar-multiget {calendar}"),
            format!("PUT {path} If-Match {}", created.etag),
            format!("REPORT calendar-multiget {calendar}"),
            format!("DELETE {path} If-Match {}", replaced.etag),
        ]
    );
}

#[tokio::test]
async fn icloud_put_without_an_etag_reads_the_object_back_with_a_get() {
    let account = Account::icloud().await;
    let created = stored(account.create(&event(UID, "Lunch")).await.unwrap());

    let (_, etag) = account.stored(NAME).unwrap();
    assert_eq!(created.etag, etag);
    let path = account.path(SENT);
    let path = path.as_str();
    assert_eq!(
        account.requests().await,
        [format!("PUT {path} If-None-Match *"), format!("GET {path}")]
    );
}

#[tokio::test]
async fn a_server_that_rewrites_the_event_gives_back_its_own_text() {
    let account = Account::fastmail_with(|q| q.rewrites = true).await;
    let sent = event(UID, "Lunch");

    let created = stored(account.create(&sent).await.unwrap());

    let (text, etag) = account.stored(NAME).unwrap();
    assert_ne!(text, lf(&sent));
    assert_eq!((created.ics, created.etag), (text, etag));
}

#[tokio::test]
async fn a_new_event_the_server_stores_under_its_own_name_comes_back_with_that_href() {
    let account = Account::fastmail_with(|q| q.renames_new = true).await;
    let lunch = event(UID, "Lunch");

    let created = stored(account.create(&lunch).await.unwrap());

    let names = account.edit(PERSONAL, |c| c.named(UID));
    assert_eq!(names, ["server-1.ics"]);
    assert_eq!(created.href, account.path("server-1.ics"));
    assert_eq!(Some((created.ics, created.etag)), account.stored(&names[0]));
}

#[tokio::test]
async fn create_answer_lost_then_retried_is_one_event() {
    for account in [Account::fastmail().await, Account::icloud().await] {
        let lunch = event(UID, "Lunch");
        account.fake.state(account.host).lose_answers = 1;

        let lost = account.create(&lunch).await;
        assert!(matches!(lost, Err(Error::Offline(_))), "{lost:?}");
        let retried = account.create(&lunch).await.unwrap();

        let (text, etag) = account.stored(NAME).unwrap();
        let Written::AlreadyThere(copy) = retried else {
            panic!("{retried:?}");
        };
        assert_eq!((copy.ics, copy.etag), (text, etag));
        assert_eq!(account.edit(PERSONAL, |c| c.named(UID)), [NAME]);
    }
}

#[tokio::test]
async fn create_answer_lost_on_a_server_that_renames_is_one_event() {
    let account = Account::fastmail_with(|q| q.renames_new = true).await;
    let lunch = event(UID, "Lunch");
    account.fake.state(account.host).lose_answers = 1;

    let lost = account.create(&lunch).await;
    assert!(matches!(lost, Err(Error::Offline(_))), "{lost:?}");
    // The retry finds nothing at its own href: the server names the copy by its UID.
    let retried = account.create(&lunch).await.unwrap();

    assert_eq!(account.edit(PERSONAL, |c| c.named(UID)), ["server-1.ics"]);
    let (text, etag) = account.stored("server-1.ics").unwrap();
    assert_eq!(
        retried,
        Written::AlreadyThere(Object {
            href: account.path("server-1.ics"),
            etag,
            ics: text,
        })
    );
}

#[tokio::test]
async fn the_same_uid_under_another_name_is_already_there() {
    let account = Account::fastmail().await;
    let theirs = event(UID, "Lunch, from the phone");
    account.edit(PERSONAL, |c| c.put("made-elsewhere.ics", &theirs));

    let written = account.create(&event(UID, "Lunch")).await.unwrap();

    let (_, etag) = account.stored("made-elsewhere.ics").unwrap();
    assert_eq!(
        written,
        Written::AlreadyThere(Object {
            href: account.path("made-elsewhere.ics"),
            etag,
            ics: lf(&theirs),
        })
    );
    assert_eq!(
        account.edit(PERSONAL, |c| c.named(UID)),
        ["made-elsewhere.ics"]
    );
}

#[tokio::test]
async fn a_uid_conflict_without_an_href_or_on_another_host_is_rejected() {
    for setup in [
        (|c: &mut Collection| c.quirks.bare_uid_conflict = true) as fn(&mut Collection),
        |c: &mut Collection| c.foreign_hrefs = true,
    ] {
        let account = Account::fastmail().await;
        account.edit(PERSONAL, |c| {
            c.put("made-elsewhere.ics", &event(UID, "Lunch"));
            setup(c);
        });

        let written = account.create(&event(UID, "Lunch")).await;

        assert_eq!(
            rejected(written),
            "this calendar already has a copy of this event"
        );
        let requests = account.requests().await;
        assert_eq!(requests.len(), 1, "{requests:?}");
    }
}

#[tokio::test]
async fn a_create_the_server_does_not_give_back_is_a_retry_not_removed() {
    let account = Account::fastmail().await;
    // The server says it stored the event and then has none.
    account
        .fake
        .state(account.host)
        .faults
        .push_back((201, None));

    let created = account.create(&event(UID, "Lunch")).await;

    assert!(
        matches!(&created, Err(e @ Error::Server { .. }) if e.is_transient()),
        "{created:?}"
    );
}

#[tokio::test]
async fn a_create_then_a_sync_is_one_event() {
    let account = Account::fastmail().await;
    let created = stored(account.create(&event(UID, "Lunch")).await.unwrap());
    // The caller keys its objects by the href's key.
    let mut store: HashMap<String, (Href, String)> = HashMap::from([(
        created.href.key(),
        (created.href.clone(), created.etag.clone()),
    )]);
    let known = store.values().cloned().collect();

    let mut run = account
        .caldav
        .changes(account.calendar(PERSONAL), None, &known)
        .await
        .unwrap();
    while let Some(page) = run.next().await.unwrap() {
        for object in page.objects {
            store.insert(object.href.key(), (object.href, object.etag));
        }
        for href in page.removed {
            store.remove(&href.key());
        }
    }

    // The server lists `@` raw; the create wrote `%40`.
    assert!(created.href.as_str().ends_with(SENT));
    assert_eq!(account.edit(PERSONAL, |c| c.named(UID)), [NAME]);
    assert_eq!(store.len(), 1);
    assert_eq!(store[&created.href.key()].1, created.etag);
}

#[tokio::test]
async fn a_300_byte_uid_is_stored_under_its_hash() {
    let account = Account::generic().await;
    let uid = format!("{}@example.com", "x".repeat(288));
    assert_eq!(uid.len(), 300);
    let lunch = event(&uid, "Lunch");

    let created = stored(account.create_uid(&uid, &lunch).await.unwrap());
    let retried = account.create_uid(&uid, &lunch).await.unwrap();

    let names = account.edit(PERSONAL, |c| c.named(&uid));
    assert_eq!(names.len(), 1);
    assert_eq!(names[0].len(), 64 + ".ics".len());
    assert_eq!(created.href, account.path(&names[0]));
    assert_eq!(retried, Written::AlreadyThere(created));
}

#[tokio::test]
async fn a_weak_etag_is_never_sent_and_gives_the_server_copy() {
    let account = Account::fastmail_with(|q| q.weak_etags = true).await;
    let created = stored(account.create(&event(UID, "Lunch")).await.unwrap());
    assert!(created.etag.starts_with("W/"), "{}", created.etag);
    account.requests().await;

    let replaced = account
        .replace(&created.href, &created.etag, &event(UID, "Moved"))
        .await;
    let deleted = account.delete(&created.href, &created.etag).await;

    assert_eq!(replaced, Written::Conflict(created.clone()));
    assert_eq!(deleted, Ok(Deleted::Conflict(created)));
    let requests = account.requests().await;
    assert!(
        requests.iter().all(|r| r.starts_with("REPORT ")),
        "{requests:?}"
    );
    assert_eq!(
        account.stored(NAME).map(|(text, _)| text),
        Some(lf(&event(UID, "Lunch")))
    );
}

#[tokio::test]
async fn replace_answer_lost_then_retried_is_a_conflict_not_a_second_write() {
    let account = Account::fastmail().await;
    let created = stored(account.create(&event(UID, "Lunch")).await.unwrap());
    let moved = event(UID, "Lunch, moved");
    account.fake.state(account.host).lose_answers = 1;

    let lost = account
        .caldav
        .put(
            account.calendar(PERSONAL),
            Put::Replace {
                href: &created.href,
                etag: &created.etag,
            },
            &moved,
        )
        .await;
    assert!(matches!(lost, Err(Error::Offline(_))), "{lost:?}");
    let version = account.edit(PERSONAL, |c| c.version);
    let retried = account.replace(&created.href, &created.etag, &moved).await;

    let (text, etag) = account.stored(NAME).unwrap();
    assert_eq!(
        retried,
        Written::Conflict(Object {
            href: created.href.clone(),
            etag,
            ics: text.clone(),
        })
    );
    assert_eq!(text, lf(&moved));
    assert_eq!(account.edit(PERSONAL, |c| c.version), version);
}

#[tokio::test]
async fn delete_answer_lost_then_retried_is_done() {
    for account in [
        Account::fastmail().await,
        Account::icloud().await,
        Account::generic().await,
    ] {
        let created = stored(account.create(&event(UID, "Lunch")).await.unwrap());
        account.fake.state(account.host).lose_answers = 1;

        let lost = account.delete(&created.href, &created.etag).await;
        assert!(matches!(lost, Err(Error::Offline(_))), "{lost:?}");
        let retried = account.delete(&created.href, &created.etag).await;

        assert_eq!(retried, Ok(Deleted::Done));
        assert_eq!(account.stored(NAME), None);
    }
}

#[tokio::test]
async fn a_delete_that_finds_nothing_is_done() {
    let account = Account::generic().await;
    account
        .fake
        .state(account.host)
        .faults
        .push_back((404, None));

    let deleted = account.delete(&account.path("gone.ics"), "\"e1\"").await;

    assert_eq!(deleted, Ok(Deleted::Done));
}

#[tokio::test]
async fn a_replace_after_a_change_on_the_server_gets_the_server_copy() {
    let account = Account::fastmail().await;
    let created = stored(account.create(&event(UID, "Lunch")).await.unwrap());
    let theirs = event(UID, "Lunch, from the phone");
    account.edit(PERSONAL, |c| c.put(NAME, &theirs));

    let written = account
        .replace(
            &created.href,
            &created.etag,
            &event(UID, "Lunch, from here"),
        )
        .await;

    let (text, etag) = account.stored(NAME).unwrap();
    assert_eq!(text, lf(&theirs));
    assert_eq!(
        written,
        Written::Conflict(Object {
            href: created.href,
            etag,
            ics: lf(&theirs),
        })
    );
}

#[tokio::test]
async fn a_replace_of_an_event_deleted_on_the_server_is_removed() {
    for account in [Account::fastmail().await, Account::icloud().await] {
        let created = stored(account.create(&event(UID, "Lunch")).await.unwrap());
        account.edit(PERSONAL, |c| c.delete(NAME));

        let written = account
            .replace(&created.href, &created.etag, &event(UID, "Moved"))
            .await;

        assert_eq!(written, Written::Removed);
        assert_eq!(account.stored(NAME), None);
    }
}

#[tokio::test]
async fn a_delete_after_a_change_on_the_server_gets_the_server_copy() {
    let account = Account::generic().await;
    let created = stored(account.create(&event(UID, "Lunch")).await.unwrap());
    let theirs = event(UID, "Lunch, from the phone");
    account.edit(PERSONAL, |c| c.put(NAME, &theirs));

    let deleted = account.delete(&created.href, &created.etag).await.unwrap();

    let (_, etag) = account.stored(NAME).expect("not deleted");
    assert_eq!(
        deleted,
        Deleted::Conflict(Object {
            href: created.href,
            etag,
            ics: lf(&theirs),
        })
    );
}

#[tokio::test]
async fn precondition_bodies_are_rejected_with_a_message() {
    let account = Account::fastmail().await;

    let not_ics = account
        .create("BEGIN:VCARD\r\nUID:a1b2@example.com\r\n")
        .await;
    assert_eq!(
        rejected(not_ics),
        "the calendar server does not accept this event's data"
    );

    // The calendar list leaves out a task list; a stale copy of one can still be written to.
    let personal = account.calendar(PERSONAL);
    let tasks = Calendar {
        href: personal.href.replace(PERSONAL, "tasks/"),
        ..personal.clone()
    };
    let tasks = account
        .caldav
        .put(&tasks, Put::Create { uid: UID }, &event(UID, "Lunch"))
        .await;
    assert_eq!(rejected(tasks), "this calendar cannot hold events");

    account.edit(PERSONAL, |c| c.max_objects = Some(c.objects.len()));
    let full = account.create(&event(UID, "Lunch")).await;
    assert_eq!(rejected(full), "the calendar account is full");
    assert_eq!(
        account.edit(PERSONAL, |c| c.named(UID)),
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn a_busy_server_is_a_retry_and_a_bare_refusal_is_rejected() {
    let account = Account::fastmail().await;
    account
        .fake
        .state(account.host)
        .faults
        .extend([(403, None), (503, Some("1"))]);

    let refused = account.create(&event(UID, "Lunch")).await;
    assert!(matches!(refused, Err(Error::Rejected(_))), "{refused:?}");
    let busy = account.create(&event(UID, "Lunch")).await;
    assert_eq!(
        busy,
        Err(Error::Server {
            message: "the CalDAV server answered 503 Service Unavailable".into(),
            retry_after: Some(1),
        })
    );
}

#[tokio::test]
async fn a_write_goes_only_to_the_calendar_host() {
    let account = Account::fastmail().await;
    let elsewhere = Href::from("https://evil.example.net/e1.ics");

    let replaced = account
        .caldav
        .put(
            account.calendar(PERSONAL),
            Put::Replace {
                href: &elsewhere,
                etag: "\"e1\"",
            },
            &event(UID, "Lunch"),
        )
        .await;

    assert!(matches!(replaced, Err(Error::Rejected(_))), "{replaced:?}");
    assert_eq!(account.requests().await, Vec::<String>::new());
}

#[tokio::test]
async fn scheduling_is_the_server_s_on_fastmail_and_icloud() {
    for account in [Account::fastmail().await, Account::icloud().await] {
        assert_eq!(account.caldav.scheduling().await, Ok(Scheduling::Server));
    }
}

/// `OPTIONS` names `calendar-auto-schedule`, and the principal cannot be read: the server may
/// schedule, so it is never `Imip` (guests would get a second invitation by mail).
#[tokio::test]
async fn auto_schedule_with_a_principal_that_cannot_be_read_is_the_server_s() {
    const PRINCIPAL: &str = "/dav/principals/user/lina@fastmail.com/";
    let cases: [(&str, Breaks); 4] = [
        ("a redirect to another host", |s| {
            s.redirects
                .insert(PRINCIPAL.into(), "https://evil.example.net/p/".into());
        }),
        ("a principal on another host", |s| {
            s.principal = Some("https://evil.example.net/p/".into());
        }),
        ("a missing principal", |s| {
            s.principal = Some("/dav/principals/user/gone/".into());
        }),
        ("a web page", |s| s.pages.push(PRINCIPAL.into())),
    ];
    for (case, break_it) in cases {
        let account = Account::fastmail().await;
        break_it(&mut account.fake.state(account.host));
        assert_eq!(
            account.caldav.scheduling().await,
            Ok(Scheduling::Server),
            "{case}"
        );
    }
}

#[tokio::test]
async fn a_server_without_auto_schedule_has_none() {
    let account = Account::generic().await;

    assert_eq!(account.caldav.scheduling().await, Ok(Scheduling::Imip));
    assert_eq!(account.requests().await, ["OPTIONS /dav/calendars/lina/"]);
}

#[tokio::test]
async fn auto_schedule_without_an_outbox_is_none() {
    let account = Account::generic().await;
    account.fake.state(account.host).auto_schedule = true;

    assert_eq!(account.caldav.scheduling().await, Ok(Scheduling::Imip));
    assert_eq!(
        account.requests().await,
        [
            "OPTIONS /dav/calendars/lina/",
            "PROPFIND /dav/calendars/lina/",
            "PROPFIND /dav/principals/lina/",
        ]
    );
}
