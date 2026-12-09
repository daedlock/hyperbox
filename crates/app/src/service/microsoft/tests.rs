//! The Microsoft flows against a fake token endpoint on 127.0.0.1 (wiremock). The test reads the
//! consent URL and calls the loopback listener. Nothing here contacts Microsoft or opens a
//! browser. Every access token the fake gives is about to expire, and every refresh is refused,
//! so no loop opens a mail connection: it stops at sign-in needed.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hyperbox_auth::{
    MICROSOFT_CALENDAR_SCOPE, MICROSOFT_IMAP_SCOPE, MICROSOFT_MAIL_SCOPE, MICROSOFT_SMTP_SCOPE,
    SecretKind, Secrets,
};
use hyperbox_conformance::mail::{Fake, imap_folders};
use hyperbox_core::contract::model::{Address, Draft};
use hyperbox_core::contract::model::{
    Issuer, MailBackend, MailSemantics, ServiceConfig, SubmitBackend,
};
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::{MailSubmission, SentCopy};
use hyperbox_core::contract::{Blocked, BoxFuture, Result};
use hyperbox_sync::{AccountState, DEFAULT_POLL, Event, OutboxState, Service as SyncService};
use serde_json::json;
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::super::gmail::tests::{
    MICROSOFT_CLIENT, Test, browser, browser_page, ok, opener, revoked, save,
};
use super::super::sign_in::done_text;
use super::*;

const ADDRESS: &str = "you@work.example.com";
const LONG: Duration = Duration::from_secs(60);
const TOKEN: &str = "/microsoft/token";

/// An `id_token` as Microsoft's token endpoint gives it (the signature is not checked).
fn id_token(email: &str) -> String {
    let claims = json!({
        "aud": MICROSOFT_CLIENT,
        "iss": "https://login.microsoftonline.com/9188040d-6c67-4c5b-b112-36a304b66dad/v2.0",
        "email": email,
        "preferred_username": email,
    });
    format!(
        "eyJhbGciOiJSUzI1NiJ9.{}.c2lnbmF0dXJl",
        URL_SAFE_NO_PAD.encode(claims.to_string())
    )
}

/// The code exchange gives `refresh_token` for `email`, with an access token that is about to
/// expire, so the first use refreshes.
async fn code_exchange(server: &MockServer, email: &str, refresh_token: &str) {
    trade(
        server,
        ok(json!({
            "access_token": "access-signed-in",
            "expires_in": 30,
            "refresh_token": refresh_token,
            "token_type": "Bearer",
            "scope": format!("{MICROSOFT_IMAP_SCOPE} {MICROSOFT_SMTP_SCOPE}"),
            "id_token": id_token(email),
        })),
    )
    .await;
}

async fn trade(server: &MockServer, answer: ResponseTemplate) {
    Mock::given(method("POST"))
        .and(path(TOKEN))
        .and(body_string_contains("grant_type=authorization_code"))
        .respond_with(answer)
        .mount(server)
        .await;
}

/// Every refresh is refused: the grant is revoked.
async fn refused_refresh(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path(TOKEN))
        .and(body_string_contains("grant_type=refresh_token"))
        .respond_with(revoked())
        .mount(server)
        .await;
}

fn form(request: &Request) -> std::collections::HashMap<String, String> {
    url::form_urlencoded::parse(&request.body)
        .into_owned()
        .collect()
}

impl Test {
    /// The requests to Microsoft's token endpoint, as forms.
    fn microsoft_requests(&self) -> Vec<std::collections::HashMap<String, String>> {
        self.block_on(self.server.received_requests())
            .unwrap()
            .iter()
            .filter(|r| r.url.path() == TOKEN)
            .map(form)
            .collect()
    }
}

/// A Microsoft Account as an earlier sign-in saved it.
fn saved(address: &str) -> Account {
    microsoft_account(address.into(), "Microsoft 365".into(), 1)
}

/// A new Microsoft Account reads, sends and reads its calendar on Graph, Outlook.com
/// and Microsoft 365 alike: no IMAP switch, and an admin's IMAP block does not stop it.
#[test]
fn a_new_account_is_on_graph_with_its_limits_and_its_graph_calendar() {
    let oauth = CredentialRef::OAuth {
        grant: GrantId::Mail,
    };
    let account = microsoft_account(ADDRESS.into(), "Work".into(), 2);
    assert_eq!(account.profile, ProfileId::Microsoft);
    assert_eq!(
        account.mail,
        ServiceConfig::new(MailBackend::Graph, oauth.clone())
    );
    assert_eq!(
        account.submit,
        ServiceConfig::new(SubmitBackend::Graph, oauth.clone())
    );
    assert_eq!(
        account.calendar,
        Some(ServiceConfig::new(
            CalendarBackend::Graph,
            CredentialRef::SameAsMail
        ))
    );
    assert_eq!(account.semantics.max_connections, 3);
    assert_eq!(account.semantics.poll, Duration::from_secs(120));
    assert_eq!(
        account.semantics,
        MailSemantics {
            max_connections: 3,
            poll: Duration::from_secs(120),
            ..MailSemantics::folders()
        }
    );
    assert_eq!(account.settings, json!({ "sync_days": SYNC_DAYS }));
    let outlook = microsoft_account("you@outlook.com".into(), "Outlook".into(), 2);
    assert_eq!(
        (outlook.mail, outlook.submit),
        (
            ServiceConfig::new(MailBackend::Graph, oauth.clone()),
            ServiceConfig::new(SubmitBackend::Graph, oauth)
        )
    );
}

/// The `tid` of the sign-in says "personal", not the address: a personal Microsoft
/// account on gmail.com is named as Outlook.com, a work account as Microsoft 365.
#[test]
fn a_new_account_is_named_by_the_tenant_of_its_sign_in() {
    for (address, tid, name) in [
        (
            "you@gmail.com",
            "9188040d-6c67-4c5b-b112-36a304b66dad",
            "Outlook",
        ),
        (
            "you@outlook.com",
            "00000000-0000-0000-0000-0000000000aa",
            "Microsoft 365",
        ),
    ] {
        let test = Test::start("ms-tid", LONG, |rt, server, _, _| {
            let claims = json!({ "aud": MICROSOFT_CLIENT, "email": address, "tid": tid });
            let id_token = format!(
                "eyJhbGciOiJSUzI1NiJ9.{}.c2lnbmF0dXJl",
                URL_SAFE_NO_PAD.encode(claims.to_string())
            );
            rt.block_on(async {
                trade(
                    server,
                    ok(json!({
                        "access_token": "access-signed-in",
                        "expires_in": 30,
                        "refresh_token": "ms-refresh-1",
                        "token_type": "Bearer",
                        "scope": format!("{MICROSOFT_IMAP_SCOPE} {MICROSOFT_SMTP_SCOPE}"),
                        "id_token": id_token,
                    })),
                )
                .await;
                refused_refresh(server).await;
            });
        });
        let s = &test.service;
        let (open, opened) = opener();
        let (signed_in, _) = test.block_on(async {
            tokio::join!(
                s.sign_in_with_microsoft(None, open),
                browser(opened, "code=fake")
            )
        });
        signed_in.unwrap();
        let account = test.block_on(s.add_microsoft_account()).unwrap();
        assert_eq!(account.name, name, "{address}");
    }
}

#[test]
fn microsoft_sign_in_waits_for_add_then_saves_a_graph_account() {
    let test = Test::start("ms-add", LONG, |rt, server, _, _| {
        rt.block_on(async {
            code_exchange(server, ADDRESS, "ms-refresh-1").await;
            refused_refresh(server).await;
        });
    });
    let s = &test.service;

    let (open, opened) = opener();
    // The page offers the address Hyperbox knows first (an account from another mail app).
    let (page, url) = std::sync::mpsc::channel();
    let open = move |consent: &str| {
        let _ = page.send(consent.to_owned());
        open(consent)
    };
    let (signed_in, status) = test.block_on(async {
        tokio::join!(
            s.sign_in_with_microsoft(Some(ADDRESS.into()), open),
            browser(opened, "code=fake")
        )
    });
    assert_eq!(status, 200);
    let url = url::Url::parse(&url.recv().unwrap()).unwrap();
    assert!(
        url.query_pairs()
            .any(|(key, value)| key == "login_hint" && value == ADDRESS),
        "{url}"
    );
    assert_eq!(
        signed_in.unwrap(),
        SignedInSummary {
            address: ADDRESS.into(),
            mail: "graph.microsoft.com".into(),
            sending: "graph.microsoft.com".into(),
        }
    );
    // Nothing is saved until "Add account".
    assert!(s.accounts().is_empty());

    let mut events = s.engine.events();
    let account = test.block_on(s.add_microsoft_account()).unwrap();
    assert_eq!(
        account,
        Account {
            id: account.id,
            ..saved(ADDRESS)
        }
    );
    assert_eq!(s.account(account.id), Some(account.clone()));
    assert_eq!(
        test.refresh_token(account.id).as_deref(),
        Some("ms-refresh-1")
    );
    assert_eq!(done_text(&account, false), "Microsoft 365 added");
    // The mail and calendar loops ask for one Graph token (with `Mail.ReadWrite`, never the
    // IMAP and SMTP one) with the saved refresh token. Microsoft refuses the first refresh, so
    // both need sign-in and nothing asks again (one secret, one pause): no Graph connection.
    let mut paused = (false, false);
    test.block_on(async {
        tokio::time::timeout(LONG, async {
            while paused != (true, true) {
                match events.recv().await {
                    Ok(Event::Account { account: a, state }) if a == account.id => {
                        paused.0 |= state == AccountState::SignInNeeded;
                    }
                    Ok(Event::CalendarState { account: a, state }) if a == account.id => {
                        paused.1 |= state == AccountState::SignInNeeded;
                    }
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(e) => panic!("{e}"),
                }
            }
        })
        .await
    })
    .expect("mail and calendar need sign-in");
    let requests = test.microsoft_requests();
    assert_eq!(requests.len(), 2, "{requests:?}");
    let refresh = &requests[1];
    assert_eq!(refresh["refresh_token"], "ms-refresh-1");
    let scope = &refresh["scope"];
    assert!(
        scope.contains(MICROSOFT_MAIL_SCOPE)
            && scope.contains(MICROSOFT_CALENDAR_SCOPE)
            && !scope.contains(MICROSOFT_IMAP_SCOPE),
        "one Graph resource: {scope}"
    );
    assert!(
        requests
            .iter()
            .all(|r| r["client_id"] == MICROSOFT_CLIENT && !r.contains_key("client_secret")),
        "a public client, never a secret"
    );
    // A second "Add account" has nothing to add.
    assert!(matches!(
        test.block_on(s.add_microsoft_account()),
        Err(SignInError::Failed(Error::Invalid(_)))
    ));
}

#[test]
fn use_another_account_saves_nothing() {
    let test = Test::start("ms-discard", LONG, |rt, server, _, _| {
        rt.block_on(code_exchange(server, ADDRESS, "ms-refresh-1"));
    });
    let s = &test.service;
    let (open, opened) = opener();
    let (signed_in, _) = test.block_on(async {
        tokio::join!(
            s.sign_in_with_microsoft(None, open),
            browser(opened, "code=fake")
        )
    });
    signed_in.unwrap();
    assert!(s.discard_microsoft_sign_in());
    assert!(!s.discard_microsoft_sign_in(), "nothing waits after it");
    assert!(test.block_on(s.add_microsoft_account()).is_err());
    assert!(s.accounts().is_empty());
    assert_eq!(test.refresh_token(AccountId(1)), None);
}

#[test]
fn an_added_microsoft_address_is_refused() {
    let test = Test::start("ms-twice", LONG, |rt, server, dir, secrets| {
        save(rt, dir, secrets, saved(ADDRESS), Some("old"));
        rt.block_on(async {
            code_exchange(server, "You@Work.Example.com", "ms-refresh-1").await;
            refused_refresh(server).await;
        });
    });
    let s = &test.service;
    let (open, opened) = opener();
    let (signed_in, _) = test.block_on(async {
        tokio::join!(
            s.sign_in_with_microsoft(None, open),
            browser(opened, "code=fake")
        )
    });
    assert!(matches!(signed_in, Err(SignInError::AlreadyAdded(_))));
    assert_eq!(s.accounts().len(), 1);
}

#[test]
fn sign_in_again_works_for_microsoft() {
    let mut id = AccountId(0);
    let test = Test::start("ms-again", LONG, |rt, server, dir, secrets| {
        id = save(rt, dir, secrets, saved(ADDRESS), Some("ms-old"));
        rt.block_on(async {
            code_exchange(server, "You@Work.Example.com", "ms-new").await;
            refused_refresh(server).await;
        });
    });
    let s = &test.service;
    test.wait_for(id, |s| *s == AccountState::SignInNeeded);
    assert_eq!(test.microsoft_requests()[0]["refresh_token"], "ms-old");

    let (open, opened) = opener();
    let (again, _) =
        test.block_on(async { tokio::join!(s.reconnect(id, open), browser(opened, "code=fake")) });
    let account = again.unwrap();
    assert_eq!(
        done_text(&account, true),
        "Microsoft 365 is signed in again"
    );
    assert_eq!(test.refresh_token(id).as_deref(), Some("ms-new"));
    // The running loop took the new grant: its next token request sends the new refresh token.
    let deadline = std::time::Instant::now() + LONG;
    while !test
        .microsoft_requests()
        .iter()
        .any(|r| r.get("refresh_token").is_some_and(|t| t == "ms-new"))
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the loop never used the new grant"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn sign_in_again_with_another_microsoft_account_is_refused() {
    let mut id = AccountId(0);
    let test = Test::start("ms-wrong", LONG, |rt, server, dir, secrets| {
        id = save(rt, dir, secrets, saved(ADDRESS), Some("ms-old"));
        rt.block_on(async {
            code_exchange(server, "someone.else@example.com", "ms-new").await;
            refused_refresh(server).await;
        });
    });
    let s = &test.service;
    let (open, opened) = opener();
    let (again, (_, page)) = test
        .block_on(async { tokio::join!(s.reconnect(id, open), browser_page(opened, "code=fake")) });
    assert!(
        page.contains("<h1 id=\"title\">Wrong account</h1>"),
        "{page}"
    );
    assert!(page.contains("on the Microsoft page"), "{page}");
    let error = again.unwrap_err();
    assert_eq!(error.state(), "wrongAccount");
    assert_eq!(
        error.text_for(Issuer::Microsoft),
        format!(
            "You signed in as someone.else@example.com. Sign in with {ADDRESS} to fix this account."
        )
    );
    assert_eq!(test.refresh_token(id).as_deref(), Some("ms-old"));
}

/// Answers a token server can give that are not a sign-in: no panic, no account, and no token,
/// code or secret in the text the person or a report sees.
#[test]
fn untrusted_token_answers_add_nothing_and_leak_nothing() {
    let id_token = |email: &str| id_token(email);
    let answers: Vec<(&str, ResponseTemplate)> = vec![
        (
            "no id_token",
            ok(json!({ "access_token": "secret-access", "expires_in": 3599,
                       "refresh_token": "secret-refresh" })),
        ),
        (
            "a malformed id_token",
            ok(json!({ "access_token": "secret-access", "expires_in": 3599,
                       "refresh_token": "secret-refresh",
                       "id_token": id_token("x@example.com").replace('.', "!") })),
        ),
        (
            "no refresh token",
            ok(json!({ "access_token": "secret-access", "expires_in": 3599,
                       "id_token": id_token(ADDRESS) })),
        ),
        ("not JSON", ResponseTemplate::new(200).set_body_string("secret-refresh <html>")),
        ("a huge expiry", ok(json!({ "access_token": "secret-access", "expires_in": u64::MAX,
                       "refresh_token": "secret-refresh", "id_token": "a.b" }))),
        (
            "admin consent",
            ResponseTemplate::new(400).set_body_json(json!({
                "error": "invalid_grant",
                "error_description": "AADSTS65001: The user or administrator has not consented to use the application.",
                "suberror": "consent_required",
            })),
        ),
        ("a server error", ResponseTemplate::new(503).set_body_string("secret-refresh")),
    ];
    for (n, (what, answer)) in answers.into_iter().enumerate() {
        let test = Test::start(&format!("ms-bad-{n}"), LONG, |rt, server, _, _| {
            rt.block_on(trade(server, answer));
        });
        let s = &test.service;
        let (open, opened) = opener();
        let (signed_in, _) = test.block_on(async {
            tokio::join!(
                s.sign_in_with_microsoft(None, open),
                browser(opened, "code=secret-code")
            )
        });
        let error = signed_in.expect_err(what);
        let shown = format!(
            "{} {} {error:?}",
            error.text_for(Issuer::Microsoft),
            error.details()
        );
        for secret in ["secret-access", "secret-refresh", "secret-code"] {
            assert!(!shown.contains(secret), "{what}: {shown}");
        }
        assert!(!s.discard_microsoft_sign_in(), "{what}: nothing waits");
        assert!(s.accounts().is_empty(), "{what}");
    }
}

/// Microsoft's `error_description` holds trace, correlation and client ids and a timestamp. The
/// text, Details and the log line keep only the error name and the AADSTS number.
#[test]
fn microsofts_trace_and_client_ids_stay_out_of_text_details_and_log() {
    let description = |code: &str, text: &str| {
        format!(
            "{code}: {text} Trace ID: 11111111-trace Correlation ID: 22222222-corr Timestamp: \
             2026-11-19 10:00:00Z"
        )
    };
    let answers = [
        (
            "expired code",
            json!({
                "error": "invalid_grant",
                "error_description": description("AADSTS70008", "The provided authorization code has expired."),
                "error_codes": [70008],
                "timestamp": "2026-11-19 10:00:00Z",
                "trace_id": "11111111-trace",
                "correlation_id": "22222222-corr",
            }),
            "failed",
            "AADSTS70008",
        ),
        (
            "unknown client",
            json!({
                "error": "unauthorized_client",
                "error_description": description(
                    "AADSTS700016",
                    &format!("Application with identifier '{MICROSOFT_CLIENT}' was not found in the directory 'work.example.com'."),
                ),
                "error_codes": [700016],
            }),
            "badClient",
            "AADSTS700016",
        ),
    ];
    for (n, (what, body, state, code)) in answers.into_iter().enumerate() {
        let test = Test::start(&format!("ms-ids-{n}"), LONG, |rt, server, _, _| {
            rt.block_on(trade(
                server,
                ResponseTemplate::new(400).set_body_json(body),
            ));
        });
        let s = &test.service;
        let (open, opened) = opener();
        let (signed_in, _) = test.block_on(async {
            tokio::join!(
                s.sign_in_with_microsoft(None, open),
                browser(opened, "code=fake")
            )
        });
        let error = signed_in.expect_err(what);
        assert_eq!(error.state(), state, "{what}: {error:?}");
        let log = refused_log("Microsoft", &error).unwrap_or_default();
        let shown = format!(
            "{} | {} | {log} | {error:?}",
            error.text_for(Issuer::Microsoft),
            error.details()
        );
        assert!(shown.contains(code), "{what}: {shown}");
        for id in [
            "trace",
            "corr",
            "Timestamp",
            "2026",
            MICROSOFT_CLIENT,
            "work.example.com",
        ] {
            assert!(!shown.contains(id), "{what}: {id} in {shown}");
        }
    }
}

/// "Need admin approval" in the browser is not the person's no: the sign-in says
/// that the admin must allow Hyperbox, and Details has the admin-consent page to give them.
#[test]
fn a_sign_in_that_needs_admin_approval_gives_the_admin_page() {
    let test = Test::start("ms-admin", LONG, |_, _, _, _| {});
    let s = &test.service;
    let (open, opened) = opener();
    let (signed_in, _) = test.block_on(async {
        tokio::join!(
            s.sign_in_with_microsoft(None, open),
            browser(
                opened,
                "error=access_denied&error_description=AADSTS90094%3A+admin+permission"
            )
        )
    });
    let error = signed_in.unwrap_err();
    assert_eq!(
        error.text_for(Issuer::Microsoft),
        "Your organization's admin must allow Hyperbox first."
    );
    assert!(
        error.details().contains("adminconsent?client_id="),
        "{}",
        error.details()
    );
    assert!(s.accounts().is_empty());
}

#[test]
fn every_error_names_microsoft_where_google_named_google() {
    let file = std::path::PathBuf::from("/home/me/.config/hyperbox/microsoft.env");
    let errors = [
        SignInError::NotSetUp(hyperbox_auth::ClientError::NotSetUp { file }),
        SignInError::BadClient("AADSTS700016".into()),
        SignInError::Denied("access_denied".into()),
        SignInError::TimedOut,
    ];
    for error in errors {
        let text = error.text_for(Issuer::Microsoft);
        assert!(
            !text.contains("Google") && !text.contains("Gmail"),
            "{text}"
        );
        assert!(!text.contains("AADSTS"), "{text}");
    }
    let bad_client = SignInError::BadClient(String::new()).text_for(Issuer::Microsoft);
    assert!(
        bad_client.contains("HYPERBOX_MICROSOFT_CLIENT_ID"),
        "{bad_client}"
    );
}

/// A submission whose first send has a grant without `Mail.Send`: SMTP
/// AUTH is off, and the Graph token request gives `AADSTS65001`. Every later send goes out.
#[derive(Default)]
struct NoMailSendFirst {
    sends: std::sync::atomic::AtomicUsize,
}

impl MailSubmission for NoMailSendFirst {
    fn send<'a>(&'a self, _: &'a [u8], _: Option<&'a str>) -> BoxFuture<'a, Result<SentCopy>> {
        let first = self.sends.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
        Box::pin(async move {
            if first {
                Err(Error::Blocked {
                    reason: Blocked::AdminConsent,
                    help: None,
                })
            } else {
                Ok(SentCopy::ServerKept(None))
            }
        })
    }
}

#[test]
fn sign_in_again_clears_a_submit_block_and_sends_the_queued_message_once() {
    let test = Test::start("ms-again-blocked", LONG, |rt, server, _, _| {
        rt.block_on(code_exchange(server, ADDRESS, "ms-new"));
    });
    let s = &test.service;
    // The Account's loop reads from a fake mailbox and sends through the scripted submission;
    // its token source is the one the backends keep for a sign-in again.
    let id = test.block_on(s.engine.add_account(saved(ADDRESS))).unwrap();
    let account = Account {
        id,
        ..saved(ADDRESS)
    };
    test.block_on(test.secrets.store(id, SecretKind::RefreshToken, "ms-old"))
        .unwrap();
    s.accounts.send_modify(|map| {
        map.insert(id, account.clone());
    });
    s.backends.build(&account).unwrap();
    let submit = Arc::new(NoMailSendFirst::default());
    let session = Session {
        mail: Fake::new(imap_folders()),
        submit: submit.clone(),
        calendar: None,
    };
    s.engine.start(id, session, DEFAULT_POLL).unwrap();

    let draft = Draft {
        to: vec![Address {
            name: None,
            email: "sam@example.com".into(),
        }],
        subject: "Plans".into(),
        text: "See you there.".into(),
        ..Draft::default()
    };
    let message = test
        .block_on(async {
            let message = s.engine.send(id, draft, None, None).await?;
            s.engine.send_now(message).await.map(|()| message)
        })
        .unwrap();
    let outbox = |want: &dyn Fn(Option<&OutboxState>) -> bool| {
        let deadline = std::time::Instant::now() + LONG;
        loop {
            let items = test.block_on(s.engine.outbox()).unwrap();
            let state = items.iter().find(|i| i.id == message).map(|i| &i.state);
            if want(state) {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "{state:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let sends = || submit.sends.load(std::sync::atomic::Ordering::SeqCst);
    let deadline = std::time::Instant::now() + LONG;
    while !s.engine.blocked(id).contains_key(&SyncService::Submit) {
        assert!(std::time::Instant::now() < deadline, "Submit never blocked");
        std::thread::sleep(Duration::from_millis(10));
    }
    outbox(&|state| state == Some(&OutboxState::Queued));
    // A wake (as a sign-in again did before) leaves a blocked service alone.
    s.engine.wake(id);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(sends(), 1);

    let (open, opened) = opener();
    let (again, _) =
        test.block_on(async { tokio::join!(s.reconnect(id, open), browser(opened, "code=fake")) });
    again.unwrap();

    outbox(&|state| state.is_none());
    assert_eq!(sends(), 2, "the blocked try, then one send");
    assert!(s.engine.blocked(id).is_empty());
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(sends(), 2, "sent once");
}
