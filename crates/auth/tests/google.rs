//! Google OAuth against a fake token endpoint on 127.0.0.1 (wiremock). The browser is this test:
//! it reads the consent URL and makes the redirect request to the loopback listener itself.
//! Nothing here contacts Google or opens a browser.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hyperbox_auth::{
    Endpoints, GMAIL_SCOPE, GoogleClient, GoogleOAuth, GoogleTokens, MemorySecrets, SecretKind,
    Secrets, SignInFailure,
};
use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::source::TokenSource;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use url::Url;
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const CLIENT_ID: &str = "hyperbox-test.apps.example.com";
const CLIENT_SECRET: &str = "test-client-secret";

fn oauth_at(token: &str) -> GoogleOAuth {
    let client = GoogleClient::new(CLIENT_ID, Some(CLIENT_SECRET.into())).unwrap();
    let endpoints = Endpoints {
        authorize: Url::parse("https://accounts.example.com/o/oauth2/auth").unwrap(),
        token: Url::parse(token).unwrap(),
        userinfo: Url::parse(token).unwrap().join("/userinfo").unwrap(),
    };
    GoogleOAuth::new(client, endpoints).unwrap()
}

fn oauth(server: &MockServer) -> GoogleOAuth {
    oauth_at(&format!("{}/token", server.uri()))
}

fn tokens(access: &str, expires_in: u64) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "access_token": access,
        "expires_in": expires_in,
        "token_type": "Bearer",
        "scope": GMAIL_SCOPE,
    }))
}

fn sign_in_tokens(scope: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "access_token": "access-1",
        "expires_in": 3599,
        "refresh_token": "refresh-1",
        "token_type": "Bearer",
        "scope": scope,
    }))
}

fn revoked() -> ResponseTemplate {
    ResponseTemplate::new(400).set_body_json(json!({
        "error": "invalid_grant",
        "error_description": "Token has been expired or revoked.",
    }))
}

fn query(url: &Url) -> HashMap<String, String> {
    url.query_pairs().into_owned().collect()
}

fn form(request: &Request) -> HashMap<String, String> {
    url::form_urlencoded::parse(&request.body)
        .into_owned()
        .collect()
}

/// A GET as the browser makes it after the consent page. Returns the status and the page.
async fn browser(url: &str) -> (u16, String) {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let response = client.get(url).send().await.unwrap();
    (response.status().as_u16(), response.text().await.unwrap())
}

/// The redirect URL Google would send the browser to.
fn redirect(consent: &Url, params: &str) -> String {
    format!("{}/?{params}", query(consent)["redirect_uri"])
}

#[tokio::test]
async fn sign_in_trades_the_code_with_pkce() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(sign_in_tokens(&format!("{GMAIL_SCOPE} openid email")))
        .expect(1)
        .mount(&server)
        .await;
    let oauth = oauth(&server);

    let sign_in = oauth.sign_in().await.unwrap();
    let consent = Url::parse(sign_in.url()).unwrap();
    assert_eq!(consent.host_str(), Some("accounts.example.com"));
    let q = query(&consent);
    assert_eq!(q["client_id"], CLIENT_ID);
    assert_eq!(q["response_type"], "code");
    assert_eq!(q["scope"], format!("openid email {GMAIL_SCOPE}"));
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["access_type"], "offline");
    assert!(
        q["prompt"]
            .split_whitespace()
            .any(|p| p == "select_account")
    );
    assert_eq!(q["state"].len(), 43);
    let redirect_uri = Url::parse(&q["redirect_uri"]).unwrap();
    assert_eq!(redirect_uri.scheme(), "http");
    assert_eq!(redirect_uri.host_str(), Some("127.0.0.1"));
    assert_ne!(redirect_uri.port(), None);

    let url = redirect(
        &consent,
        &format!("state={}&code=4%2Ffake-code", q["state"]),
    );
    let (grant, (status, page)) = tokio::join!(sign_in.finish(), browser(&url));
    assert_eq!(status, 200);
    assert!(page.contains("You are signed in"), "{page}");
    let grant = grant.unwrap();
    assert_eq!(grant.refresh_token(), "refresh-1");
    assert!(!format!("{grant:?}").contains("refresh-1"));

    let requests = server.received_requests().await.unwrap();
    let sent = form(&requests[0]);
    assert_eq!(sent["grant_type"], "authorization_code");
    assert_eq!(sent["code"], "4/fake-code");
    assert_eq!(sent["redirect_uri"], q["redirect_uri"]);
    assert_eq!(sent["client_id"], CLIENT_ID);
    assert_eq!(sent["client_secret"], CLIENT_SECRET);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(sent["code_verifier"].as_bytes()));
    assert_eq!(challenge, q["code_challenge"]);

    // The grant's access token serves the first calls, without a refresh (expect(1) above).
    let tokens = GoogleTokens::from_grant(oauth, grant);
    assert_eq!(tokens.access_token().await.unwrap(), "access-1");
}

#[tokio::test]
async fn a_redirect_from_another_sign_in_gets_400_and_the_wait_goes_on() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(body_string_contains("code=right"))
        .respond_with(sign_in_tokens(&format!("{GMAIL_SCOPE} openid email")))
        .expect(1)
        .mount(&server)
        .await;
    let sign_in = oauth(&server).sign_in().await.unwrap();
    let consent = Url::parse(sign_in.url()).unwrap();
    let state = query(&consent)["state"].clone();
    // The same length as the real state, one character changed.
    let wrong: String = state
        .chars()
        .enumerate()
        .map(|(i, c)| match (i, c) {
            (0, 'A') => 'B',
            (0, _) => 'A',
            (_, c) => c,
        })
        .collect();

    let browser_side = async {
        let old_tab = browser(&redirect(&consent, &format!("state={wrong}&code=wrong"))).await;
        let forged = browser(&redirect(&consent, "error=access_denied")).await;
        let real = browser(&redirect(&consent, &format!("state={state}&code=right"))).await;
        (old_tab, forged, real)
    };
    let (grant, (old_tab, forged, real)) = tokio::join!(sign_in.finish(), browser_side);
    assert_eq!(old_tab.0, 400);
    assert!(old_tab.1.contains("another sign-in"), "{}", old_tab.1);
    assert_eq!(forged.0, 400);
    assert_eq!(real.0, 200);
    assert_eq!(grant.unwrap().refresh_token(), "refresh-1");
}

#[tokio::test]
async fn saying_no_on_the_consent_page_is_auth() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sign_in_tokens(&format!("{GMAIL_SCOPE} openid email")))
        .expect(0)
        .mount(&server)
        .await;
    let sign_in = oauth(&server).sign_in().await.unwrap();
    let consent = Url::parse(sign_in.url()).unwrap();
    let state = query(&consent)["state"].clone();

    let url = redirect(&consent, &format!("error=access_denied&state={state}"));
    let (grant, _) = tokio::join!(sign_in.finish(), browser(&url));
    assert!(matches!(grant, Err(SignInFailure::Refused(m)) if m.contains("access_denied")));
}

#[tokio::test]
async fn idle_connections_and_other_requests_do_not_stop_the_sign_in() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sign_in_tokens(&format!("{GMAIL_SCOPE} openid email")))
        .expect(1)
        .mount(&server)
        .await;
    let sign_in = oauth(&server).sign_in().await.unwrap();
    let consent = Url::parse(sign_in.url()).unwrap();
    let q = query(&consent);
    let address = q["redirect_uri"].trim_start_matches("http://").to_owned();

    let browser_side = async {
        // A preconnect that never sends, and one that sends half a request.
        let _idle = TcpStream::connect(&address).await.unwrap();
        let mut half = TcpStream::connect(&address).await.unwrap();
        half.write_all(b"GET /?state=").await.unwrap();
        let favicon = browser(&format!("{}/favicon.ico", q["redirect_uri"])).await;
        let page = browser(&redirect(&consent, &format!("state={}&code=c", q["state"]))).await;
        (favicon, page)
    };
    let (grant, (favicon, page)) = tokio::join!(sign_in.finish(), browser_side);
    assert_eq!(favicon.0, 404);
    assert_eq!(page.0, 200);
    assert_eq!(grant.unwrap().refresh_token(), "refresh-1");
}

/// The review's sequence: a request that is not the redirect ends while the redirect is still
/// arriving on another connection. `finish` must still read the redirect.
#[tokio::test]
async fn a_redirect_that_ends_after_another_request_is_read() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sign_in_tokens(&format!("{GMAIL_SCOPE} openid email")))
        .expect(1)
        .mount(&server)
        .await;
    let sign_in = oauth(&server).sign_in().await.unwrap();
    let consent = Url::parse(sign_in.url()).unwrap();
    let q = query(&consent);
    let address = q["redirect_uri"].trim_start_matches("http://").to_owned();
    let finish = tokio::spawn(sign_in.finish());

    let mut a = TcpStream::connect(&address).await.unwrap();
    let mut b = TcpStream::connect(&address).await.unwrap();
    b.write_all(b"GET /?state=").await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    a.write_all(b"GET /favicon.ico HTTP/1.1\r\n\r\n")
        .await
        .unwrap();
    assert!(read_all(&mut a).await.starts_with("HTTP/1.1 404"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let rest = format!("{}&code=c HTTP/1.1\r\n\r\n", q["state"]);
    b.write_all(rest.as_bytes()).await.unwrap();
    assert!(read_all(&mut b).await.starts_with("HTTP/1.1 200"));

    let grant = tokio::time::timeout(Duration::from_secs(5), finish)
        .await
        .expect("finish must return after the browser got its page")
        .unwrap();
    assert_eq!(grant.unwrap().refresh_token(), "refresh-1");
}

async fn read_all(stream: &mut TcpStream) -> String {
    let mut text = String::new();
    stream.read_to_string(&mut text).await.unwrap();
    text
}

#[tokio::test]
async fn a_grant_without_gmail_access_is_auth() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sign_in_tokens(
            "openid https://www.googleapis.com/auth/userinfo.email",
        ))
        .mount(&server)
        .await;
    let sign_in = oauth(&server).sign_in().await.unwrap();
    let consent = Url::parse(sign_in.url()).unwrap();
    let url = redirect(
        &consent,
        &format!("state={}&code=c", query(&consent)["state"]),
    );
    let (grant, _) = tokio::join!(sign_in.finish(), browser(&url));
    assert!(matches!(grant, Err(SignInFailure::NotGranted(m)) if m.contains("Gmail")));
}

/// A wrong client secret: Google refuses the client at the trade. A new sign-in cannot fix
/// that, so it is not a refusal.
#[tokio::test]
async fn a_refused_client_is_not_a_refusal() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({
            "error": "invalid_client",
            "error_description": "Unauthorized",
        })))
        .mount(&server)
        .await;
    let sign_in = oauth(&server).sign_in().await.unwrap();
    let consent = Url::parse(sign_in.url()).unwrap();
    let url = redirect(
        &consent,
        &format!("state={}&code=c", query(&consent)["state"]),
    );
    let (grant, _) = tokio::join!(sign_in.finish(), browser(&url));
    match grant {
        Err(failure @ SignInFailure::BadClient(_)) => {
            assert!(
                matches!(Error::from(failure), Error::Rejected(m) if m.contains("invalid_client"))
            );
        }
        other => panic!("expected BadClient, got {other:?}"),
    }
}

#[tokio::test]
async fn dropping_a_sign_in_closes_the_listener() {
    let server = MockServer::start().await;
    let sign_in = oauth(&server).sign_in().await.unwrap();
    let consent = Url::parse(sign_in.url()).unwrap();
    let address = query(&consent)["redirect_uri"]
        .trim_start_matches("http://")
        .to_owned();
    drop(sign_in);
    assert!(TcpStream::connect(&address).await.is_err());
}

#[test]
fn no_client_id_is_invalid() {
    assert!(matches!(
        GoogleClient::new(" ", None),
        Err(Error::Invalid(m)) if m.contains("HYPERBOX_GOOGLE_CLIENT_ID")
    ));
}

#[tokio::test]
async fn the_access_token_is_cached_until_near_expiry() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(tokens("access-2", 3599))
        .expect(1)
        .mount(&server)
        .await;
    let tokens = GoogleTokens::new(oauth(&server), "refresh-1".into());

    assert_eq!(tokens.access_token().await.unwrap(), "access-2");
    assert_eq!(tokens.access_token().await.unwrap(), "access-2");

    let sent = form(&server.received_requests().await.unwrap()[0]);
    assert_eq!(sent["grant_type"], "refresh_token");
    assert_eq!(sent["refresh_token"], "refresh-1");
    assert_eq!(sent["client_id"], CLIENT_ID);
    assert_eq!(sent["client_secret"], CLIENT_SECRET);
}

#[tokio::test]
async fn a_token_within_a_minute_of_expiry_is_refreshed() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(tokens("short", 30))
        .expect(2)
        .mount(&server)
        .await;
    let tokens = GoogleTokens::new(oauth(&server), "refresh-1".into());
    tokens.access_token().await.unwrap();
    tokens.access_token().await.unwrap();
}

#[tokio::test]
async fn concurrent_callers_share_one_refresh() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(tokens("shared", 3599).set_delay(Duration::from_millis(300)))
        .expect(1)
        .mount(&server)
        .await;
    let tokens = Arc::new(GoogleTokens::new(oauth(&server), "refresh-1".into()));

    let mut callers = tokio::task::JoinSet::new();
    for _ in 0..16 {
        let tokens = Arc::clone(&tokens);
        callers.spawn(async move { tokens.access_token().await });
    }
    for token in callers.join_all().await {
        assert_eq!(token.unwrap(), "shared");
    }
}

#[tokio::test]
async fn a_failed_refresh_is_shared_by_waiting_callers_and_retried_later() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(503)
                .insert_header("Retry-After", "20")
                .set_delay(Duration::from_millis(300)),
        )
        .expect(2)
        .mount(&server)
        .await;
    let tokens = Arc::new(GoogleTokens::new(oauth(&server), "refresh-1".into()));

    let mut callers = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let tokens = Arc::clone(&tokens);
        callers.spawn(async move { tokens.access_token().await });
    }
    for token in callers.join_all().await {
        assert!(matches!(
            token,
            Err(Error::Server {
                retry_after: Some(20),
                ..
            })
        ));
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
    // A caller after the failure tries again.
    assert!(tokens.access_token().await.unwrap_err().is_transient());
}

#[tokio::test]
async fn a_revoked_refresh_token_is_auth_without_more_requests() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(revoked())
        .expect(1)
        .mount(&server)
        .await;
    let tokens = GoogleTokens::new(oauth(&server), "refresh-1".into());
    for _ in 0..3 {
        assert!(matches!(
            tokens.access_token().await,
            Err(Error::Auth(m)) if m.contains("invalid_grant")
        ));
    }
}

/// Google changes the refresh token once: the first answer has `refresh-2` and an access token
/// that is already near expiry, so the second call refreshes with `refresh-2`.
async fn rotating_endpoint() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(body_string_contains("refresh_token=refresh-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "expired",
            "expires_in": 0,
            "refresh_token": "refresh-2",
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(body_string_contains("refresh_token=refresh-2"))
        .respond_with(tokens("access-3", 3599))
        .expect(1)
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn a_new_refresh_token_from_google_is_used_and_saved() {
    let server = rotating_endpoint().await;
    let secrets = Arc::new(MemorySecrets::new());
    let account = AccountId(4);
    let tokens = GoogleTokens::new(oauth(&server), "refresh-1".into())
        .saving_to(Arc::clone(&secrets) as Arc<dyn Secrets>, account);

    assert_eq!(tokens.access_token().await.unwrap(), "expired");
    assert_eq!(
        secrets
            .load(account, SecretKind::RefreshToken)
            .await
            .unwrap()
            .as_deref(),
        Some("refresh-2")
    );
    assert_eq!(tokens.access_token().await.unwrap(), "access-3");
}

/// A keyring that fails every call.
struct BrokenKeyring;

impl Secrets for BrokenKeyring {
    fn store<'a>(&'a self, _: AccountId, _: SecretKind, _: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Err(Error::Storage("the keyring is locked".into())) })
    }

    fn load(&self, _: AccountId, _: SecretKind) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(async { Err(Error::Storage("the keyring is locked".into())) })
    }

    fn delete(&self, _: AccountId, _: SecretKind) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Err(Error::Storage("the keyring is locked".into())) })
    }
}

#[tokio::test]
async fn a_failed_save_of_a_new_refresh_token_is_not_fatal() {
    let server = rotating_endpoint().await;
    let tokens = GoogleTokens::new(oauth(&server), "refresh-1".into())
        .saving_to(Arc::new(BrokenKeyring), AccountId(4));
    assert_eq!(tokens.access_token().await.unwrap(), "expired");
    assert_eq!(tokens.access_token().await.unwrap(), "access-3");
}

#[tokio::test]
async fn a_huge_expires_in_does_not_panic_and_is_cached() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(tokens("long", u64::MAX))
        .expect(1)
        .mount(&server)
        .await;
    let tokens = GoogleTokens::new(oauth(&server), "refresh-1".into());
    assert_eq!(tokens.access_token().await.unwrap(), "long");
    assert_eq!(tokens.access_token().await.unwrap(), "long");
}

#[tokio::test]
async fn no_token_endpoint_is_offline() {
    // A port that was free a moment ago: nothing listens there.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let tokens = GoogleTokens::new(
        oauth_at(&format!("http://127.0.0.1:{port}/token")),
        "refresh-1".into(),
    );
    assert!(matches!(
        tokens.access_token().await,
        Err(Error::Offline(_))
    ));
}

#[tokio::test]
async fn an_unreadable_answer_is_a_server_error() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>"))
        .mount(&server)
        .await;
    let tokens = GoogleTokens::new(oauth(&server), "refresh-1".into());
    assert!(matches!(
        tokens.access_token().await,
        Err(Error::Server { .. })
    ));
}

#[tokio::test]
async fn invalidating_the_current_token_refreshes_once_and_an_older_one_does_nothing() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(tokens("first", 3599))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(tokens("second", 3599))
        .expect(1)
        .mount(&server)
        .await;
    let tokens = GoogleTokens::new(oauth(&server), "refresh-1".into());
    assert_eq!(tokens.access_token().await.unwrap(), "first");

    tokens.invalidate("older-token");
    assert_eq!(tokens.access_token().await.unwrap(), "first");

    tokens.invalidate("first");
    assert_eq!(tokens.access_token().await.unwrap(), "second");
    assert_eq!(tokens.access_token().await.unwrap(), "second");
    // The old token refused late does not drop the new one.
    tokens.invalidate("first");
    assert_eq!(tokens.access_token().await.unwrap(), "second");
}

#[tokio::test]
async fn calendar_consent_requires_the_selected_account_and_calendar_permission() {
    use hyperbox_auth::CALENDAR_READONLY_SCOPE;
    for (scope, address, verified, succeeds) in [
        (CALENDAR_READONLY_SCOPE, "P@example.com", true, true),
        (CALENDAR_READONLY_SCOPE, "other@example.com", true, false),
        (CALENDAR_READONLY_SCOPE, "p@example.com", false, false),
        (GMAIL_SCOPE, "p@example.com", true, false),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/token"))
            .respond_with(sign_in_tokens(&format!("{scope} email openid")))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/userinfo"))
            .and(wiremock::matchers::header(
                "Authorization",
                "Bearer access-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "email": address,
                "email_verified": verified
            })))
            .expect(if scope == CALENDAR_READONLY_SCOPE {
                1
            } else {
                0
            })
            .mount(&server)
            .await;
        let sign_in = oauth(&server)
            .sign_in_for_calendar("p@example.com")
            .await
            .unwrap();
        let consent = Url::parse(sign_in.url()).unwrap();
        let q = query(&consent);
        assert_eq!(
            q["scope"],
            format!("openid email {CALENDAR_READONLY_SCOPE}")
        );
        assert_eq!(q["login_hint"], "p@example.com");
        let url = redirect(&consent, &format!("state={}&code=test-code", q["state"]));
        let (outcome, (status, page)) = tokio::join!(sign_in.finish(), browser(&url));
        assert_eq!(outcome.is_ok(), succeeds, "{outcome:?}");
        assert_eq!(status == 200, succeeds, "{page}");
        // The browser page says how the sign-in ended: it waited for the account check.
        match outcome {
            Ok(_) => assert!(page.contains("You are signed in to Google"), "{page}"),
            Err(SignInFailure::WrongAccount { expected, got }) => {
                assert_eq!(
                    (expected.as_str(), got.as_str()),
                    ("p@example.com", address)
                );
                assert!(
                    page.contains(
                        "You signed in as other@example.com. Go back to Hyperbox and choose \
                         p@example.com on the Google page."
                    ),
                    "{page}"
                );
                let error = Error::from(SignInFailure::WrongAccount { expected, got });
                assert!(matches!(&error, Error::Auth(m) if !m.contains("example.com")));
            }
            Err(SignInFailure::Refused(_) | SignInFailure::NotGranted(_)) => {
                assert!(page.contains("Access not given"))
            }
            Err(other) => {
                assert!(!matches!(other, SignInFailure::BadClient(_)));
                assert!(page.contains("Sign-in did not finish"), "{page}");
            }
        }
    }
}

#[tokio::test]
async fn calendar_refresh_rotation_keeps_mail_credentials() {
    let server = rotating_endpoint().await;
    let secrets = Arc::new(MemorySecrets::new());
    let id = AccountId(4);
    for kind in [SecretKind::RefreshToken, SecretKind::Password] {
        secrets.store(id, kind, "mail-credential").await.unwrap();
    }
    let tokens = GoogleTokens::new(oauth(&server), "refresh-1".into())
        .saving_calendar_to(secrets.clone(), id);
    assert_eq!(tokens.access_token().await.unwrap(), "expired");
    assert_eq!(tokens.access_token().await.unwrap(), "access-3");
    assert_eq!(
        secrets
            .load(id, SecretKind::CalendarRefreshToken)
            .await
            .unwrap()
            .as_deref(),
        Some("refresh-2")
    );
    tokens.retire().await;
    assert!(matches!(tokens.access_token().await, Err(Error::Auth(_))));
    for kind in [SecretKind::RefreshToken, SecretKind::Password] {
        assert_eq!(
            secrets.load(id, kind).await.unwrap().as_deref(),
            Some("mail-credential")
        );
    }
}
