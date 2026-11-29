//! Fastmail OAuth against a fake authorization server on 127.0.0.1 (wiremock): each device
//! registers its own public client once (RFC 7591), keeps the client id in `discovered`, and
//! signs in with it. The browser is this test. Nothing here contacts Fastmail.

use std::collections::HashMap;
use std::sync::Arc;

use hyperbox_auth::{
    CALENDARS_SCOPE, Endpoints, FASTMAIL, FASTMAIL_CALENDAR, FASTMAIL_MAIL, JMAP_SCOPES,
    MAIL_SCOPE, OAuth, OAuthClient, SignInFailure, Tokens, forget_registration,
};
use hyperbox_core::contract::Error;
use serde_json::{Value, json};
use url::Url;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const CLIENT_ID: &str = "fake-registered-client";

fn registration(server: &MockServer) -> Url {
    Url::parse(&format!("{}/oauth/register", server.uri())).unwrap()
}

fn endpoints(server: &MockServer) -> Endpoints {
    Endpoints {
        authorize: Url::parse("https://auth.example.com/oauth/authorize").unwrap(),
        token: Url::parse(&format!("{}/oauth/refresh", server.uri())).unwrap(),
        userinfo: Url::parse(&format!("{}/userinfo", server.uri())).unwrap(),
    }
}

async fn registers(server: &MockServer, answer: ResponseTemplate) {
    Mock::given(method("POST"))
        .and(path("/oauth/register"))
        .respond_with(answer)
        .mount(server)
        .await;
}

fn registered() -> ResponseTemplate {
    ResponseTemplate::new(201).set_body_json(json!({
        "client_id": CLIENT_ID,
        "client_name": "Hyperbox",
        "redirect_uris": ["http://127.0.0.1/"],
        "token_endpoint_auth_method": "none",
    }))
}

async fn registrations(server: &MockServer) -> Vec<Value> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == "/oauth/register")
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect()
}

fn form(request: &Request) -> HashMap<String, String> {
    url::form_urlencoded::parse(&request.body)
        .into_owned()
        .collect()
}

/// A GET as the browser makes it after the consent page. Returns the status.
async fn browser(url: &str) -> u16 {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    client.get(url).send().await.unwrap().status().as_u16()
}

#[tokio::test]
async fn a_device_registers_once_and_keeps_the_client_id_in_discovered() {
    let server = MockServer::start().await;
    registers(&server, registered()).await;
    let endpoint = registration(&server);
    let mut discovered = json!({ "certificate_sha256": "ab" });

    OAuthClient::registered(&FASTMAIL, &endpoint, &mut discovered)
        .await
        .unwrap();
    assert_eq!(discovered["oauth_client"]["client_id"], CLIENT_ID);
    assert_eq!(
        discovered["oauth_client"]["registration"],
        endpoint.as_str()
    );
    assert_eq!(discovered["certificate_sha256"], "ab", "other facts stay");
    // A second sign-in on this device reuses it: no second registration.
    OAuthClient::registered(&FASTMAIL, &endpoint, &mut discovered)
        .await
        .unwrap();
    let sent = registrations(&server).await;
    assert_eq!(sent.len(), 1);
    let body = &sent[0];
    assert_eq!(body["redirect_uris"], json!(["http://127.0.0.1/"]));
    assert_eq!(body["token_endpoint_auth_method"], "none");
    assert_eq!(
        body["grant_types"],
        json!(["authorization_code", "refresh_token"])
    );
    assert_eq!(body["response_types"], json!(["code"]));
    assert_eq!(body["client_name"], "Hyperbox");
    let scopes: Vec<&str> = body["scope"].as_str().unwrap().split(' ').collect();
    for scope in [
        "openid",
        "email",
        "offline_access",
        MAIL_SCOPE,
        CALENDARS_SCOPE,
    ]
    .into_iter()
    .chain(JMAP_SCOPES)
    {
        assert!(scopes.contains(&scope), "{scope} not in {scopes:?}");
    }
    assert!(body["software_id"].is_string() && body["software_version"].is_string());

    // A client of another issuer's endpoint is not reused.
    let other = MockServer::start().await;
    registers(&other, registered()).await;
    OAuthClient::registered(&FASTMAIL, &registration(&other), &mut discovered)
        .await
        .unwrap();
    assert_eq!(registrations(&other).await.len(), 1);

    // After `invalid_client`, the app forgets the client; the next sign-in registers again.
    forget_registration(&mut discovered);
    assert!(discovered.get("oauth_client").is_none());
    assert_eq!(discovered["certificate_sha256"], "ab");
    OAuthClient::registered(&FASTMAIL, &endpoint, &mut discovered)
        .await
        .unwrap();
    assert_eq!(registrations(&server).await.len(), 2);
}

#[tokio::test]
async fn a_refused_registration_is_rejected_and_saves_nothing() {
    for (answer, rejected) in [
        (
            ResponseTemplate::new(400).set_body_json(json!({"error": "invalid_redirect_uri"})),
            true,
        ),
        (ResponseTemplate::new(403), true),
        (
            ResponseTemplate::new(201).set_body_json(json!({"client_id": " "})),
            false,
        ),
        (ResponseTemplate::new(503), false),
    ] {
        let server = MockServer::start().await;
        registers(&server, answer).await;
        let mut discovered = Value::Null;
        let result =
            OAuthClient::registered(&FASTMAIL, &registration(&server), &mut discovered).await;
        match result {
            Err(Error::Rejected(_)) => assert!(rejected),
            Err(Error::Server { .. }) => assert!(!rejected),
            other => panic!("{:?}", other.err()),
        }
        assert_eq!(discovered, Value::Null);
    }
}

#[tokio::test]
async fn fastmail_signs_in_with_the_registered_client() {
    let server = MockServer::start().await;
    registers(&server, registered()).await;
    Mock::given(method("POST"))
        .and(path("/oauth/refresh"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "fm-access",
            "expires_in": 3600,
            "refresh_token": "fm-refresh",
            "token_type": "Bearer",
            "scope": format!("openid email offline_access {MAIL_SCOPE} {CALENDARS_SCOPE}"),
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/userinfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "sub": "u1",
            "email": "lina@example.com",
            "email_verified": true,
        })))
        .mount(&server)
        .await;
    let mut discovered = Value::Null;
    let client = OAuthClient::registered(&FASTMAIL, &registration(&server), &mut discovered)
        .await
        .unwrap();
    let oauth = OAuth::new(client, endpoints(&server)).unwrap();

    let sign_in = oauth.sign_in().await.unwrap();
    let consent = Url::parse(sign_in.url()).unwrap();
    let q: HashMap<String, String> = consent.query_pairs().into_owned().collect();
    assert_eq!(q["client_id"], CLIENT_ID);
    assert_eq!(q["code_challenge_method"], "S256");
    assert!(!q.contains_key("prompt"), "{q:?}");
    // The registered redirect, `http://127.0.0.1/`, on this sign-in's port.
    let redirect = Url::parse(&q["redirect_uri"]).unwrap();
    assert_eq!(
        (redirect.host_str(), redirect.path()),
        (Some("127.0.0.1"), "/")
    );
    assert!(q["redirect_uri"].ends_with('/'), "{}", q["redirect_uri"]);

    let url = format!(
        "{}?state={}&code=fake-code&iss=https%3A%2F%2Fauth.example.com",
        q["redirect_uri"], q["state"]
    );
    let (grant, status) = tokio::join!(sign_in.finish(), browser(&url));
    assert_eq!(status, 200);
    let grant = grant.unwrap();
    assert_eq!(grant.refresh_token(), "fm-refresh");
    assert_eq!(
        oauth.verified_email(&grant).await.unwrap(),
        "lina@example.com"
    );

    let token = server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.url.path() == "/oauth/refresh")
        .map(|r| form(&r))
        .unwrap();
    assert_eq!(token["client_id"], CLIENT_ID);
    assert_eq!(token["redirect_uri"], q["redirect_uri"]);
    assert!(!token.contains_key("client_secret"), "a public client");

    // One access token for IMAP, SMTP and CalDAV.
    let tokens = Arc::new(Tokens::from_grant(oauth, grant));
    let mail = tokens.token_source(&FASTMAIL_MAIL).unwrap();
    let calendar = tokens.token_source(&FASTMAIL_CALENDAR).unwrap();
    assert_eq!(mail.access_token().await.unwrap(), "fm-access");
    assert_eq!(calendar.access_token().await.unwrap(), "fm-access");
}

/// The draft profile: `invalid_client` means the registration is void. The sign-in says so as
/// a refused client, so the app forgets it and registers again.
#[tokio::test]
async fn a_void_registration_is_a_refused_client() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/oauth/refresh"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({"error": "invalid_client"})))
        .mount(&server)
        .await;
    let client = OAuthClient::new(&FASTMAIL, CLIENT_ID, None).unwrap();
    let oauth = OAuth::new(client, endpoints(&server)).unwrap();
    let sign_in = oauth.sign_in().await.unwrap();
    let consent = Url::parse(sign_in.url()).unwrap();
    let q: HashMap<String, String> = consent.query_pairs().into_owned().collect();
    let url = format!("{}?state={}&code=c", q["redirect_uri"], q["state"]);
    let (grant, _) = tokio::join!(sign_in.finish(), browser(&url));
    assert!(
        matches!(grant, Err(SignInFailure::BadClient(_))),
        "{grant:?}"
    );
}

/// The trailing `/` is Fastmail's only (its registration names `http://127.0.0.1/`). Google and
/// Microsoft keep `http://127.0.0.1:<port>`, byte for byte, as their consoles have it.
#[tokio::test]
async fn only_a_registered_client_gets_the_trailing_slash() {
    let endpoints = Endpoints {
        authorize: Url::parse("https://auth.example.com/authorize").unwrap(),
        token: Url::parse("https://auth.example.com/token").unwrap(),
        userinfo: Url::parse("https://auth.example.com/userinfo").unwrap(),
    };
    for (profile, slash) in [
        (&hyperbox_auth::GOOGLE, ""),
        (&hyperbox_auth::MICROSOFT, ""),
        (&FASTMAIL, "/"),
    ] {
        let client = OAuthClient::new(profile, "fake-client", Some("fake-secret".into())).unwrap();
        let sign_in = OAuth::new(client, endpoints.clone())
            .unwrap()
            .sign_in()
            .await
            .unwrap();
        let consent = Url::parse(sign_in.url()).unwrap();
        let q: HashMap<String, String> = consent.query_pairs().into_owned().collect();
        let uri = &q["redirect_uri"];
        let port = uri
            .strip_prefix("http://127.0.0.1:")
            .and_then(|rest| rest.strip_suffix(slash))
            .unwrap_or_else(|| panic!("{}: {uri}", profile.name));
        assert!(
            !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()),
            "{}: {uri}",
            profile.name
        );
    }
}
