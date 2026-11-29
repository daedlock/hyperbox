//! Trust on first use for a server on this computer (Proton Bridge; module `pin`). Each fake
//! server has its own self-signed certificate; the client trusts no authority for it.

use std::sync::Arc;

use hyperbox_core::contract::source::{MailSource, MailSubmission};
use hyperbox_core::contract::{Blocked, Error};
use hyperbox_imap::{CertPin, Fingerprint, ImapSettings, ImapSource, SmtpSubmission};

use hyperbox_conformance::imap::{FakeImap, PASSWORD};
use hyperbox_conformance::servers::{Mode, password, settings};
use hyperbox_conformance::smtp::FakeSmtp;
use hyperbox_conformance::tls::{Tls, localhost, localhost_tls12, without_its_key};

const RAW: &[u8] = b"From: lina@example.com\r\nTo: omar@example.com\r\nSubject: Hi\r\n\r\nHi\r\n";

const TRUST_CHANGED: Error = Error::Blocked {
    reason: Blocked::TrustChanged,
    help: None,
};

struct Bridge {
    imap: FakeImap,
    smtp: FakeSmtp,
    settings: ImapSettings,
}

/// Bridge's two servers with `tls`'s certificate, on 127.0.0.1 as its profile says.
async fn bridge(tls: &Tls, mode: Mode) -> Bridge {
    let imap = FakeImap::start(mode, tls, &[]).await;
    let smtp = FakeSmtp::start(mode, tls).await;
    let mut settings = settings((imap.address, mode), (smtp.address, mode));
    settings.imap.host = "127.0.0.1".into();
    settings.smtp.host = "127.0.0.1".into();
    Bridge {
        imap,
        smtp,
        settings,
    }
}

impl Bridge {
    /// The source and the submission as `hyperbox-backends` makes them: Mozilla's roots, and
    /// the Account's pins.
    fn clients(&self, mail: &Arc<CertPin>, submit: &Arc<CertPin>) -> (ImapSource, SmtpSubmission) {
        (
            ImapSource::new(self.settings.clone(), password(PASSWORD)).with_pin(mail.clone()),
            SmtpSubmission::new(&self.settings, password(PASSWORD)).with_pin(submit.clone()),
        )
    }

    fn signed_in(&self) -> bool {
        let imap = self
            .imap
            .lock()
            .log
            .iter()
            .any(|l| l.contains("AUTHENTICATE") || l.contains("LOGIN"));
        let smtp = self.smtp.lock().log.iter().any(|l| l.starts_with("AUTH"));
        imap || smtp
    }
}

fn fingerprint(tls: &Tls) -> Fingerprint {
    Fingerprint::of(&tls.cert)
}

#[tokio::test]
async fn the_first_connect_pins_and_the_same_certificate_passes() {
    for mode in [Mode::StartTls, Mode::Tls] {
        let tls = localhost();
        let bridge = bridge(&tls, mode).await;
        let (mail, submit) = (CertPin::new(None), CertPin::new(None));
        let (source, submission) = bridge.clients(&mail, &submit);
        source.connect().await.unwrap();
        submission.send(RAW, None).await.unwrap();
        assert!(bridge.signed_in());
        for pin in [&mail, &submit] {
            assert_eq!(pin.trusted(), Some(fingerprint(&tls)), "{mode:?}");
            assert_eq!(pin.unsaved(), Some(fingerprint(&tls)), "{mode:?}");
        }

        // The next start reads the saved fingerprint: nothing new to save.
        let saved = || CertPin::new(Some(fingerprint(&tls)));
        let (mail, submit) = (saved(), saved());
        let (source, submission) = bridge.clients(&mail, &submit);
        source.connect().await.unwrap();
        submission.send(RAW, None).await.unwrap();
        assert_eq!(bridge.smtp.lock().delivered.len(), 2);
        for pin in [&mail, &submit] {
            assert_eq!((pin.unsaved(), pin.changed()), (None, None));
        }
    }
}

/// Bridge was installed again: its new certificate stops reading and sending before any
/// sign-in, each time, until the person trusts it. "Do not trust" leaves the pin as it is.
#[tokio::test]
async fn another_certificate_is_blocked_until_the_person_trusts_it() {
    let (old, new) = (localhost(), localhost());
    let bridge = bridge(&new, Mode::StartTls).await;
    let pin = || CertPin::new(Some(fingerprint(&old)));
    let (mail, submit) = (pin(), pin());
    let (source, submission) = bridge.clients(&mail, &submit);
    for _ in 0..2 {
        assert_eq!(source.connect().await.unwrap_err(), TRUST_CHANGED);
        assert_eq!(source.sync(None, 50).await.unwrap_err(), TRUST_CHANGED);
        assert_eq!(submission.send(RAW, None).await.unwrap_err(), TRUST_CHANGED);
    }
    assert!(
        !bridge.signed_in(),
        "the password never goes to the new certificate"
    );
    assert!(bridge.smtp.lock().delivered.is_empty());
    for pin in [&mail, &submit] {
        assert_eq!(pin.trusted(), Some(fingerprint(&old)));
        assert_eq!(pin.changed(), Some(fingerprint(&new)));
        assert_eq!(pin.unsaved(), None);
    }

    for pin in [&mail, &submit] {
        pin.trust(pin.changed().unwrap());
    }
    source.connect().await.unwrap();
    submission.send(RAW, None).await.unwrap();
    assert_eq!(bridge.smtp.lock().delivered.len(), 1);
    assert_eq!(mail.trusted(), Some(fingerprint(&new)));
}

/// A pin never replaces the CA check of a host that is not a loopback IP literal, even with
/// the right fingerprint: `localhost` is a name, and any resolver can answer it.
#[tokio::test]
async fn a_named_host_keeps_the_ca_check_whatever_the_pin_says() {
    let tls = localhost();
    let imap = FakeImap::start(Mode::StartTls, &tls, &[]).await;
    let smtp = FakeSmtp::start(Mode::StartTls, &tls).await;
    let named = settings(
        (imap.address, Mode::StartTls),
        (smtp.address, Mode::StartTls),
    );
    assert_eq!(named.imap.host, "localhost");

    let right = CertPin::new(Some(fingerprint(&tls)));
    let source = ImapSource::new(named.clone(), password(PASSWORD)).with_pin(right.clone());
    let error = source.connect().await.unwrap_err();
    assert!(
        matches!(&error, Error::Offline(m) if m.contains("UnknownIssuer")),
        "{error:?}"
    );
    let submission = SmtpSubmission::new(&named, password(PASSWORD)).with_pin(right.clone());
    let error = submission.send(RAW, None).await.unwrap_err();
    assert!(
        matches!(&error, Error::Offline(m) if m.contains("UnknownIssuer")),
        "{error:?}"
    );
    assert_eq!(right.changed(), None, "the pin was not asked");

    // A wrong pin does not stop a server that the CA check accepts.
    let other = fingerprint(&localhost());
    let wrong = CertPin::new(Some(other));
    let source = ImapSource::with_tls(named.clone(), password(PASSWORD), tls.client.clone())
        .with_pin(wrong.clone());
    source.connect().await.unwrap();
    let submission = SmtpSubmission::with_tls(&named, password(PASSWORD), tls.client.clone())
        .with_pin(wrong.clone());
    submission.send(RAW, None).await.unwrap();
    assert_eq!((wrong.trusted(), wrong.changed()), (Some(other), None));
}

/// A session resumed from an earlier connect skips the certificate check: after the person
/// trusts another certificate, a new connection to the old server must still be refused
/// before any sign-in, from the same source and submission (a running loop keeps them). An old
/// server that speaks only TLS 1.2 resumes with a session id, not a ticket: turning off only
/// TLS 1.2 tickets would let it through (HB-235 re-review L1).
#[tokio::test]
async fn a_new_connection_checks_the_pin_again_after_a_trust() {
    for (mode, old) in [
        (Mode::StartTls, localhost()),
        (Mode::Tls, localhost()),
        (Mode::StartTls, localhost_tls12()),
        (Mode::Tls, localhost_tls12()),
    ] {
        let new = localhost();
        let bridge = bridge(&old, mode).await;
        let pin = CertPin::new(None);
        let (source, submission) = bridge.clients(&pin, &pin);
        source.connect().await.unwrap();
        submission.send(RAW, None).await.unwrap();
        assert_eq!(pin.trusted(), Some(fingerprint(&old)));

        pin.trust(fingerprint(&new));
        // The server closes the kept connection, so the next connect opens a new one.
        bridge.imap.lock().fail_next("LIST", "* BYE closing");
        source.folders().await.unwrap_err();
        let signed_in = |b: &Bridge| {
            let imap = b.imap.lock().logged("AUTHENTICATE").len();
            let smtp = b
                .smtp
                .lock()
                .log
                .iter()
                .filter(|l| l.starts_with("AUTH"))
                .count();
            (imap, smtp)
        };
        let before = signed_in(&bridge);
        let connections = bridge.imap.lock().connections;
        assert_eq!(
            source.connect().await.unwrap_err(),
            TRUST_CHANGED,
            "{mode:?}"
        );
        assert_eq!(submission.send(RAW, None).await.unwrap_err(), TRUST_CHANGED);
        assert_eq!(
            bridge.imap.lock().connections,
            connections + 1,
            "a new connection"
        );
        assert_eq!(signed_in(&bridge), before, "no sign-in to the old server");
        assert_eq!(bridge.smtp.lock().delivered.len(), 1);
        assert_eq!(pin.changed(), Some(fingerprint(&old)));
    }
}

/// A server that shows Bridge's certificate without its key: the handshake fails, nothing is
/// pinned, and no password goes out.
#[tokio::test]
async fn a_certificate_without_its_key_is_never_trusted() {
    for mode in [Mode::StartTls, Mode::Tls] {
        let impostor = without_its_key();
        let bridge = bridge(&impostor, mode).await;
        let (mail, submit) = (CertPin::new(None), CertPin::new(None));
        let (source, submission) = bridge.clients(&mail, &submit);
        let error = source.connect().await.unwrap_err();
        assert!(matches!(error, Error::Offline(_)), "{mode:?} {error:?}");
        submission.send(RAW, None).await.unwrap_err();
        assert!(!bridge.signed_in(), "{mode:?}");
        for pin in [&mail, &submit] {
            assert_eq!(
                (pin.trusted(), pin.unsaved(), pin.changed()),
                (None, None, None)
            );
        }
    }
}

/// The refused certificate is recorded only after the server proves its key, so "Trust the
/// new certificate" never saves one the server cannot use.
#[tokio::test]
async fn a_refused_certificate_is_recorded_only_with_its_key() {
    let (trusted, impostor) = (localhost(), without_its_key());
    let bridge = bridge(&impostor, Mode::StartTls).await;
    let pin = CertPin::new(Some(fingerprint(&trusted)));
    let (source, submission) = bridge.clients(&pin, &pin);
    assert_ne!(source.connect().await.unwrap_err(), TRUST_CHANGED);
    assert_ne!(submission.send(RAW, None).await.unwrap_err(), TRUST_CHANGED);
    assert!(!bridge.signed_in());
    assert_eq!(
        (pin.trusted(), pin.changed()),
        (Some(fingerprint(&trusted)), None)
    );
}
