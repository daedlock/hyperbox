//! The loopback redirect (RFC 8252 7.3): a one-time HTTP listener on `127.0.0.1` and a random
//! port. The issuer sends the browser back to it with `code` and `state`, or with `error`.

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use hyperbox_core::contract::{Blocked, Error, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use url::form_urlencoded;

/// Time for one connection to send its request. Browsers open idle connections ahead of time;
/// each connection has its own task, so an idle one never blocks the redirect.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// A request head larger than this is not a sign-in redirect.
const MAX_HEAD: usize = 16 * 1024;
/// The pause after a failed `accept` (too many open files, for example), so a lasting failure
/// does not spin the loop.
const ACCEPT_RETRY: Duration = Duration::from_millis(100);

/// The browser pages (artboard `BrowserSignin`), drawn on the BrowserSignin artboard (Hyperbox Screens). Each is
/// one self-contained file: inline CSS, icon and fonts, no scripts.
const SIGNED_IN: &str = include_str!("../templates/done.html");
const REFUSED: &str = include_str!("../templates/refused.html");
const FAILED: &str = include_str!("../templates/error.html");
const OTHER_SIGN_IN: &str = include_str!("../templates/other.html");
/// Where the pages name the provider that signed the person in.
const PROVIDER: &str = "{provider}";
/// The pages need nothing from outside; this blocks everything else.
const CSP: &str = "default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:";

pub struct Loopback {
    listener: TcpListener,
    redirect_uri: String,
    provider: &'static str,
}

impl Loopback {
    /// `provider`: the name the browser pages show ("Microsoft").
    pub async fn bind(provider: &'static str) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|e| Error::Invalid(format!("cannot listen for the sign-in redirect: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| Error::Invalid(format!("cannot listen for the sign-in redirect: {e}")))?
            .port();
        Ok(Self {
            listener,
            redirect_uri: format!("http://127.0.0.1:{port}"),
            provider,
        })
    }

    /// `http://127.0.0.1:<port>`, as Google's docs for installed apps write it.
    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// Waits for the redirect with this `state` and returns its `code`; `error` there (the
    /// person said no) is [`Error::Auth`], and only that is, except a tenant that needs its
    /// admin's approval first: that is `Blocked(AdminConsent)` with no `help`. A redirect with another `state` gets a 400 and other
    /// requests (a favicon) a 404; the wait goes on, so neither can stop a sign-in.
    pub async fn code(self, state: &str) -> Result<String> {
        let state: Arc<str> = state.into();
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                accepted = self.listener.accept() => match accepted {
                    Ok((stream, _)) => {
                        connections.spawn(serve(stream, Arc::clone(&state), self.provider));
                    }
                    Err(_) => tokio::time::sleep(ACCEPT_RETRY).await,
                },
                // The pattern must match every completion: a branch whose pattern fails is off
                // for the rest of this `select!`, and a redirect that ends later is never read.
                Some(joined) = connections.join_next() => {
                    if let Ok(Some(outcome)) = joined {
                        return outcome;
                    }
                }
            }
        }
    }
}

/// What one request is.
#[derive(Debug, PartialEq)]
enum Request {
    /// Not the redirect: a favicon, a bad request.
    Other,
    /// A redirect for another sign-in (an old tab), or a forged one.
    OtherSignIn,
    /// The redirect of this sign-in.
    Redirect(Result<String>),
}

/// Answers one connection. `None` when it was not the redirect of this sign-in.
async fn serve(
    mut stream: TcpStream,
    state: Arc<str>,
    provider: &'static str,
) -> Option<Result<String>> {
    let head = tokio::time::timeout(READ_TIMEOUT, read_head(&mut stream))
        .await
        .ok()??;
    let request = parse(&head, &state);
    let (status, page) = match &request {
        // A favicon or a stray request: no page.
        Request::Other => ("404 Not Found", ""),
        Request::OtherSignIn => ("400 Bad Request", OTHER_SIGN_IN),
        Request::Redirect(Ok(_)) => ("200 OK", SIGNED_IN),
        Request::Redirect(Err(Error::Auth(_))) => ("400 Bad Request", REFUSED),
        Request::Redirect(Err(_)) => ("400 Bad Request", FAILED),
    };
    // The browser page is a courtesy: the outcome stands when it cannot be written.
    let _ = respond(&mut stream, status, &page.replace(PROVIDER, provider)).await;
    match request {
        Request::Redirect(outcome) => Some(outcome),
        Request::Other | Request::OtherSignIn => None,
    }
}

/// Reads up to the blank line that ends the request head, so closing the socket does not reset
/// it before the browser reads the page.
async fn read_head(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let mut head = Vec::new();
    let mut buf = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut buf).await.ok()?;
        if n == 0 || head.len() + n > MAX_HEAD {
            return None;
        }
        head.extend_from_slice(&buf[..n]);
    }
    Some(head)
}

/// What a request head says. Only `GET /?…` with `code` or `error` is a redirect.
fn parse(head: &[u8], state: &str) -> Request {
    let Some(line) = head.split(|&b| b == b'\r' || b == b'\n').next() else {
        return Request::Other;
    };
    let mut parts = line.split(|&b| b == b' ');
    let (Some(b"GET"), Some(target)) = (parts.next(), parts.next()) else {
        return Request::Other;
    };
    let Some(query) = target.strip_prefix(b"/?") else {
        return Request::Other;
    };
    let (mut code, mut error, mut description, mut got_state) = (None, None, None, None);
    for (key, value) in form_urlencoded::parse(query) {
        match &*key {
            "code" => code = Some(value.into_owned()),
            "error" => error = Some(value.into_owned()),
            "error_description" => description = Some(value.into_owned()),
            "state" => got_state = Some(value.into_owned()),
            _ => {}
        }
    }
    if code.is_none() && error.is_none() {
        return Request::Other;
    }
    if !got_state.is_some_and(|s| same(s.as_bytes(), state.as_bytes())) {
        return Request::OtherSignIn;
    }
    Request::Redirect(if let Some(error) = error {
        if needs_admin(&error, description.as_deref().unwrap_or("")) {
            return Request::Redirect(Err(Error::Blocked {
                reason: Blocked::AdminConsent,
                help: None,
            }));
        }
        Err(Error::Auth(format!(
            "The sign-in was not allowed ({})",
            error_code(&error)
        )))
    } else {
        code.filter(|c| !c.is_empty())
            .ok_or_else(|| Error::Parse("The sign-in page sent an empty code".into()))
    })
}

/// Microsoft's "Need admin approval": the tenant lets only its admin allow Hyperbox. Microsoft
/// sends `consent_required` (OpenID Connect Core 3.1.2.6), or an AADSTS number for it in the
/// description: 65001 (no consent), 90094 (admin consent required), 90095 (admin consent
/// required, the person may ask for it). Source: https://learn.microsoft.com/entra/identity-platform/reference-error-codes
/// (checked 2026-11-20).
fn needs_admin(error: &str, description: &str) -> bool {
    // A whole code: AADSTS650011 is another error than AADSTS65001.
    let has = |code: &str| {
        description.match_indices(code).any(|(at, _)| {
            !description[at + code.len()..].starts_with(|c: char| c.is_ascii_digit())
        })
    };
    error == "consent_required"
        || ["AADSTS65001", "AADSTS90094", "AADSTS90095"]
            .into_iter()
            .any(has)
}

/// Equal in time that does not depend on where the bytes differ, so the time of a 400 does not
/// tell a local guesser how much of `state` it has right.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// An OAuth error code (RFC 6749 4.1.2.1: `access_denied`…) for the message, or `unknown` when
/// the browser sent something else.
pub(crate) fn error_code(error: &str) -> &str {
    let plain = error.len() <= 64 && error.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    if plain && !error.is_empty() {
        error
    } else {
        "unknown"
    }
}

async fn respond(stream: &mut TcpStream, status: &str, page: &str) -> std::io::Result<()> {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Content-Security-Policy: {CSP}\r\nReferrer-Policy: no-referrer\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(target: &str) -> Vec<u8> {
        format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").into_bytes()
    }

    #[test]
    fn takes_the_code_when_state_matches() {
        let request = parse(&get("/?state=s1&code=4%2F0Ab&scope=x"), "s1");
        assert_eq!(request, Request::Redirect(Ok("4/0Ab".into())));
    }

    #[test]
    fn another_state_is_another_sign_in() {
        for target in [
            "/?state=s2&code=c",
            "/?state=s&code=c",
            "/?state=s10&code=c",
            "/?code=c",
            "/?state=s2&error=access_denied",
        ] {
            assert_eq!(parse(&get(target), "s1"), Request::OtherSignIn, "{target}");
        }
    }

    #[test]
    fn a_refusal_is_auth() {
        assert!(matches!(
            parse(&get("/?state=s1&error=access_denied"), "s1"),
            Request::Redirect(Err(Error::Auth(m))) if m.contains("access_denied")
        ));
        assert!(matches!(
            parse(&get("/?state=s1&error=%3Cscript%3E"), "s1"),
            Request::Redirect(Err(Error::Auth(m))) if m.contains("(unknown)")
        ));
    }

    /// Microsoft's "Need admin approval" is not the person's no: it is
    /// `Blocked(AdminConsent)`, and the caller adds the admin page. A plain no stays `Auth`.
    #[test]
    fn an_admin_code_matches_only_as_a_whole_code() {
        assert!(needs_admin(
            "access_denied",
            "AADSTS65001: The user or administrator has not consented."
        ));
        assert!(needs_admin("access_denied", "AADSTS90095"));
        assert!(!needs_admin(
            "access_denied",
            "AADSTS650011: another error."
        ));
        assert!(!needs_admin(
            "access_denied",
            "AADSTS900941 and no other code"
        ));
    }

    #[test]
    fn a_tenant_that_needs_its_admin_is_blocked() {
        let blocked = Request::Redirect(Err(Error::Blocked {
            reason: Blocked::AdminConsent,
            help: None,
        }));
        for target in [
            "/?state=s1&error=consent_required",
            "/?state=s1&error=access_denied&error_description=AADSTS90094%3A+The+grant+requires+admin+permission.",
            "/?state=s1&error=access_denied&error_description=AADSTS65001%3A+not+consented",
            "/?state=s1&error=access_denied&error_description=AADSTS90095",
        ] {
            assert_eq!(parse(&get(target), "s1"), blocked, "{target}");
        }
        assert!(matches!(
            parse(
                &get(
                    "/?state=s1&error=access_denied&error_description=AADSTS65004%3A+User+declined"
                ),
                "s1"
            ),
            Request::Redirect(Err(Error::Auth(_)))
        ));
    }

    #[test]
    fn other_requests_are_not_the_redirect() {
        for head in [
            get("/favicon.ico"),
            get("/"),
            get("/?state=s1"),
            get("/other?state=s1&code=c"),
            b"POST /?state=s1&code=c HTTP/1.1\r\n\r\n".to_vec(),
            b"garbage".to_vec(),
            Vec::new(),
        ] {
            assert_eq!(parse(&head, "s1"), Request::Other);
        }
    }

    #[test]
    fn the_pages_name_the_provider_that_signed_in() {
        for page in [SIGNED_IN, REFUSED, FAILED] {
            assert!(page.contains(PROVIDER), "a page does not name the provider");
            let page = page.replace(PROVIDER, "Microsoft");
            assert!(page.contains("Microsoft"));
            for other in ["Google", "Gmail"] {
                assert!(!page.contains(other), "a Microsoft page names {other}");
            }
        }
    }

    #[test]
    fn same_compares_whole_values() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"ab"));
        assert!(same(b"", b""));
    }

    /// Fuzz-style: random bytes, and random cuts and changes of a real redirect, never panic and
    /// never give a code for a wrong `state`.
    #[test]
    fn random_requests_never_panic() {
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let real = get("/?state=s1&code=c%20d&error=");
        for _ in 0..20_000 {
            let mut head = if next() % 2 == 0 {
                (0..next() % 300).map(|_| next() as u8).collect::<Vec<u8>>()
            } else {
                real[..(next() as usize % (real.len() + 1))].to_vec()
            };
            for _ in 0..next() % 4 {
                if !head.is_empty() {
                    let at = next() as usize % head.len();
                    head[at] = next() as u8;
                }
            }
            if let Request::Redirect(Ok(_)) = parse(&head, "zz") {
                panic!("a code for a wrong state: {head:?}");
            }
            let _ = parse(&head, "s1");
        }
    }
}
