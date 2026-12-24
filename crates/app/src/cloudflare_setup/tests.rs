//! The answers of `CloudflareSetup`, against the fake Cloudflare account of `hyperbox-cloudflare`.
//! A saved account points at a closed port of this computer: its sync reaches nobody.

/// The account that the engine's own tests use.
#[allow(dead_code)]
#[path = "../../../cloudflare/tests/setup/fake.rs"]
mod fake;

use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use hyperbox_auth::{MemorySecrets, SecretKind, Secrets};
use hyperbox_cloudflare::{
    Goes, InTheWay, LaterMail, MailSize, Part, Taken, Warning, What, Why, built_version,
    calendar_home,
};
use hyperbox_core::contract::BoxFuture;
use hyperbox_core::contract::model::{AccountId, CalendarBackend};

use super::*;
use crate::service::{quiet_jmap_account, real_service};
use fake::{ADDRESS, Broken, DOMAIN, Fake, FakeRule, TOKEN};

/// The QML is written from the module doc: each kind is there as `kind`.
fn documented(kind: &str) {
    let source = include_str!("../cloudflare_setup.rs");
    let doc = source.lines().take_while(|line| line.starts_with("//!"));
    assert!(
        doc.into_iter()
            .any(|line| line.contains(&format!("`{kind}`"))),
        "the module doc does not name `{kind}`"
    );
}

fn held(client: Cloudflare, planned: Planned) -> Held {
    (Some(Arc::new(client)), Some(planned))
}

fn row(permission: &str, scope: &str, group: &str, access: &str) -> Value {
    json!({ "permission": permission, "scope": scope, "group": group, "access": access })
}

#[test]
fn each_blocker_has_its_values_and_its_page() {
    use Blocker::*;
    // A new kind does not compile until it has a line here; it also goes in the list below.
    let expected = |blocker: &Blocker| match blocker {
        DomainNotActive => json!({ "blocker": "domain_not_active" }),
        Permission { .. } => json!({
            "blocker": "permission",
            "permission": row("sending", "Account", "Email Sending", "Edit"),
        }),
        NameTaken { what, .. } => {
            let what = match what {
                Taken::Worker => "worker",
                Taken::Bucket => "bucket",
                Taken::Rule => "rule",
            };
            json!({ "blocker": "name_taken", "what": what, "name": "a-name" })
        }
        R2Off => json!({ "blocker": "r2_off" }),
        VerifiedOnly => json!({ "blocker": "verified_only" }),
        OtherProvider { .. } => {
            json!({ "blocker": "other_provider", "hosts": ["mx.example.net"] })
        }
        MtaSts { readable } => json!({ "blocker": "mta_sts", "readable": readable }),
        RootSpf { .. } => json!({ "blocker": "root_spf", "records": ["v=spf1 -all"] }),
        AddressInUse => json!({ "blocker": "address_in_use" }),
        SendingRecords { .. } => json!({ "blocker": "sending_records", "codes": ["mx_conflict"] }),
        Removing => json!({ "blocker": "removing" }),
    };
    let taken = |what| NameTaken {
        what,
        name: "a-name".into(),
    };
    let all = [
        DomainNotActive,
        Permission {
            permission: hyperbox_cloudflare::Permission::Sending,
        },
        taken(Taken::Worker),
        taken(Taken::Bucket),
        taken(Taken::Rule),
        R2Off,
        VerifiedOnly,
        OtherProvider {
            hosts: vec!["mx.example.net".into()],
        },
        MtaSts { readable: true },
        RootSpf {
            records: vec!["v=spf1 -all".into()],
        },
        AddressInUse,
        SendingRecords {
            codes: vec!["mx_conflict".into()],
        },
        Removing,
    ];
    for blocker in &all {
        let mut json = blocker_json(blocker);
        documented(json["blocker"].as_str().unwrap());
        let page = json.as_object_mut().unwrap().remove("page").unwrap();
        let page = page.as_str().unwrap();
        assert!(page.starts_with("https://dash.cloudflare.com/"), "{page}");
        assert_eq!(json, expected(blocker));
    }
}

#[test]
fn each_warning_has_its_values() {
    use Warning::*;
    let expected = |warning: &Warning| match warning {
        OtherSenders { .. } => json!({ "warning": "other_senders", "signs": ["send.example.com"] }),
        InUse => json!({ "warning": "in_use" }),
        StrictPolicy => json!({ "warning": "strict_policy" }),
        ParentPolicy { .. } => json!({ "warning": "parent_policy", "domain": "example.com" }),
        MailAtAddress { .. } => json!({ "warning": "mail_at_address", "hosts": ["192.0.2.1"] }),
        OldRules { .. } => json!({ "warning": "old_rules", "addresses": ["*@example.com"] }),
        CatchAll => json!({ "warning": "catch_all" }),
    };
    let all = [
        OtherSenders {
            signs: vec!["send.example.com".into()],
        },
        InUse,
        StrictPolicy,
        ParentPolicy {
            domain: "example.com".into(),
        },
        MailAtAddress {
            hosts: vec!["192.0.2.1".into()],
        },
        OldRules {
            addresses: vec!["*@example.com".into()],
        },
        CatchAll,
    ];
    for warning in &all {
        let json = json!(warning);
        documented(json["warning"].as_str().unwrap());
        assert_eq!(json, expected(warning));
    }
}

#[test]
fn each_part_has_its_name() {
    use What::*;
    let name = || "a-name".to_owned();
    let expected = |what: &What| match what {
        WorkersDev { .. } => json!({ "part": "workers_dev", "name": "a-name", "exists": true }),
        Bucket { .. } => json!({ "part": "bucket", "name": "a-name", "exists": true }),
        Worker { .. } => json!({ "part": "worker", "name": "a-name", "exists": true }),
        Sending => json!({ "part": "sending", "exists": true }),
        Routing => json!({ "part": "routing", "exists": true }),
        Rule => json!({ "part": "rule", "exists": true }),
        Discovery => json!({ "part": "discovery", "exists": true }),
    };
    let all = [
        WorkersDev { name: name() },
        Bucket { name: name() },
        Worker { name: name() },
        Sending,
        Routing,
        Rule,
        Discovery,
    ];
    for what in all {
        let expected = expected(&what);
        documented(expected["part"].as_str().unwrap());
        assert_eq!(json!(Part { what, exists: true }), expected);
    }
}

#[test]
fn the_steps_are_documented_in_their_order() {
    let names = Step::ALL.map(|step| {
        let name = step_name(&step);
        let expected = match step {
            Step::Check => "check",
            Step::Storage => "storage",
            Step::Worker => "worker",
            Step::Answer => "answer",
            Step::Sending => "sending",
            Step::Receiving => "receiving",
            Step::Rule => "rule",
            Step::Discovery => "discovery",
            Step::Test => "test",
            Step::Finish => "finish",
        };
        assert_eq!(name, expected);
        format!("`{name}`")
    });
    let doc = include_str!("../cloudflare_setup.rs").replace("\n//! ", " ");
    assert!(doc.contains(&names.join(", ")), "{names:?}");
}

#[test]
fn each_permission_has_the_words_of_the_token_page() {
    for permission in Permission::ALL {
        let expected = match permission {
            Permission::Workers => row("workers", "Account", "Workers Scripts", "Edit"),
            Permission::Storage => row("storage", "Account", "Workers R2 Storage", "Edit"),
            Permission::Sending => row("sending", "Account", "Email Sending", "Edit"),
            Permission::Zone => row("zone", "Zone", "Zone", "Read"),
            Permission::ZoneSettings => row("zone_settings", "Zone", "Zone Settings", "Edit"),
            Permission::Dns => row("dns", "Zone", "DNS", "Edit"),
            Permission::RoutingRules => row("routing_rules", "Zone", "Email Routing Rules", "Edit"),
        };
        documented(expected["permission"].as_str().unwrap());
        assert_eq!(permission_json(permission), expected);
    }
}

#[test]
fn each_reason_says_what_the_person_does() {
    let kind = |kind: &str| json!({ "ok": false, "kind": kind });
    let busy = |retry_after: Option<u64>| Error::Server {
        message: "Cloudflare answered 429".into(),
        retry_after,
    };
    let text = || "a text for the log".to_owned();
    let errors = [
        (Error::Offline(text()), kind("offline")),
        (Error::Auth(text()), kind("refused")),
        (
            busy(Some(300)),
            json!({ "ok": false, "kind": "busy", "retry_after": 300 }),
        ),
        (
            busy(None),
            json!({ "ok": false, "kind": "busy", "retry_after": null }),
        ),
        (Error::Rejected(text()), kind("failed")),
        (Error::Invalid(text()), kind("failed")),
        (Error::NotFound(text()), kind("failed")),
        (Error::Storage(text()), kind("failed")),
    ];
    for (error, expected) in errors {
        documented(expected["kind"].as_str().unwrap());
        assert_eq!(problem(&error), expected);
        assert_eq!(reason_json(&Reason::Failed(error)), expected);
    }
    let expected = |reason: &Reason| match reason {
        Reason::Changed => kind("changed"),
        Reason::Permission(_) => json!({
            "ok": false, "kind": "permission",
            "permissions": [row("dns", "Zone", "DNS", "Edit")],
        }),
        Reason::NotReady { .. } => kind("not_ready"),
        Reason::Failed(error) => problem(error),
    };
    for reason in [
        Reason::Changed,
        Reason::Permission(Permission::Dns),
        Reason::NotReady { last: None },
        Reason::NotReady {
            last: Some(Error::Offline(text())),
        },
    ] {
        let json = reason_json(&reason);
        documented(json["kind"].as_str().unwrap());
        assert_eq!(json, expected(&reason));
    }
}

#[test]
fn a_domain_is_in_the_list_once_and_the_active_ones_come_first() {
    let domain = |name: &str, account: &str, active| Domain {
        name: name.into(),
        account: account.into(),
        active,
    };
    let list = sorted(vec![
        domain("new.example", "One", false),
        domain("b.example", "One", false),
        domain("c.example", "One", true),
        domain("b.example", "Two", true),
    ]);
    assert_eq!(
        list,
        [
            domain("b.example", "Two", true),
            domain("c.example", "One", true),
            domain("new.example", "One", false),
        ]
    );
}

/// A service on real storage, with no account, and a runtime for the calls.
struct App {
    service: Service,
    runtime: tokio::runtime::Runtime,
    _dir: tempfile::TempDir,
}

impl App {
    fn new(secrets: Arc<dyn Secrets>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self {
            service: real_service(dir.path(), secrets),
            runtime: tokio::runtime::Runtime::new().unwrap(),
            _dir: dir,
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new(Arc::new(MemorySecrets::new()))
    }
}

/// The answer of `signIn`.
fn answer(signed_in: std::result::Result<(Cloudflare, Value), Value>) -> Value {
    signed_in.map_or_else(|json| json, |(_, json)| json)
}

#[test]
fn a_token_gives_its_domains_or_says_what_is_wrong() {
    let app = App::default();
    app.runtime.block_on(async {
        let fake = Fake::start().await;
        let with = |token: &'static str| {
            let (service, origin) = (&app.service, fake.origin.clone());
            async move {
                let connect = move || Cloudflare::routed(Token::new(token)?, &origin);
                answer(sign_in(service, connect).await)
            }
        };
        fake.state().more_zones = 2;
        let good = with(TOKEN).await;
        assert_eq!(good["ok"], true);
        let domains = good["domains"].as_array().unwrap();
        assert_eq!(domains.len(), 3);
        assert_eq!(domains[0]["name"], DOMAIN);
        assert_eq!(domains[0]["active"], true);
        assert!(domains[0]["account"].is_string());
        assert_eq!(domains[2]["active"], false);

        let calls = fake.state().calls.len();
        for text in ["", " ", "two words"] {
            assert_eq!(
                with(text).await,
                json!({ "ok": false, "kind": "not_token" })
            );
        }
        assert_eq!(fake.state().calls.len(), calls);
        assert_eq!(
            with("cfut_another-token").await,
            json!({ "ok": false, "kind": "refused" })
        );

        fake.state().no_read = vec![Permission::Sending, Permission::RoutingRules];
        assert_eq!(
            with(TOKEN).await,
            json!({ "ok": false, "kind": "permission", "permissions": [
                row("sending", "Account", "Email Sending", "Edit"),
                row("routing_rules", "Zone", "Email Routing Rules", "Edit"),
            ] })
        );
        fake.state().no_read.clear();

        // A list of domains with nothing in it.
        let what = "GET /client/v4/zones".to_owned();
        let nth = fake.state().calls.iter().filter(|c| c.what == what).count();
        assert!(nth > 0, "{:?}", fake.state().calls);
        let nothing = json!({ "success": true, "errors": [], "result": [] });
        fake.state().garbage = Some((fake::Call { what, nth }, nothing.to_string()));
        assert_eq!(
            with(TOKEN).await,
            json!({ "ok": false, "kind": "no_domains" })
        );

        let origin = fake.origin.clone();
        drop(fake);
        let gone = sign_in(&app.service, || {
            Cloudflare::routed(Token::new(TOKEN)?, &origin)
        });
        assert_eq!(
            answer(gone.await),
            json!({ "ok": false, "kind": "offline" })
        );
    });
    for kind in ["not_token", "no_domains"] {
        documented(kind);
    }
}

/// From the plan to the mailbox: what QML gets at each stage, and never the token or the password.
#[test]
fn a_set_up_from_the_plan_to_the_mailbox() {
    let app = App::default();
    app.runtime.block_on(async {
        let fake = Fake::start().await;
        let look = |address: &'static str| {
            let (service, client) = (&app.service, fake.client());
            async move { plan(service, Some(&client), address).await }
        };
        for (address, kind) in [
            ("two names@example.com", "address"),
            ("me@example.org", "no_domain"),
        ] {
            documented(kind);
            let json = look(address).await.unwrap_err();
            assert_eq!(json, json!({ "ok": false, "kind": kind }));
        }

        let planned = look(" Me@Example.com ").await.unwrap();
        let shown = planned_json(&planned);
        for (key, value) in [
            ("ok", json!(true)),
            ("state", json!("set_up")),
            ("address", json!(ADDRESS)),
            ("domain", json!(DOMAIN)),
            ("resumes", json!(false)),
            ("blockers", json!([])),
            ("warnings", json!([{ "warning": "strict_policy" }])),
        ] {
            assert_eq!(shown[key], value, "{key}");
        }
        assert!(shown["account"].is_string());
        assert_eq!(shown["parts"].as_array().unwrap().len(), 7);
        let records = shown["records"].as_array().unwrap();
        let service = records.iter().find(|r| r["kind"] == "SRV").unwrap();
        assert_eq!(service["name"], "_jmap._tcp.example.com");
        assert_eq!(service["priority"], 0);
        assert!(service["content"].as_str().unwrap().starts_with("1 443 "));
        let policy = records.iter().find(|r| r["kind"] == "TXT").unwrap();
        assert_eq!(policy["priority"], Value::Null);
        let fields: Vec<&String> = shown.as_object().unwrap().keys().collect();
        assert_eq!(
            fields.len(),
            10,
            "a field that the doc does not name: {fields:?}"
        );

        let steps = Mutex::new(Vec::new());
        let progress = |step| steps.lock().unwrap().push(step);
        let mailbox = set_up(Ok(()), held(fake.client(), planned), &progress)
            .await
            .unwrap();
        assert_eq!(*steps.lock().unwrap(), Step::ALL);
        assert_eq!(mailbox.address, ADDRESS);

        let complete = look(ADDRESS).await.unwrap();
        let there = planned_json(&complete);
        assert_eq!(
            there,
            json!({ "ok": true, "state": "complete", "address": ADDRESS })
        );
        let again = new_password(Ok(()), held(fake.client(), complete.clone()))
            .await
            .unwrap();
        assert_eq!(fake.state().mailbox().1.password, again.password);
        assert_ne!(mailbox.password, again.password);
        for json in [shown, there] {
            let text = json.to_string();
            for secret in [TOKEN, &mailbox.password, &again.password] {
                assert!(!text.contains(secret), "{text}");
            }
        }

        // A plan for the other state is no plan for this call.
        let wrong = set_up(Ok(()), held(fake.client(), complete), &|_| {}).await;
        assert_eq!(wrong.unwrap_err(), changed());
    });
}

#[test]
fn a_set_up_that_stops_says_where_and_why() {
    let app = App::default();
    app.runtime.block_on(async {
        let fake = Fake::start().await;
        let look = || async {
            let client = fake.client();
            plan(&app.service, Some(&client), ADDRESS).await.unwrap()
        };
        let planned = look().await;
        // Another person's rule came after the plan.
        fake.state().routing = true;
        let moved = set_up(Ok(()), held(fake.client(), planned), &|_| {}).await;
        assert_eq!(
            moved.unwrap_err(),
            json!({ "ok": false, "kind": "changed", "step": "check" })
        );
        assert_eq!(fake.state().changes, Vec::<String>::new());

        fake.state().routing = false;
        fake.state().no_write = vec![Permission::Storage];
        let planned = look().await;
        let refused = set_up(Ok(()), held(fake.client(), planned), &|_| {}).await;
        assert_eq!(
            refused.unwrap_err(),
            json!({
                "ok": false, "kind": "permission", "step": "storage",
                "permissions": [row("storage", "Account", "Workers R2 Storage", "Edit")],
            })
        );
        // The next plan goes on from there.
        assert_eq!(planned_json(&look().await)["resumes"], true);
    });
}

/// A keyring that takes nothing: each call that makes or takes a password ends before it reaches
/// Cloudflare.
#[test]
fn no_password_is_made_without_a_keyring() {
    documented("keyring");
    let app = App::default();
    app.runtime.block_on(async {
        let fake = Fake::start().await;
        let client = fake.client();
        let planned = plan(&app.service, Some(&client), ADDRESS).await.unwrap();
        let calls = fake.state().calls.len();
        let closed = || Err(json!({ "ok": false, "kind": "keyring" }));
        let answers = [
            set_up(closed(), held(fake.client(), planned.clone()), &|_| {}).await,
            open_mailbox(closed(), Some(planned.clone()), "a-password".into()).await,
            new_password(closed(), held(fake.client(), planned)).await,
        ];
        for answer in answers {
            assert_eq!(answer.unwrap_err()["kind"], "keyring");
        }
        assert_eq!(fake.state().calls.len(), calls);
    });
}

#[test]
fn a_call_without_its_plan_asks_for_a_new_one() {
    let app = App::default();
    app.runtime.block_on(async {
        let answers = [
            set_up(Ok(()), (None, None), &|_| {}).await,
            open_mailbox(Ok(()), None, "a-password".into()).await,
            new_password(Ok(()), (None, None)).await,
        ];
        for answer in answers {
            assert_eq!(answer.unwrap_err(), changed());
        }
    });
}

/// A keyring that refuses the first password, as one that the person did not unlock.
#[derive(Default)]
struct RefusesOnce {
    asked: AtomicUsize,
    secrets: MemorySecrets,
}

impl Secrets for RefusesOnce {
    fn store<'a>(
        &'a self,
        account: AccountId,
        kind: SecretKind,
        secret: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        if self.asked.fetch_add(1, Ordering::Relaxed) == 0 {
            return Box::pin(async { Err(Error::Storage("the keyring is locked".into())) });
        }
        self.secrets.store(account, kind, secret)
    }

    fn load(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<Option<String>>> {
        self.secrets.load(account, kind)
    }

    fn delete(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<()>> {
        self.secrets.delete(account, kind)
    }
}

#[test]
fn a_save_that_failed_works_again_and_the_address_is_then_a_duplicate() {
    let secrets = Arc::new(RefusesOnce::default());
    let app = App::new(secrets.clone());
    let mailbox = Mailbox {
        address: ADDRESS.into(),
        session: "https://127.0.0.1:1/.well-known/jmap".into(),
        password: "the-password-of-the-mailbox".into(),
        version: None,
    };
    app.runtime.block_on(async {
        let first = save(&app.service, &mailbox).await;
        assert_eq!(first, json!({ "ok": false, "kind": "failed" }));
        assert!(app.service.accounts().is_empty());

        let second = save(&app.service, &mailbox).await;
        let accounts = app.service.accounts();
        assert_eq!(accounts.len(), 1);
        let account = &accounts[0];
        // As `AccountSetup.saved`; the name as for each other domain.
        assert_eq!(
            second,
            json!({ "ok": true, "id": account.id.0, "name": DOMAIN, "tone": account.tone })
        );
        assert_eq!(account.profile, ProfileId::Generic);
        assert_eq!(
            account.mail.backend,
            MailBackend::Jmap {
                session: mailbox.session.clone()
            }
        );
        let kept = secrets.load(account.id, SecretKind::Password).await;
        assert_eq!(
            kept.unwrap().as_deref(),
            Some("the-password-of-the-mailbox")
        );

        // Before any call to Cloudflare, in any case and with spaces.
        documented("duplicate");
        let fake = Fake::start().await;
        let client = fake.client();
        let again = plan(&app.service, Some(&client), " Me@Example.com ").await;
        assert_eq!(
            again.unwrap_err(),
            json!({ "ok": false, "kind": "duplicate", "address": ADDRESS })
        );
        assert_eq!(fake.state().calls, []);
    });
}

/// Two pages made a new password for one mailbox, and each call goes on without its page.
#[test]
fn a_second_save_of_a_mailbox_keeps_one_account_with_the_newer_password() {
    let secrets = Arc::new(MemorySecrets::new());
    let app = App::new(secrets.clone());
    let mailbox = |password: &str| Mailbox {
        address: ADDRESS.into(),
        session: "https://127.0.0.1:1/.well-known/jmap".into(),
        password: password.into(),
        version: None,
    };
    app.runtime.block_on(async {
        let first = save(&app.service, &mailbox("the-older-password")).await;
        let second = save(&app.service, &mailbox("the-newer-password")).await;
        assert_eq!((&first["ok"], &first), (&json!(true), &second));
        let accounts = app.service.accounts();
        assert_eq!(accounts.len(), 1);
        let kept = secrets.load(accounts[0].id, SecretKind::Password).await;
        assert_eq!(kept.unwrap().as_deref(), Some("the-newer-password"));
    });
}

/// The person types the password of a mailbox that is there: it is checked before the save.
#[test]
fn a_mailbox_that_does_not_answer_is_not_opened() {
    documented("password");
    let app = App::default();
    app.runtime.block_on(async {
        let fake = Fake::start().await;
        let client = fake.client();
        let planned = plan(&app.service, Some(&client), ADDRESS).await.unwrap();
        set_up(Ok(()), held(fake.client(), planned), &|_| {})
            .await
            .unwrap();
        let complete = plan(&app.service, Some(&client), ADDRESS).await.unwrap();
        // A closed port in place of the address of the mailbox.
        let Planned::Complete(mut complete) = complete else {
            panic!("not complete")
        };
        complete.session = "https://127.0.0.1:1/.well-known/jmap".into();
        let password = "the-password-of-the-mailbox".to_owned();
        let answer = open_mailbox(Ok(()), Some(Planned::Complete(complete)), password).await;
        assert_eq!(
            answer.unwrap_err(),
            json!({ "ok": false, "kind": "offline" })
        );
    });
}

/// A service whose tasks can outlive a call, its keyring, and an account with a plan for a set-up.
struct Outlives {
    service: &'static Service,
    secrets: Arc<dyn Secrets>,
    runtime: tokio::runtime::Runtime,
    fake: Fake,
    planned: Planned,
    _dir: tempfile::TempDir,
}

/// The answers that a page hears.
type Heard = Receiver<Told>;

/// A listener that holds the call at the start of `step` until the sender goes.
fn holds_at(step: &'static str) -> (Tell, Heard, std::sync::mpsc::Sender<()>) {
    let (tell, heard) = channel();
    let (go, wait) = channel::<()>();
    let (tell, wait) = (Mutex::new(tell), Mutex::new(wait));
    let tell: Tell = Arc::new(move |told| {
        let waits = matches!(&told, Told::Step(at) if at == step);
        let _ = tell.lock().unwrap().send(told);
        if waits {
            let _ = wait.lock().unwrap().recv();
        }
    });
    (tell, heard, go)
}

/// The call came to the start of `step`.
fn came_to(heard: &Heard, step: &str) {
    while !matches!(heard.recv_timeout(SOON).unwrap(), Told::Step(at) if at == step) {}
}

impl Outlives {
    fn new(secrets: Arc<dyn Secrets>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let service: &'static Service =
            Box::leak(Box::new(real_service(dir.path(), secrets.clone())));
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (fake, planned) = runtime.block_on(async {
            let fake = Fake::start().await;
            let client = fake.client();
            let planned = plan(service, Some(&client), ADDRESS).await.unwrap();
            (fake, planned)
        });
        Self {
            service,
            secrets,
            runtime,
            fake,
            planned,
            _dir: dir,
        }
    }

    /// A set-up that waits at the start of a step until the sender goes.
    fn set_up(&self, at: &'static str) -> (Call, Heard, std::sync::mpsc::Sender<()>) {
        let (tell, heard, go) = holds_at(at);
        let held = held(self.fake.client(), self.planned.clone());
        let call = Call::open(self.service, false, tell, |progress| async move {
            set_up(Ok(()), held, &*progress).await
        });
        came_to(&heard, at);
        (call, heard, go)
    }

    /// The calendar home of the account that Hyperbox saved.
    fn calendar(&self) -> Option<String> {
        match self.service.accounts().first()?.calendar.as_ref()?.backend {
            CalendarBackend::CalDav { ref home_set } => Some(home_set.clone()),
            _ => None,
        }
    }

    /// The password of the account that Hyperbox saved, when there is one.
    fn saved(&self) -> Option<String> {
        let account = self.service.accounts().first()?.id;
        let password = self.secrets.load(account, SecretKind::Password);
        self.runtime.block_on(password).unwrap()
    }

    fn opens_the_mailbox(&self) -> bool {
        let password = self.fake.state().mailbox().1.password.clone();
        self.saved() == Some(password)
    }
}

const SOON: Duration = Duration::from_secs(20);

/// The page of a call: it holds the call, and an answer for it still comes.
fn page(call: Call) -> CloudflareSetupRust {
    CloudflareSetupRust {
        call: Some(call),
        ..Default::default()
    }
}

/// Everything that a call says until its task ends.
fn all(heard: &Heard) -> Vec<Told> {
    let mut out = Vec::new();
    loop {
        match heard.recv_timeout(SOON) {
            Ok(told) => out.push(told),
            Err(RecvTimeoutError::Disconnected) => return out,
            Err(RecvTimeoutError::Timeout) => panic!("the call does not end"),
        }
    }
}

/// From the last step on, the mailbox can be complete with a password that only the task has.
#[test]
fn a_page_that_goes_in_the_last_step_leaves_an_account_that_works() {
    let app = Outlives::new(Arc::new(MemorySecrets::new()));
    let (call, heard, go) = app.set_up("finish");
    assert!(!call.stop(), "a stop in the last step");
    page(call).leave(app.service);
    drop(go);
    assert!(
        matches!(&all(&heard)[..], [Told::Opened(_), Told::Saved(json, _)] if json["ok"] == true)
    );
    assert!(app.opens_the_mailbox());
    // The calendar comes with it, and nobody was asked.
    let name = app.fake.state().mailbox().0.clone();
    let home = format!("https://{name}.lina.workers.dev/dav/calendars/");
    assert_eq!(app.calendar(), Some(home));
}

#[test]
fn a_page_that_goes_before_the_last_step_ends_the_set_up() {
    let app = Outlives::new(Arc::new(MemorySecrets::new()));
    let (call, heard, go) = app.set_up("test");
    page(call).leave(app.service);
    drop(go);
    assert!(all(&heard).is_empty());
    assert_eq!(app.saved(), None);
}

/// The old password is gone early in the call. A person who stops it hears that; a page that goes
/// says nothing, so the call goes on.
#[test]
fn a_new_password_is_saved_when_the_page_goes_and_not_after_a_stop() {
    for stops in [true, false] {
        let mut app = Outlives::new(Arc::new(MemorySecrets::new()));
        let client = app.fake.client();
        let look = async {
            let planned = held(app.fake.client(), app.planned.clone());
            set_up(Ok(()), planned, &|_| {}).await.unwrap();
            plan(app.service, Some(&client), ADDRESS).await.unwrap()
        };
        app.planned = app.runtime.block_on(look);
        let (tell, heard) = channel();
        let tell = Mutex::new(tell);
        let tell: Tell = Arc::new(move |told| tell.lock().unwrap().send(told).unwrap());
        let (go, wait) = tokio::sync::oneshot::channel::<()>();
        let held = held(app.fake.client(), app.planned.clone());
        let call = Call::open(app.service, true, tell, |_| async move {
            let _ = wait.await;
            new_password(Ok(()), held).await
        });
        if stops {
            assert!(call.stop());
        } else {
            page(call).leave(app.service);
        }
        drop(go);
        let told = all(&heard);
        assert_eq!(told.len(), if stops { 0 } else { 2 });
        assert_eq!(app.opens_the_mailbox(), !stops);
    }
}

/// The save failed and the person leaves: the password gets one more chance.
#[test]
fn a_mailbox_that_was_not_saved_is_saved_when_the_page_goes() {
    let app = Outlives::new(Arc::new(RefusesOnce::default()));
    let (call, heard, go) = app.set_up("finish");
    drop(go);
    let mut told = all(&heard);
    let Some(Told::Saved(json, mailbox)) = told.pop() else {
        panic!("no answer of the save")
    };
    assert_eq!(json, failed());
    assert_eq!(app.saved(), None);
    let mut page = page(call);
    page.unsaved = Some(mailbox);
    page.leave(app.service);
    assert!(page.unsaved.is_none() && page.call.is_none());
    let until = std::time::Instant::now() + SOON;
    while app.saved().is_none() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(app.opens_the_mailbox());
}

#[test]
fn each_kind_of_a_removal_is_documented() {
    let mail = MailSize::default();
    let name = || "a-name".to_owned();
    for (goes, part) in [
        (Goes::Rule, "rule"),
        (Goes::Worker { name: name() }, "worker"),
        (Goes::Bucket { name: name(), mail }, "bucket"),
        (Goes::Calendar { events: 0 }, "calendar"),
        (Goes::Discovery { then: None }, "discovery"),
        (Goes::Sending, "sending"),
        (Goes::Routing, "routing"),
        (Goes::Dmarc, "dmarc"),
    ] {
        assert_eq!(json!(goes)["part"], part);
        documented(part);
    }
    let list = || vec![name()];
    for (why, kind) in [
        (Why::OtherMailboxes { addresses: list() }, "other_mailboxes"),
        (Why::OtherRules { addresses: list() }, "other_rules"),
        (Why::OtherSenders { workers: list() }, "other_senders"),
        (Why::NotAdded, "not_added"),
        (Why::Changed, "changed"),
        (Why::LeadsElsewhere, "leads_elsewhere"),
    ] {
        assert_eq!(json!(why)["why"], kind);
        documented(kind);
    }
    for (blocker, kind) in [
        (InTheWay::WorkerInUse { by: list() }, "worker_in_use"),
        (InTheWay::BucketInUse { by: list() }, "bucket_in_use"),
        (InTheWay::OtherFiles { bucket: name() }, "other_files"),
    ] {
        assert_eq!(json!(blocker)["blocker"], kind);
        documented(kind);
    }
    for (later, kind) in [
        (LaterMail::Bounces, "bounces"),
        (LaterMail::OtherRule, "other_rule"),
        (LaterMail::Dropped, "dropped"),
        (LaterMail::OtherProvider, "other_provider"),
    ] {
        assert_eq!(json!(later), kind);
        documented(kind);
    }
    let doc = include_str!("../cloudflare_setup.rs").replace("\n//! ", " ");
    let steps = RemovalStep::ALL.map(|step| format!("`{}`", step_name(&step)));
    let (last, first) = steps.split_last().unwrap();
    let steps = format!("{} and {last}", first.join(", "));
    assert!(doc.contains(&steps), "{steps}");
}

impl Outlives {
    /// The mailbox is made, and it is an account here that does not sync.
    fn in_use() -> (Self, Mailbox, AccountId) {
        let app = Self::new(Arc::new(MemorySecrets::new()));
        let held = held(app.fake.client(), app.planned.clone());
        let (mailbox, id) = app.runtime.block_on(async {
            let mailbox = set_up(Ok(()), held, &|_| {}).await.unwrap();
            let Mailbox {
                session, password, ..
            } = &mailbox;
            let id = quiet_jmap_account(app.service, ADDRESS, session, password).await;
            (mailbox, id)
        });
        (app, mailbox, id)
    }

    fn plan_update(&self) -> Found {
        let client = self.fake.client();
        let look = upkeep::plan_update(self.service, Some(&client), " Me@Example.com ");
        self.runtime.block_on(look)
    }

    fn update(&self, change: Option<Change>) -> Value {
        let client = self.fake.client();
        let work = upkeep::update(self.service, Some(&client), change, &|_| {});
        self.runtime.block_on(work)
    }

    fn plan_removal(&self) -> Found {
        let client = self.fake.client();
        let look = upkeep::plan_removal(self.service, Some(&client), ADDRESS);
        self.runtime.block_on(look)
    }

    /// A removal whose steps go to `hear`.
    fn remove(&self, change: Option<Change>, hear: impl Fn(RemovalStep) + Send + Sync) -> Value {
        let client = self.fake.client();
        let hear = |step, left: Option<u64>| {
            if left.is_none() {
                hear(step);
            }
        };
        let work = upkeep::remove(self.service, Some(&client), change, false, &hear);
        self.runtime.block_on(work)
    }
}

fn no_secret(json: &Value, mailbox: &Mailbox) {
    let text = json.to_string();
    assert!(!text.contains(TOKEN) && !text.contains(&mailbox.password));
}

#[test]
fn an_update_from_its_plan_to_the_version_that_works() {
    let (app, mailbox, _) = Outlives::in_use();
    let version = built_version();
    app.fake.state().make_old();
    let (json, change) = app.plan_update();
    let account = json["account"].clone();
    assert!(account.is_string());
    assert_eq!(
        json,
        json!({ "ok": true, "state": "update", "address": ADDRESS, "account": account, "now": 1, "then": version })
    );
    no_secret(&json, &mailbox);

    // The new version does not work, and then it does.
    app.fake.state().broken = Some((version, Broken::NoStore));
    let went_back = json!({ "ok": true, "state": "went_back", "version": 1 });
    assert_eq!(app.update(change), went_back);
    assert_eq!(app.calendar(), None);
    app.fake.state().broken = None;
    let done = app.update(app.plan_update().1);
    assert_eq!(
        done,
        json!({ "ok": true, "state": "done", "version": version })
    );
    assert_eq!(app.calendar(), calendar_home(&mailbox.session, version));
    let (json, change) = app.plan_update();
    assert_eq!(
        (&json["state"], &json["version"]),
        (&json!("up_to_date"), &json!(version))
    );
    assert!(change.is_none());
    // Without a plan there is nothing to do.
    assert_eq!(app.update(None), changed());

    // The token goes to its limit in the step that needs more.
    app.fake.state().make_old();
    let (_, change) = app.plan_update();
    app.fake.state().no_write = vec![Permission::Workers];
    let json = app.update(change);
    assert_eq!(
        (&json["kind"], &json["step"]),
        (&json!("permission"), &json!("upload"))
    );
}

/// The app sends the saved password only to the address that the account has.
#[test]
fn a_mailbox_that_is_not_the_one_of_the_account_is_left_alone() {
    let (app, _, id) = Outlives::in_use();
    let calls = |app: &Outlives| {
        let state = app.fake.state();
        let is_api = |c: &&fake::Call| c.what.contains(" /client/v4/");
        (state.calls.iter().filter(is_api).count(), state.calls.len())
    };
    app.fake.state().workers_dev = Some("somebody-else".into());
    app.fake.state().calls.clear();
    for (json, change) in [app.plan_update(), app.plan_removal()] {
        assert_eq!(
            (&json["ok"], &json["state"]),
            (&json!(true), &json!("other_mailbox"))
        );
        assert!(change.is_none());
    }
    let (api, all) = calls(&app);
    assert_eq!(api, all, "the password went to the other mailbox");
    app.fake.state().workers_dev = Some("lina".into());

    // The keyring has no password: nobody could see that an update works.
    let gone = app.secrets.delete(id, SecretKind::Password);
    app.runtime.block_on(gone).unwrap();
    assert_eq!(app.plan_update().0["state"], "not_answering");
    // No account here is this mailbox.
    let gone = app.service.remove_account(id);
    app.runtime.block_on(gone).unwrap();
    assert_eq!(app.plan_update().0, failed());
}

#[test]
fn a_removal_takes_the_mailbox_and_its_account() {
    let (app, mailbox, _) = Outlives::in_use();
    let (json, change) = app.plan_removal();
    no_secret(&json, &mailbox);
    for (key, value) in [
        ("ok", json!(true)),
        ("state", json!("removal")),
        ("address", json!(ADDRESS)),
        ("resumes", json!(false)),
        ("here", json!(true)),
        ("unsent", json!(0)),
        ("blockers", json!([])),
        ("later_mail", json!("bounces")),
    ] {
        assert_eq!(json[key], value, "{key}");
    }
    let fields: Vec<&String> = json.as_object().unwrap().keys().collect();
    assert_eq!(
        fields.len(),
        14,
        "a field that the doc does not name: {fields:?}"
    );
    let steps = Mutex::new(Vec::new());
    let done = app.remove(change, |step| steps.lock().unwrap().push(step));
    assert_eq!(done, json!({ "ok": true, "account": true }));
    assert_eq!(*steps.lock().unwrap(), RemovalStep::ALL);
    assert!(app.service.accounts().is_empty());
    assert_eq!(app.saved(), None);
    assert_eq!(app.plan_removal().0["state"], "no_mailbox");
}

#[test]
fn a_removal_says_what_is_in_its_way() {
    let (app, _, _) = Outlives::in_use();
    {
        let mut state = app.fake.state();
        let name = state.mailbox().0.clone();
        state.elsewhere = Some(vec![FakeRule {
            name: "mine".into(),
            enabled: true,
            to: Some("info@example.net".into()),
            action: ("worker".into(), vec![name]),
        }]);
    }
    let (json, change) = app.plan_removal();
    let blocker = &json["blockers"][0];
    assert_eq!(blocker["blocker"], "worker_in_use");
    assert_eq!(blocker["by"], json!(["info@example.net"]));
    let page = blocker["page"].as_str().unwrap();
    assert!(page.starts_with("https://dash.cloudflare.com/"), "{page}");
    assert_eq!(app.remove(change, |_| {})["step"], "check");
    assert_eq!(app.service.accounts().len(), 1);
}

/// From the first deletion on, nobody can keep the mailbox: the account's page says so.
#[test]
fn a_removal_that_stops_leaves_an_account_that_says_so() {
    let (app, mailbox, id) = Outlives::in_use();
    let is_ending = || mailbox_updates::is_ending(&app.service.account(id).unwrap());
    app.fake.state().no_write = vec![Permission::Workers];
    let json = app.remove(app.plan_removal().1, |_| {});
    assert_eq!(
        (&json["kind"], &json["step"]),
        (&json!("permission"), &json!("mark"))
    );
    assert!(!is_ending(), "nothing changed");

    app.fake.state().no_write = vec![Permission::Dns];
    let json = app.remove(app.plan_removal().1, |_| {});
    assert_eq!(json["step"], "discovery");
    assert!(is_ending());
    assert_eq!(app.plan_removal().0["resumes"], true);
    assert_eq!(app.plan_update().0["state"], "removing");

    // Another computer ended the removal, and the address has a new mailbox.
    let json = app.runtime.block_on(save(app.service, &mailbox));
    assert_eq!(json["ok"], true);
    assert!(!is_ending());
    assert!(app.calendar().is_some());
}

/// A page that goes ends the removal only before its first change.
#[test]
fn a_removal_goes_on_without_its_page_from_the_mark_on() {
    for (step, goes_on) in [("check", false), ("mark", true)] {
        let (app, _, _) = Outlives::in_use();
        let held = (Some(Arc::new(app.fake.client())), app.plan_removal().1);
        let (tell, heard, go) = holds_at(step);
        let call = Call::remove(app.service, tell, held, false);
        came_to(&heard, step);
        page(call).leave(app.service);
        drop(go);
        let ended = matches!(all(&heard).last(), Some(Told::Removed(json)) if json["ok"] == true);
        assert_eq!(ended, goes_on, "{step}");
        assert_eq!(app.service.accounts().is_empty(), goes_on, "{step}");
    }
}

/// Only Hyperbox can go back when the new version does not work.
#[test]
fn an_update_goes_on_without_its_page_from_the_upload_on() {
    let (app, _, _) = Outlives::in_use();
    app.fake.state().make_old();
    let held = (Some(Arc::new(app.fake.client())), app.plan_update().1);
    let (tell, heard, go) = holds_at("upload");
    let call = Call::update(app.service, tell, held);
    came_to(&heard, "upload");
    assert!(!call.stop());
    page(call).leave(app.service);
    drop(go);
    assert!(matches!(all(&heard).last(), Some(Told::Updated(json)) if json["state"] == "done"));
}

#[test]
fn the_demo_calls_nobody() {
    let demo = service();
    assert!(demo.is_demo());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let connect = || panic!("the demo connects");
        assert_eq!(answer(sign_in(demo, connect).await), failed());
        assert_eq!(plan(demo, None, ADDRESS).await.unwrap_err(), failed());
        assert_eq!(ready(demo).await.unwrap_err(), failed());
    });
}
