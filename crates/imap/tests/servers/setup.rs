//! The connection test before an Account is saved (`setup::check`), against the fake servers:
//! each failure names its server and its kind (journey spec F6–F10).

use hyperbox_imap::ImapSettings;
use hyperbox_imap::setup::{CertificateReason, Problem, ProblemKind, Side, check_with_roots};

use hyperbox_conformance::imap::{FakeImap, PASSWORD, USER};
use hyperbox_conformance::servers::{Mode, closed_port, settings};
use hyperbox_conformance::smtp::FakeSmtp;
use hyperbox_conformance::tls::{Tls, localhost};

const GMAIL: &[&str] = &["UIDPLUS", "MOVE", "X-GM-EXT-1"];

struct Servers {
    tls: Tls,
    imap: FakeImap,
    smtp: FakeSmtp,
}

async fn servers(capabilities: &[&str], imap_mode: Mode, smtp_mode: Mode) -> Servers {
    let tls = localhost();
    let imap = FakeImap::start(imap_mode, &tls, capabilities).await;
    imap.lock().add_mailbox("INBOX", &[], 101);
    let smtp = FakeSmtp::start(smtp_mode, &tls).await;
    Servers { tls, imap, smtp }
}

impl Servers {
    fn settings(&self, imap_mode: Mode, smtp_mode: Mode) -> ImapSettings {
        settings(
            (self.imap.address, imap_mode),
            (self.smtp.address, smtp_mode),
        )
    }
}

fn problem(side: Side, kind: ProblemKind) -> Problem {
    Problem { side, kind }
}

#[tokio::test]
async fn a_good_account_passes_and_reports_its_limits() {
    let s = servers(&["UIDPLUS"], Mode::Tls, Mode::StartTls).await;
    s.imap.lock().add_mailbox("Archive", &["\\Archive"], 102);
    let settings = s.settings(Mode::Tls, Mode::StartTls);
    let mut stages = Vec::new();
    let checked = check_with_roots(&settings, None, PASSWORD, s.tls.roots.clone(), |side| {
        stages.push(side)
    })
    .await
    .unwrap();
    assert_eq!(stages, [Side::Imap, Side::Smtp]);
    assert_eq!(checked.settings, settings);
    assert!(checked.can_move);
    assert!(checked.has_archive);
    // Nothing was sent.
    assert!(s.smtp.lock().delivered.is_empty());
    assert!(!s.smtp.lock().log.iter().any(|l| l.starts_with("MAIL")));
}

#[tokio::test]
async fn gmail_needs_no_sent_copy_and_archives_to_all_mail() {
    let s = servers(GMAIL, Mode::Tls, Mode::Tls).await;
    s.imap
        .lock()
        .add_mailbox("[Gmail]/All Mail", &["\\All"], 105);
    let settings = s.settings(Mode::Tls, Mode::Tls);
    let checked = check_with_roots(&settings, None, PASSWORD, s.tls.roots.clone(), |_| {})
        .await
        .unwrap();
    assert!(!checked.settings.sent_copy);
    assert!(checked.has_archive);
}

#[tokio::test]
async fn a_server_without_move_or_uidplus_or_archive_is_limited() {
    let s = servers(&[], Mode::Tls, Mode::Tls).await;
    let checked = check_with_roots(
        &s.settings(Mode::Tls, Mode::Tls),
        None,
        PASSWORD,
        s.tls.roots.clone(),
        |_| {},
    )
    .await
    .unwrap();
    assert!(!checked.can_move);
    assert!(!checked.has_archive);
}

#[tokio::test]
async fn a_wrong_password_is_named_per_server() {
    let s = servers(&[], Mode::Tls, Mode::Tls).await;
    let settings = s.settings(Mode::Tls, Mode::Tls);
    let roots = || s.tls.roots.clone();
    let result = check_with_roots(&settings, None, "wrong", roots(), |_| {}).await;
    assert_eq!(result, Err(problem(Side::Imap, ProblemKind::WrongPassword)));
    // Reading works, sending does not (F10).
    s.smtp.lock().refuse_sign_in = true;
    let result = check_with_roots(&settings, None, PASSWORD, roots(), |_| {}).await;
    assert_eq!(result, Err(problem(Side::Smtp, ProblemKind::WrongPassword)));
}

#[tokio::test]
async fn the_fallback_login_name_is_tried_and_kept() {
    let s = servers(&[], Mode::Tls, Mode::Tls).await;
    let mut settings = s.settings(Mode::Tls, Mode::Tls);
    settings.user = "lina".into();
    let roots = || s.tls.roots.clone();
    let checked = check_with_roots(&settings, Some(USER), PASSWORD, roots(), |_| {})
        .await
        .unwrap();
    assert_eq!(checked.settings.user, USER);
    let result = check_with_roots(&settings, None, PASSWORD, roots(), |_| {}).await;
    assert_eq!(result, Err(problem(Side::Imap, ProblemKind::WrongPassword)));
}

#[tokio::test]
async fn a_certificate_for_another_name_is_a_certificate_problem() {
    // The servers present a certificate that the client does not trust, on implicit TLS and
    // after STARTTLS.
    let other = localhost().roots;
    for (imap_mode, smtp_mode, side) in [
        (Mode::Tls, Mode::Tls, Side::Imap),
        (Mode::StartTls, Mode::Tls, Side::Imap),
    ] {
        let s = servers(&[], imap_mode, smtp_mode).await;
        let result = check_with_roots(
            &s.settings(imap_mode, smtp_mode),
            None,
            PASSWORD,
            other.clone(),
            |_| {},
        )
        .await;
        assert_eq!(
            result,
            Err(problem(
                side,
                ProblemKind::Certificate(CertificateReason::UnknownIssuer)
            ))
        );
    }
    // Reading trusts its server; sending's certificate is refused after STARTTLS.
    let s = servers(&[], Mode::Tls, Mode::StartTls).await;
    let imap_tls = s.tls.roots.clone();
    let wrong_smtp = FakeSmtp::start(Mode::StartTls, &localhost()).await;
    let settings = settings(
        (s.imap.address, Mode::Tls),
        (wrong_smtp.address, Mode::StartTls),
    );
    let result = check_with_roots(&settings, None, PASSWORD, imap_tls, |_| {}).await;
    assert_eq!(
        result,
        Err(problem(
            Side::Smtp,
            ProblemKind::Certificate(CertificateReason::UnknownIssuer)
        ))
    );
}

#[tokio::test]
async fn a_trusted_certificate_for_another_name_is_the_wrong_name() {
    let s = servers(&[], Mode::Tls, Mode::Tls).await;
    let mut settings = s.settings(Mode::Tls, Mode::Tls);
    // The certificate is for "localhost", not for this address.
    settings.imap.host = "127.0.0.1".into();
    let result = check_with_roots(&settings, None, PASSWORD, s.tls.roots.clone(), |_| {}).await;
    let wrong_name = ProblemKind::Certificate(CertificateReason::WrongName);
    assert_eq!(result, Err(problem(Side::Imap, wrong_name)));
}

#[tokio::test]
async fn no_server_or_no_tls_on_the_port_cannot_connect() {
    let s = servers(&[], Mode::Tls, Mode::Tls).await;
    let roots = || s.tls.roots.clone();
    // Nothing listens on the IMAP port.
    let nothing = settings((closed_port(), Mode::Tls), (s.smtp.address, Mode::Tls));
    let result = check_with_roots(&nothing, None, PASSWORD, roots(), |_| {}).await;
    assert_eq!(result, Err(problem(Side::Imap, ProblemKind::CannotConnect)));
    // Reading works; nothing listens on the SMTP port.
    let no_smtp = settings((s.imap.address, Mode::Tls), (closed_port(), Mode::Tls));
    let result = check_with_roots(&no_smtp, None, PASSWORD, roots(), |_| {}).await;
    assert_eq!(result, Err(problem(Side::Smtp, ProblemKind::CannotConnect)));
    // A plain-text server where TLS was chosen.
    let plain = servers(&[], Mode::StartTls, Mode::Tls).await;
    let wrong_security = settings((plain.imap.address, Mode::Tls), (s.smtp.address, Mode::Tls));
    let result = check_with_roots(
        &wrong_security,
        None,
        PASSWORD,
        plain.tls.roots.clone(),
        |_| {},
    )
    .await;
    assert_eq!(result, Err(problem(Side::Imap, ProblemKind::CannotConnect)));
}

/// `.invalid` never resolves (RFC 6761); the resolver answers without asking a server.
#[tokio::test]
async fn a_host_that_does_not_resolve_is_not_found() {
    let s = servers(&[], Mode::Tls, Mode::Tls).await;
    let mut settings = s.settings(Mode::Tls, Mode::Tls);
    settings.imap.host = "imap.example.invalid".into();
    let result = check_with_roots(&settings, None, PASSWORD, s.tls.roots.clone(), |_| {}).await;
    assert_eq!(result, Err(problem(Side::Imap, ProblemKind::NotFound)));
}

/// Setup of Proton Mail Bridge (`setup::bridge_certificate`, `setup::check_bridge`): the
/// certificate is read with no sign-in, and the test then accepts only that certificate.
mod bridge {
    use hyperbox_imap::Fingerprint;
    use hyperbox_imap::setup::{bridge_certificate, check_bridge};

    use super::*;
    use hyperbox_conformance::tls::without_its_key;

    /// Bridge's two servers on 127.0.0.1, as its profile says.
    fn on_loopback(s: &Servers, mode: Mode) -> ImapSettings {
        let mut settings = s.settings(mode, mode);
        settings.imap.host = "127.0.0.1".into();
        settings.smtp.host = "127.0.0.1".into();
        settings
    }

    fn signed_in(s: &Servers) -> bool {
        let imap = s
            .imap
            .lock()
            .log
            .iter()
            .any(|l| l.contains("AUTHENTICATE") || l.contains("LOGIN"));
        imap || s.smtp.lock().log.iter().any(|l| l.starts_with("AUTH"))
    }

    #[tokio::test]
    async fn the_certificate_is_read_with_no_sign_in() {
        for mode in [Mode::StartTls, Mode::Tls] {
            let s = servers(&[], mode, mode).await;
            let settings = on_loopback(&s, mode);
            let seen = bridge_certificate(&settings.imap).await.unwrap();
            assert_eq!(seen.fingerprint, Fingerprint::of(&s.tls.cert), "{mode:?}");
            // rcgen's certificates start on 1 January 1975.
            let date = seen.valid_from_text();
            assert_eq!(date.as_deref(), Some("1975-01-01"), "{mode:?}");
            assert_eq!(s.imap.lock().connections, 1);
            assert!(!signed_in(&s), "{mode:?}");
        }
    }

    /// Bridge is not running: nothing listens. A host that is not a loopback IP literal is
    /// never asked. A server that cannot prove it holds the key shows nothing to trust.
    #[tokio::test]
    async fn nothing_to_trust_without_bridge_on_this_computer() {
        let s = servers(&[], Mode::StartTls, Mode::StartTls).await;
        let mut closed = on_loopback(&s, Mode::StartTls);
        closed.imap.port = closed_port().port();
        assert_eq!(
            bridge_certificate(&closed.imap).await,
            Err(ProblemKind::CannotConnect)
        );

        let named = s.settings(Mode::StartTls, Mode::StartTls);
        assert_eq!(named.imap.host, "localhost");
        assert_eq!(
            bridge_certificate(&named.imap).await,
            Err(ProblemKind::CannotConnect)
        );
        assert_eq!(s.imap.lock().connections, 0, "a named host is never asked");

        let tls = without_its_key();
        let imap = FakeImap::start(Mode::StartTls, &tls, &[]).await;
        let mut server = on_loopback(&s, Mode::StartTls).imap;
        server.port = imap.address.port();
        assert_eq!(
            bridge_certificate(&server).await,
            Err(ProblemKind::CannotConnect)
        );
    }

    #[tokio::test]
    async fn the_trusted_certificate_passes_and_another_is_refused_before_sign_in() {
        for mode in [Mode::StartTls, Mode::Tls] {
            let s = servers(&["UIDPLUS"], mode, mode).await;
            let settings = on_loopback(&s, mode);
            let trusted = Fingerprint::of(&s.tls.cert);
            let checked = check_bridge(&settings, PASSWORD, trusted, |_| {})
                .await
                .unwrap();
            assert_eq!(checked.settings, settings, "{mode:?}");
            assert!(signed_in(&s));

            let s = servers(&[], mode, mode).await;
            let settings = on_loopback(&s, mode);
            let other = Fingerprint::of(b"the certificate before a reinstall");
            let refused = check_bridge(&settings, PASSWORD, other, |_| {}).await;
            assert_eq!(
                refused.unwrap_err(),
                problem(
                    Side::Imap,
                    ProblemKind::Certificate(CertificateReason::Changed)
                ),
                "{mode:?}"
            );
            assert!(!signed_in(&s), "{mode:?}: the password never goes to it");
        }
    }

    /// The pin is for this computer only: a named host is refused before any connect, and the
    /// plain test keeps the CA check for a loopback server.
    #[tokio::test]
    async fn only_a_loopback_server_is_pinned() {
        let s = servers(&[], Mode::StartTls, Mode::StartTls).await;
        let trusted = Fingerprint::of(&s.tls.cert);
        let mut named = on_loopback(&s, Mode::StartTls);
        named.smtp.host = "localhost".into();
        let refused = check_bridge(&named, PASSWORD, trusted, |_| {}).await;
        assert_eq!(
            refused.unwrap_err(),
            problem(Side::Smtp, ProblemKind::CannotConnect)
        );
        assert_eq!(s.imap.lock().connections, 0, "refused before any connect");

        let settings = on_loopback(&s, Mode::StartTls);
        let mozilla = hyperbox_imap::setup::check(&settings, None, PASSWORD, |_| {}).await;
        assert_eq!(
            mozilla.unwrap_err(),
            problem(
                Side::Imap,
                ProblemKind::Certificate(CertificateReason::UnknownIssuer)
            )
        );
        assert!(!signed_in(&s));
    }
}
