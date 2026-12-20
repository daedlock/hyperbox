//! The connection test before an Account is saved: sign in to IMAP, then to SMTP, with the
//! settings and the password; no mail is read or sent. A failure says which server and what
//! went wrong, so the app can show the journey's error state (F6–F11) with a next step.

use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use hyperbox_core::contract::model::FolderRole;
use hyperbox_core::contract::{Blocked, Error};
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme,
};
use tokio::time::{Instant, timeout_at};

use crate::limits::Limits;
use crate::session::Session;
use crate::settings::{ImapSettings, Secret, Server};
use crate::smtp;

/// The longest the whole test takes (journey spec F5); then the server that did not answer
/// is [`ProblemKind::CannotConnect`].
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

/// The server a [`Problem`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Imap,
    Smtp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemKind {
    /// No network on this computer (F11).
    Offline,
    /// The server refused the login name or the password (F6).
    WrongPassword,
    /// The host name does not resolve (F7).
    NotFound,
    /// The server's certificate is not valid (F8), and why.
    Certificate(CertificateReason),
    /// Refused, timed out, no TLS on that port, or the server ended the conversation (F9).
    CannotConnect,
}

/// Why a certificate is not valid. Hyperbox never connects anyway (owner decision 2026-11-11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertificateReason {
    /// No trusted authority signed it; a self-signed certificate is this.
    UnknownIssuer,
    Expired,
    /// It is for another host name.
    WrongName,
    /// Not the certificate the person trusted (a server on this computer, [`super::check_bridge`]).
    Changed,
    Other,
}

/// Why the test failed. `side` names the server; the reading side is tested first, so a
/// [`Side::Smtp`] problem means reading works (F10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Problem {
    pub side: Side,
    pub kind: ProblemKind,
}

/// A passed test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    /// The settings to save: the login name the server accepted, and no Sent copy when the
    /// server is Gmail (`X-GM-EXT-1`), whose SMTP saves its own.
    pub settings: ImapSettings,
    /// The server can take a message out of a mailbox (MOVE or UIDPLUS): Archive and Move
    /// work (F14).
    pub can_move: bool,
    /// A Folder for Archive: the Archive role, one named "Archive", or the `All` role (F14).
    pub has_archive: bool,
}

/// Tests the settings with the Mozilla root certificates. `fallback_user` is tried when IMAP
/// refuses `settings.user` (iCloud). `started` is called as the test of each server starts,
/// so the app can say which one it signs in to.
pub async fn check(
    settings: &ImapSettings,
    fallback_user: Option<&str>,
    password: &str,
    started: impl FnMut(Side),
) -> Result<Checked, Problem> {
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    check_with_roots(settings, fallback_user, password, roots, started).await
}

/// [`check`] with other root certificates (a private CA; the tests' certificate).
pub async fn check_with_roots(
    settings: &ImapSettings,
    fallback_user: Option<&str>,
    password: &str,
    roots: RootCertStore,
    started: impl FnMut(Side),
) -> Result<Checked, Problem> {
    let roots = Arc::new(roots);
    check_with_tls(
        settings,
        fallback_user,
        password,
        &|| noting_tls(&roots),
        started,
    )
    .await
}

/// Makes the TLS setup of one connection, and the place where its verifier notes a refusal.
pub(super) type MakeTls<'a> =
    &'a (dyn Fn() -> Result<(Arc<ClientConfig>, Refusal), ProblemKind> + Sync);

/// The test with the TLS setup that `tls` makes for each connection.
pub(super) async fn check_with_tls(
    settings: &ImapSettings,
    fallback_user: Option<&str>,
    password: &str,
    tls: MakeTls<'_>,
    mut started: impl FnMut(Side),
) -> Result<Checked, Problem> {
    let deadline = Instant::now() + CHECK_TIMEOUT;
    started(Side::Imap);
    let read = timeout_at(deadline, check_imap(settings, fallback_user, password, tls)).await;
    let (mut checked, user) = settle(Side::Imap, read)?;
    started(Side::Smtp);
    let send = timeout_at(deadline, check_smtp(&settings.smtp, &user, password, tls)).await;
    settle(Side::Smtp, send)?;
    checked.settings.user = user;
    Ok(checked)
}

/// A server that did not answer in time cannot be reached; one that cannot be found or
/// reached, on a computer with no route out, is offline.
fn settle<T>(
    side: Side,
    result: Result<Result<T, Problem>, tokio::time::error::Elapsed>,
) -> Result<T, Problem> {
    let result = result.unwrap_or(Err(Problem {
        side,
        kind: ProblemKind::CannotConnect,
    }));
    result.map_err(|mut p| {
        let unreachable = matches!(p.kind, ProblemKind::NotFound | ProblemKind::CannotConnect);
        if unreachable && !has_default_route() {
            p.kind = ProblemKind::Offline;
        }
        p
    })
}

async fn check_imap(
    settings: &ImapSettings,
    fallback_user: Option<&str>,
    password: &str,
    tls: MakeTls<'_>,
) -> Result<(Checked, String), Problem> {
    let problem = |kind| Problem {
        side: Side::Imap,
        kind,
    };
    resolve(&settings.imap).await.map_err(problem)?;
    let users = std::iter::once(settings.user.as_str()).chain(fallback_user);
    let mut last = ProblemKind::WrongPassword;
    for user in users {
        let (config, refusal) = tls().map_err(problem)?;
        let secret = Secret::Password(password.to_owned());
        let mut session = match Session::open(
            &settings.imap,
            user,
            secret,
            config,
            Arc::new(Limits::unlimited()),
        )
        .await
        {
            Ok(session) => session,
            Err(e) => {
                last = kind_of(&e, &refusal);
                if last == ProblemKind::WrongPassword {
                    continue;
                }
                return Err(problem(last));
            }
        };
        let folders = session
            .list()
            .await
            .map_err(|_| problem(ProblemKind::CannotConnect))?;
        let has_archive = folders.iter().any(|f| {
            matches!(f.role, Some(FolderRole::Archive | FolderRole::All))
                || f.name.eq_ignore_ascii_case("archive")
        });
        let checked = Checked {
            settings: ImapSettings {
                sent_copy: settings.sent_copy && !session.has("X-GM-EXT-1"),
                ..settings.clone()
            },
            can_move: session.has("MOVE") || session.has("UIDPLUS"),
            has_archive,
        };
        return Ok((checked, user.to_owned()));
    }
    Err(problem(last))
}

async fn check_smtp(
    server: &Server,
    user: &str,
    password: &str,
    tls: MakeTls<'_>,
) -> Result<(), Problem> {
    let problem = |kind| Problem {
        side: Side::Smtp,
        kind,
    };
    resolve(server).await.map_err(problem)?;
    let (config, refusal) = tls().map_err(problem)?;
    let secret = Secret::Password(password.to_owned());
    smtp::sign_in(server, user, secret, config)
        .await
        .map_err(|e| problem(kind_of(&e, &refusal)))
}

/// A host name that does not resolve is [`ProblemKind::NotFound`].
async fn resolve(server: &Server) -> Result<(), ProblemKind> {
    let found = tokio::net::lookup_host((server.host.as_str(), server.port))
        .await
        .is_ok_and(|mut addresses| addresses.next().is_some());
    if found {
        Ok(())
    } else {
        Err(ProblemKind::NotFound)
    }
}

fn kind_of(error: &Error, refusal: &Refusal) -> ProblemKind {
    // The server's own words go in the log: a report then shows why a sign-in failed (a
    // provider that wants an app password often says so). The errors hold no secret.
    log::warn!("account setup: {error}");
    let refused = *refusal
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match (error, refused) {
        (Error::Auth(_), _) => ProblemKind::WrongPassword,
        (
            Error::Blocked {
                reason: Blocked::TrustChanged,
                ..
            },
            _,
        ) => ProblemKind::Certificate(CertificateReason::Changed),
        (_, Some(reason)) => ProblemKind::Certificate(reason),
        _ => ProblemKind::CannotConnect,
    }
}

/// The verifier's reason for a refused certificate, if it refused one.
pub(super) type Refusal = Arc<Mutex<Option<CertificateReason>>>;

fn reason_of(error: &rustls::Error) -> CertificateReason {
    match error {
        rustls::Error::InvalidCertificate(e) => match e {
            // A signature that does not verify against a trusted issuer of the same name (a self-
            // signed certificate that copies a trusted name) is no trusted authority either.
            CertificateError::UnknownIssuer | CertificateError::BadSignature => {
                CertificateReason::UnknownIssuer
            }
            CertificateError::Expired | CertificateError::ExpiredContext { .. } => {
                CertificateReason::Expired
            }
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
                CertificateReason::WrongName
            }
            _ => CertificateReason::Other,
        },
        _ => CertificateReason::Other,
    }
}

/// A TLS setup that verifies exactly as the source does (WebPKI with `roots`) and notes a
/// refused certificate, so a failed handshake can be told apart from a refused connection.
fn noting_tls(roots: &Arc<RootCertStore>) -> Result<(Arc<ClientConfig>, Refusal), ProblemKind> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let inner = WebPkiServerVerifier::builder_with_provider(roots.clone(), provider.clone())
        .build()
        .map_err(|_| ProblemKind::Certificate(CertificateReason::Other))?;
    let refused = Refusal::default();
    let verifier = Noting {
        inner,
        refused: refused.clone(),
    };
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| ProblemKind::CannotConnect)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    Ok((Arc::new(config), refused))
}

/// Delegates every check to the WebPKI verifier; only notes when it refuses the certificate.
#[derive(Debug)]
struct Noting {
    inner: Arc<WebPkiServerVerifier>,
    refused: Refusal,
}

impl ServerCertVerifier for Noting {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let result = self.inner.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        );
        if let Err(e) = &result {
            let mut refused = self
                .refused
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *refused = Some(reason_of(e));
        }
        result
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

/// This computer has a default route (IPv4 or IPv6). Without one it is offline. When the route
/// tables cannot be read, it counts as online and the test finds out.
fn has_default_route() -> bool {
    let v4 = std::fs::read_to_string("/proc/net/route");
    let v6 = std::fs::read_to_string("/proc/net/ipv6_route");
    if v4.is_err() && v6.is_err() {
        return true;
    }
    default_route_in(&v4.unwrap_or_default(), &v6.unwrap_or_default())
}

/// `/proc/net/route`: a line whose destination and mask are 0 and that is up (flag 1);
/// `/proc/net/ipv6_route`: destination `::/0` on an interface other than `lo`.
fn default_route_in(v4: &str, v6: &str) -> bool {
    let ipv4 = v4.lines().skip(1).any(|line| {
        let f: Vec<&str> = line.split_whitespace().collect();
        f.len() > 7
            && f[1] == "00000000"
            && f[7] == "00000000"
            && u32::from_str_radix(f[3], 16).is_ok_and(|flags| flags & 1 == 1)
    });
    let ipv6 = v6.lines().any(|line| {
        let f: Vec<&str> = line.split_whitespace().collect();
        f.len() > 9 && f[0].bytes().all(|b| b == b'0') && f[1] == "00" && f[9] != "lo"
    });
    ipv4 || ipv6
}

#[cfg(test)]
mod tests {
    use super::*;

    const V4_HEADER: &str =
        "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n";

    #[test]
    fn finds_a_default_route() {
        let v4 = format!(
            "{V4_HEADER}wlan0\t00000000\t0100A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
             wlan0\t0000A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0\n"
        );
        assert!(default_route_in(&v4, ""));
        let v6 = "00000000000000000000000000000000 00 00000000000000000000000000000000 00 \
                  fe800000000000000000000000000001 00000400 00000001 00000000 00000003 wlan0\n";
        assert!(default_route_in(V4_HEADER, v6));
    }

    #[test]
    fn no_default_route_is_offline() {
        let v4 = format!(
            "{V4_HEADER}wlan0\t0000A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0\n\
             wlan0\t00000000\t0100A8C0\t0002\t0\t0\t600\t00000000\t0\t0\t0\n"
        );
        let v6 = "00000000000000000000000000000000 00 00000000000000000000000000000000 00 \
                  00000000000000000000000000000000 ffffffff 00000001 00000000 00200200 lo\n\
                  fe800000000000000000000000000000 40 00000000000000000000000000000000 00 \
                  00000000000000000000000000000000 00000100 00000001 00000000 00000001 wlan0\n";
        assert!(!default_route_in(&v4, v6));
        assert!(!default_route_in("", ""));
    }

    #[test]
    fn certificate_reasons() {
        let reason = |e| reason_of(&rustls::Error::InvalidCertificate(e));
        assert_eq!(
            reason(CertificateError::UnknownIssuer),
            CertificateReason::UnknownIssuer
        );
        assert_eq!(
            reason(CertificateError::Expired),
            CertificateReason::Expired
        );
        assert_eq!(
            reason(CertificateError::NotValidForName),
            CertificateReason::WrongName
        );
        assert_eq!(reason(CertificateError::Revoked), CertificateReason::Other);
        assert_eq!(
            reason_of(&rustls::Error::HandshakeNotComplete),
            CertificateReason::Other
        );
    }

    #[test]
    fn survives_garbage_route_tables() {
        for input in crate::fuzz::inputs(b"0 \t\n1Flo", 3000) {
            let text = String::from_utf8_lossy(&input);
            let _ = default_route_in(&text, &text);
        }
    }
}
