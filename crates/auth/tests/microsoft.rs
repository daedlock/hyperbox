//! Microsoft OAuth against a fake token endpoint on 127.0.0.1 (wiremock): one sign-in for two
//! resources, one refresh token for both, and a rotated refresh token at every refresh. The
//! browser is this test. Nothing here contacts Microsoft.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hyperbox_auth::{
    Endpoints, GOOGLE_MAIL, MICROSOFT, MICROSOFT_CALENDAR_SCOPE, MICROSOFT_GRAPH,
    MICROSOFT_GRAPH_MAIL, MICROSOFT_IMAP_SCOPE, MICROSOFT_MAIL, MICROSOFT_MAIL_SCOPE,
    MICROSOFT_SEND_SCOPE, MICROSOFT_SMTP_SCOPE, MemorySecrets, OAuth, OAuthClient, SecretKind,
    Secrets, Tokens,
};
use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::source::TokenSource;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use serde_json::json;
use sha2::{Digest, Sha256};
use url::Url;
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const CLIENT_ID: &str = "00000000-0000-0000-0000-00000000c11e";
const ACCOUNT: AccountId = AccountId(7);

fn oauth(server: &MockServer) -> OAuth {
    let client = OAuthClient::new(&MICROSOFT, CLIENT_ID, None).unwrap();
    let endpoints = Endpoints {
        authorize: Url::parse("https://login.example.com/common/oauth2/v2.0/authorize").unwrap(),
        token: Url::parse(&format!("{}/token", server.uri())).unwrap(),
        userinfo: Url::parse(&format!("{}/userinfo", server.uri())).unwrap(),
    };
    OAuth::new(client, endpoints).unwrap()
}

fn form(request: &Request) -> HashMap<String, String> {
    url::form_urlencoded::parse(&request.body)
        .into_owned()
        .collect()
}

fn query(url: &Url) -> HashMap<String, String> {
    url.query_pairs().into_owned().collect()
}

/// A GET as the browser makes it after the consent page. Returns the status.
async fn browser(url: &str) -> u16 {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    client.get(url).send().await.unwrap().status().as_u16()
}

/// An `id_token` as Microsoft's token endpoint gives it (the signature is not checked).
fn id_token(audience: &str, email: &str) -> String {
    let claims = json!({
        "aud": audience,
        "iss": "https://login.microsoftonline.com/9188040d-6c67-4c5b-b112-36a304b66dad/v2.0",
        "email": email,
        "preferred_username": email,
    });
    format!(
        "eyJhbGciOiJSUzI1NiJ9.{}.c2lnbmF0dXJl",
        URL_SAFE_NO_PAD.encode(claims.to_string())
    )
}

fn code_answer(refresh_token: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "access_token": "mail-from-sign-in",
        "expires_in": 3599,
        "refresh_token": refresh_token,
        "token_type": "Bearer",
        "scope": format!("{MICROSOFT_IMAP_SCOPE} {MICROSOFT_SMTP_SCOPE}"),
        "id_token": id_token(CLIENT_ID, "p@example.com"),
    }))
}

fn invalid_grant() -> ResponseTemplate {
    ResponseTemplate::new(400).set_body_json(json!({
        "error": "invalid_grant",
        "error_description": "AADSTS70000: The provided value for the 'refresh_token' is not valid.",
    }))
}

/// Microsoft's refresh: `rt-N` gives `rt-N+1` and an access token for the resource that the
/// `scope` names, `mail-N` or `graph-N`.
struct Rotating;

impl Respond for Rotating {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let sent = form(request);
        let n: u32 = sent["refresh_token"]
            .strip_prefix("rt-")
            .unwrap()
            .parse()
            .unwrap();
        let resource = if sent["scope"].contains("graph.microsoft.com") {
            "graph"
        } else {
            "mail"
        };
        ResponseTemplate::new(200)
            .set_body_json(json!({
                "access_token": format!("{resource}-{n}"),
                "expires_in": 3599,
                "refresh_token": format!("rt-{}", n + 1),
                "token_type": "Bearer",
                "scope": sent["scope"],
            }))
            .set_delay(Duration::from_millis(200))
    }
}

/// The refresh tokens the fake token endpoint got, in order.
async fn refresh_tokens_sent(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(form)
        .filter(|f| f["grant_type"] == "refresh_token")
        .map(|f| f["refresh_token"].clone())
        .collect()
}

async fn stored(secrets: &MemorySecrets) -> Option<String> {
    secrets
        .load(ACCOUNT, SecretKind::RefreshToken)
        .await
        .unwrap()
}

#[tokio::test]
async fn microsoft_sign_in_asks_for_both_resources_in_one_consent() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(code_answer("rt-1"))
        .expect(1)
        .mount(&server)
        .await;
    let oauth = oauth(&server);

    let sign_in = oauth.sign_in().await.unwrap();
    let consent = Url::parse(sign_in.url()).unwrap();
    let q = query(&consent);
    assert_eq!(q["client_id"], CLIENT_ID);
    assert_eq!(q["response_type"], "code");
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["prompt"], "select_account");
    assert!(!q.contains_key("access_type"), "{q:?}");
    let scopes: Vec<&str> = q["scope"].split(' ').collect();
    for scope in [
        "openid",
        "email",
        "offline_access",
        MICROSOFT_IMAP_SCOPE,
        MICROSOFT_SMTP_SCOPE,
        MICROSOFT_CALENDAR_SCOPE,
        MICROSOFT_SEND_SCOPE,
        MICROSOFT_MAIL_SCOPE,
    ] {
        assert!(scopes.contains(&scope), "{scope} not in {scopes:?}");
    }

    let url = format!(
        "{}/?state={}&code=M.fake-code",
        q["redirect_uri"], q["state"]
    );
    let (grant, status) = tokio::join!(sign_in.finish(), browser(&url));
    assert_eq!(status, 200);
    let grant = grant.unwrap();
    assert_eq!(grant.refresh_token(), "rt-1");
    assert_eq!(oauth.verified_email(&grant).await.unwrap(), "p@example.com");

    let sent = form(&server.received_requests().await.unwrap()[0]);
    assert_eq!(sent["grant_type"], "authorization_code");
    assert_eq!(sent["client_id"], CLIENT_ID);
    assert!(!sent.contains_key("client_secret"), "a public client");
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(sent["code_verifier"].as_bytes()));
    assert_eq!(challenge, q["code_challenge"]);
    // The first access token is for IMAP and SMTP, the first resource.
    assert!(sent["scope"].contains(MICROSOFT_IMAP_SCOPE), "{sent:?}");
    assert!(!sent["scope"].contains("graph.microsoft.com"), "{sent:?}");

    let tokens = Arc::new(Tokens::from_grant(oauth, grant));
    let mail = tokens.token_source(&MICROSOFT_MAIL).unwrap();
    assert_eq!(mail.access_token().await.unwrap(), "mail-from-sign-in");
}

/// HB-258: a grant from before `Mail.ReadWrite` (an IMAP account with its Graph calendar) keeps
/// its Graph token: the IMAP account's Graph resource never asks for the new scope, which
/// Microsoft refuses for a grant without consent for it. Only an account whose mail is on Graph
/// asks for it; its next sign-in (above) allows it.
#[tokio::test]
async fn an_old_grant_refreshes_graph_without_the_new_mail_scope() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(body_string_contains("Mail.ReadWrite"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": "invalid_grant",
            "error_description": "AADSTS65001: The user or administrator has not consented.",
            "error_codes": [65001],
            "suberror": "consent_required",
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(Rotating)
        .with_priority(2)
        .mount(&server)
        .await;
    let tokens = Arc::new(Tokens::new(oauth(&server), "rt-1".into()));

    let calendar = tokens.token_source(&MICROSOFT_GRAPH).unwrap();
    assert_eq!(calendar.access_token().await.unwrap(), "graph-1");
    let sent = form(&server.received_requests().await.unwrap()[0]);
    assert!(sent["scope"].contains(MICROSOFT_SEND_SCOPE), "{sent:?}");
    assert!(!sent["scope"].contains(MICROSOFT_MAIL_SCOPE), "{sent:?}");

    let mail = tokens.token_source(&MICROSOFT_GRAPH_MAIL).unwrap();
    assert!(mail.access_token().await.is_err());
    let sent = form(&server.received_requests().await.unwrap()[1]);
    assert!(sent["scope"].contains(MICROSOFT_MAIL_SCOPE), "{sent:?}");
}

#[tokio::test]
async fn the_real_microsoft_authority_is_common() {
    let endpoints = MICROSOFT.endpoints();
    for url in [&endpoints.authorize, &endpoints.token] {
        assert_eq!(url.host_str(), Some("login.microsoftonline.com"));
        assert!(url.path().starts_with("/common/oauth2/v2.0/"), "{url}");
    }
    let client = OAuthClient::new(&MICROSOFT, CLIENT_ID, None).unwrap();
    let admin = OAuth::new(client, endpoints)
        .unwrap()
        .admin_consent_url()
        .unwrap();
    assert_eq!(admin.path(), "/organizations/adminconsent");
    assert_eq!(query(&admin)["client_id"], CLIENT_ID);
}

#[tokio::test]
async fn an_id_token_for_another_client_is_refused() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "a",
            "expires_in": 3599,
            "refresh_token": "rt-1",
            "id_token": id_token("another-client", "p@example.com"),
        })))
        .mount(&server)
        .await;
    let sign_in = oauth(&server).sign_in().await.unwrap();
    let q = query(&Url::parse(sign_in.url()).unwrap());
    let url = format!("{}/?state={}&code=c", q["redirect_uri"], q["state"]);
    let (grant, _) = tokio::join!(sign_in.finish(), browser(&url));
    let failure = Error::from(grant.unwrap_err());
    assert!(
        matches!(&failure, Error::Auth(m) if m.contains("email address")),
        "{failure:?}"
    );
}

/// HB-265: a tenant that blocks user consent stops the sign-in at "Need admin approval", and
/// Microsoft sends the browser back with AADSTS90094. The sign-in is `Blocked(AdminConsent)`
/// with the admin-consent page, and no code is traded.
#[tokio::test]
async fn a_sign_in_that_needs_admin_approval_gives_the_admin_page() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(code_answer("rt-1"))
        .expect(0)
        .mount(&server)
        .await;
    let sign_in = oauth(&server).sign_in().await.unwrap();
    let q = query(&Url::parse(sign_in.url()).unwrap());
    let url = format!(
        "{}/?state={}&error=access_denied&error_description=AADSTS90094%3A+The+grant+requires+admin+permission.",
        q["redirect_uri"], q["state"]
    );
    let (grant, _) = tokio::join!(sign_in.finish(), browser(&url));
    assert_eq!(
        Error::from(grant.unwrap_err()),
        Error::Blocked {
            reason: hyperbox_core::contract::Blocked::AdminConsent,
            help: Some(format!(
                "https://login.microsoftonline.com/organizations/adminconsent?client_id={CLIENT_ID}"
            )),
        }
    );
}

/// Eight callers for IMAP and eight for Graph at once. Microsoft gives one access token per
/// resource, so two refreshes go out, one after the other: the second sends the refresh token
/// that the first one rotated. Each resource's callers share one request.
#[tokio::test]
async fn two_resources_refresh_from_one_refresh_token_one_request_at_a_time() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(Rotating)
        .expect(2)
        .mount(&server)
        .await;
    let secrets = Arc::new(MemorySecrets::new());
    secrets
        .store(ACCOUNT, SecretKind::RefreshToken, "rt-1")
        .await
        .unwrap();
    let tokens = Arc::new(
        Tokens::new(oauth(&server), stored(&secrets).await.unwrap()).saving(
            Arc::clone(&secrets) as Arc<dyn Secrets>,
            ACCOUNT,
            SecretKind::RefreshToken,
        ),
    );
    let mail = tokens.token_source(&MICROSOFT_MAIL).unwrap();
    let graph = tokens.token_source(&MICROSOFT_GRAPH).unwrap();

    let mut callers = tokio::task::JoinSet::new();
    for i in 0..16 {
        let source = Arc::clone(if i % 2 == 0 { &mail } else { &graph });
        callers.spawn(async move { (i % 2, source.access_token().await.unwrap()) });
    }
    let got = callers.join_all().await;
    let mail_tokens: Vec<&str> = got
        .iter()
        .filter(|(r, _)| *r == 0)
        .map(|(_, t)| t.as_str())
        .collect();
    let graph_tokens: Vec<&str> = got
        .iter()
        .filter(|(r, _)| *r == 1)
        .map(|(_, t)| t.as_str())
        .collect();
    assert!(
        mail_tokens.windows(2).all(|w| w[0] == w[1]),
        "{mail_tokens:?}"
    );
    assert!(
        graph_tokens.windows(2).all(|w| w[0] == w[1]),
        "{graph_tokens:?}"
    );
    assert!(mail_tokens[0].starts_with("mail-"), "{mail_tokens:?}");
    assert!(graph_tokens[0].starts_with("graph-"), "{graph_tokens:?}");

    assert_eq!(refresh_tokens_sent(&server).await, ["rt-1", "rt-2"]);
    assert_eq!(stored(&secrets).await.as_deref(), Some("rt-3"));
    // Both tokens are cached: no third request (expect(2) above).
    assert_eq!(mail.access_token().await.unwrap(), mail_tokens[0]);
    assert_eq!(graph.access_token().await.unwrap(), graph_tokens[0]);
}

#[tokio::test]
async fn a_rotated_refresh_token_is_the_one_stored_and_used() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(Rotating)
        .expect(3)
        .mount(&server)
        .await;
    let secrets = Arc::new(MemorySecrets::new());
    let tokens = Arc::new(Tokens::new(oauth(&server), "rt-1".into()).saving(
        Arc::clone(&secrets) as Arc<dyn Secrets>,
        ACCOUNT,
        SecretKind::RefreshToken,
    ));
    let graph = tokens.token_source(&MICROSOFT_GRAPH).unwrap();

    // `Tokens` is the source of its first resource, as the app uses it today.
    assert_eq!(tokens.access_token().await.unwrap(), "mail-1");
    assert_eq!(stored(&secrets).await.as_deref(), Some("rt-2"));
    assert_eq!(graph.access_token().await.unwrap(), "graph-2");
    assert_eq!(stored(&secrets).await.as_deref(), Some("rt-3"));
    // The server refused the Graph token: only Graph refreshes, with the newest token.
    graph.invalidate("graph-2");
    assert_eq!(graph.access_token().await.unwrap(), "graph-3");
    assert_eq!(tokens.access_token().await.unwrap(), "mail-1");
    assert_eq!(stored(&secrets).await.as_deref(), Some("rt-4"));
    assert_eq!(refresh_tokens_sent(&server).await, ["rt-1", "rt-2", "rt-3"]);
}

#[test]
fn a_resource_of_another_issuer_is_invalid() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let server = rt.block_on(MockServer::start());
    let tokens = Arc::new(Tokens::new(oauth(&server), "rt-1".into()));
    assert!(matches!(
        tokens.token_source(&GOOGLE_MAIL),
        Err(Error::Invalid(m)) if !m.contains("http")
    ));
}

/// A keyring whose writes never finish while `hang` is set: the process is killed during the
/// write.
struct HangingKeyring {
    inner: MemorySecrets,
    hang: AtomicBool,
}

impl Secrets for HangingKeyring {
    fn store<'a>(
        &'a self,
        account: AccountId,
        kind: SecretKind,
        secret: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        if self.hang.load(Ordering::SeqCst) {
            Box::pin(std::future::pending())
        } else {
            self.inner.store(account, kind, secret)
        }
    }

    fn load(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<Option<String>>> {
        self.inner.load(account, kind)
    }

    fn delete(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<()>> {
        self.inner.delete(account, kind)
    }
}

/// The worst interrupted case of a rotation (ADR 0016 D7): the token endpoint answers with a
/// new refresh token and the process dies before the keyring has it. At the next start the
/// keyring still has the old token, which the issuer now refuses. That is one `Auth` for every
/// resource and no more requests; the person signs in once, and the new grant works.
#[tokio::test]
async fn killed_between_token_answer_and_keyring_write_signs_in_once() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(body_string_contains("refresh_token=rt-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "mail-1",
            "expires_in": 3599,
            "refresh_token": "rt-2",
        })))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    // From now on the issuer refuses the old token.
    Mock::given(method("POST"))
        .and(body_string_contains("refresh_token=rt-1"))
        .respond_with(invalid_grant())
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(body_string_contains("grant_type=authorization_code"))
        .respond_with(code_answer("rt-9"))
        .expect(1)
        .mount(&server)
        .await;
    let keyring = Arc::new(HangingKeyring {
        inner: MemorySecrets::new(),
        hang: AtomicBool::new(true),
    });
    keyring
        .inner
        .store(ACCOUNT, SecretKind::RefreshToken, "rt-1")
        .await
        .unwrap();
    let start = |token: String| {
        Arc::new(Tokens::new(oauth(&server), token).saving(
            Arc::clone(&keyring) as Arc<dyn Secrets>,
            ACCOUNT,
            SecretKind::RefreshToken,
        ))
    };

    // The first run: the answer comes, the keyring write never ends, the process dies.
    let load = || async {
        keyring
            .load(ACCOUNT, SecretKind::RefreshToken)
            .await
            .unwrap()
            .unwrap()
    };
    let first = start(load().await);
    let killed = tokio::time::timeout(Duration::from_millis(500), first.access_token()).await;
    assert!(
        killed.is_err(),
        "no access token before the keyring has the new refresh token"
    );
    drop(first);
    assert_eq!(refresh_tokens_sent(&server).await, ["rt-1"]);
    keyring.hang.store(false, Ordering::SeqCst);

    // The next start: the old token, refused once; then `Auth` for both resources, no loop.
    let second = start(load().await);
    let graph = second.token_source(&MICROSOFT_GRAPH).unwrap();
    for _ in 0..3 {
        assert!(matches!(
            second.access_token().await,
            Err(Error::Auth(m)) if m.contains("invalid_grant") && !m.contains("rt-1")
        ));
        assert!(matches!(graph.access_token().await, Err(Error::Auth(_))));
    }
    assert_eq!(refresh_tokens_sent(&server).await, ["rt-1", "rt-1"]);

    // One interactive sign-in.
    let oauth = oauth(&server);
    let sign_in = oauth.sign_in().await.unwrap();
    let q = query(&Url::parse(sign_in.url()).unwrap());
    let url = format!("{}/?state={}&code=c", q["redirect_uri"], q["state"]);
    let (grant, _) = tokio::join!(sign_in.finish(), browser(&url));
    let grant = grant.unwrap();
    keyring
        .store(ACCOUNT, SecretKind::RefreshToken, grant.refresh_token())
        .await
        .unwrap();
    let third = Tokens::from_grant(oauth, grant).saving(
        Arc::clone(&keyring) as Arc<dyn Secrets>,
        ACCOUNT,
        SecretKind::RefreshToken,
    );
    assert_eq!(third.access_token().await.unwrap(), "mail-from-sign-in");
    assert_eq!(load().await, "rt-9");
    let requests = server.received_requests().await.unwrap();
    let sign_ins = requests
        .iter()
        .filter(|r| form(r)["grant_type"] == "authorization_code")
        .count();
    assert_eq!((requests.len(), sign_ins), (3, 1));
}

/// AADSTS65001 as Microsoft's token endpoint sends it: the tenant's admin has not allowed the
/// app for this resource.
fn admin_consent_required() -> ResponseTemplate {
    ResponseTemplate::new(400).set_body_json(json!({
        "error": "invalid_grant",
        "error_description": format!(
            "AADSTS65001: The user or administrator has not consented to use the application \
             with ID '{CLIENT_ID}' named 'Hyperbox'. Send an interactive authorization request \
             for this user and resource. Trace ID: 0b7e3c2a-0000-0000-0000-000000000001"
        ),
        "error_codes": [65001],
        "trace_id": "0b7e3c2a-0000-0000-0000-000000000001",
        "suberror": "consent_required",
    }))
}

#[tokio::test]
async fn a_missing_admin_consent_is_blocked_with_the_consent_page_until_the_admin_allows_it() {
    let server = MockServer::start().await;
    // The admin has not allowed the mail resource yet; the calendar resource is allowed.
    Mock::given(method("POST"))
        .and(body_string_contains("outlook.office.com"))
        .respond_with(admin_consent_required())
        .up_to_n_times(2)
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(Rotating)
        .mount(&server)
        .await;
    let tokens = Arc::new(Tokens::new(oauth(&server), "rt-1".into()));
    let mail = tokens.token_source(&MICROSOFT_MAIL).unwrap();
    let graph = tokens.token_source(&MICROSOFT_GRAPH).unwrap();

    let page = format!(
        "https://login.microsoftonline.com/organizations/adminconsent?client_id={CLIENT_ID}"
    );
    for _ in 0..2 {
        let error = mail.access_token().await.unwrap_err();
        assert_eq!(
            error,
            Error::Blocked {
                reason: hyperbox_core::contract::Blocked::AdminConsent,
                help: Some(page.clone()),
            }
        );
        let text = error.to_string();
        assert!(
            !text.contains(CLIENT_ID) && !text.contains("http"),
            "{text}"
        );
    }
    // The other resource of the same refresh token still works.
    assert_eq!(graph.access_token().await.unwrap(), "graph-1");

    // The admin allowed it: the next try asks again and gets a token.
    assert_eq!(mail.access_token().await.unwrap(), "mail-2");
    assert_eq!(
        refresh_tokens_sent(&server).await,
        ["rt-1", "rt-1", "rt-1", "rt-2"]
    );
}
