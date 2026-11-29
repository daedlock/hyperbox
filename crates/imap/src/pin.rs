//! Trust on first use for a mail server on this computer (Proton Bridge; docs/adr/0016 D9,
//! contract v14d note). Bridge makes its own certificate at install, so no authority signs it.
//! The first connect trusts the certificate that proves it holds its key, and every later
//! connect accepts only that certificate's SHA-256 fingerprint. Another certificate stops the
//! connection before any sign-in with [`Blocked::TrustChanged`]; only the person can trust it.
//!
//! Pinning is for a loopback IP literal only ([`is_loopback`]): no authority signs a
//! certificate for one, so a pin never replaces a CA check that could pass. Every other host
//! keeps the CA check, whatever its record holds.
//!
//! [`Blocked::TrustChanged`]: hyperbox_core::contract::Blocked::TrustChanged

use std::fmt;
use std::io;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rustls::client::Resumption;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, OtherError, SignatureScheme};

/// The SHA-256 of a certificate (its DER bytes). Text is 64 lowercase hex digits.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint([u8; 32]);

impl Fingerprint {
    pub fn of(certificate: &[u8]) -> Self {
        let digest = ring::digest::digest(&ring::digest::SHA256, certificate);
        let mut bytes = [0; 32];
        bytes.copy_from_slice(digest.as_ref());
        Self(bytes)
    }

    /// Reads the text form (case does not matter); anything else is `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.as_bytes();
        if text.len() != 64 {
            return None;
        }
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(text.chunks(2)) {
            let pair = std::str::from_utf8(pair).ok()?;
            *byte = u8::from_str_radix(pair, 16).ok()?;
        }
        Some(Self(bytes))
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fingerprint({self})")
    }
}

/// The host is an IP literal of this computer (`127.0.0.0/8`, `::1`). A name such as
/// `localhost` is not: the resolver could send it anywhere.
pub fn is_loopback(host: &str) -> bool {
    host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// The trusted certificate of one server, shared by every connection to it.
#[derive(Debug, Default)]
pub struct CertPin {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    trusted: Option<Fingerprint>,
    /// Trusted on the first connect, and the record does not have it yet.
    unsaved: bool,
    /// What the last refused connect showed.
    changed: Option<Fingerprint>,
}

impl CertPin {
    /// `trusted`: the fingerprint the record keeps; `None` trusts the first certificate.
    pub fn new(trusted: Option<Fingerprint>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                trusted,
                ..State::default()
            }),
        })
    }

    pub fn trusted(&self) -> Option<Fingerprint> {
        self.lock().trusted
    }

    /// The fingerprint trusted on the first connect, until [`Self::saved`]: the caller saves
    /// it in the record.
    pub fn unsaved(&self) -> Option<Fingerprint> {
        let state = self.lock();
        state.trusted.filter(|_| state.unsaved)
    }

    /// The record keeps `fingerprint` now.
    pub fn saved(&self, fingerprint: Fingerprint) {
        let mut state = self.lock();
        if state.trusted == Some(fingerprint) {
            state.unsaved = false;
        }
    }

    /// The other certificate that the last refused connect showed.
    pub fn changed(&self) -> Option<Fingerprint> {
        self.lock().changed
    }

    /// Trusts this certificate from now on (the person's "Trust the new certificate").
    pub fn trust(&self, fingerprint: Fingerprint) {
        let mut state = self.lock();
        state.trusted = Some(fingerprint);
        state.unsaved = false;
        state.changed = None;
    }

    /// The server proved it holds the key of `seen`. The first one is trusted from now on;
    /// another one is refused and kept for "Trust the new certificate", so it is always a
    /// certificate whose key the server showed.
    fn proved(&self, seen: Fingerprint) -> bool {
        let mut state = self.lock();
        match state.trusted {
            None => {
                state.trusted = Some(seen);
                state.unsaved = true;
                true
            }
            Some(trusted) if trusted == seen => true,
            Some(_) => {
                state.changed = Some(seen);
                false
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The TLS setup of a pinned server. The caller checks [`is_loopback`] first.
pub(crate) fn pinned_tls(pin: Arc<CertPin>) -> Arc<ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let algorithms = provider.signature_verification_algorithms;
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinVerifier { pin, algorithms }))
        .with_no_client_auth();
    // A resumed session skips the certificate check, so it could pass a certificate that a
    // later "Trust the new certificate" no longer trusts.
    config.resumption = Resumption::disabled();
    Arc::new(config)
}

/// The refusal of another certificate, inside the TLS error.
#[derive(Debug)]
struct TrustChanged;

impl fmt::Display for TrustChanged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the certificate is not the trusted one")
    }
}

impl std::error::Error for TrustChanged {}

fn refused() -> rustls::Error {
    rustls::Error::InvalidCertificate(CertificateError::Other(OtherError(Arc::new(TrustChanged))))
}

/// The handshake failed because the pin refused the certificate.
pub(crate) fn is_trust_changed(error: &io::Error) -> bool {
    let Some(rustls::Error::InvalidCertificate(CertificateError::Other(other))) = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
    else {
        return false;
    };
    other.0.downcast_ref::<TrustChanged>().is_some()
}

#[derive(Debug)]
struct PinVerifier {
    pin: Arc<CertPin>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl PinVerifier {
    /// A valid signature by the certificate's key proves the server holds it.
    fn proved(
        &self,
        cert: &CertificateDer<'_>,
        valid: Result<HandshakeSignatureValid, rustls::Error>,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let valid = valid?;
        if self.pin.proved(Fingerprint::of(cert)) {
            Ok(valid)
        } else {
            Err(refused())
        }
    }
}

impl ServerCertVerifier for PinVerifier {
    /// The name and the dates do not count: the pin is the trust. The pin is checked in
    /// [`Self::proved`], after the server signs with the certificate's key; TLS 1.2 and 1.3
    /// both ask for that signature before the handshake ends.
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let valid = verify_tls12_signature(message, cert, dss, &self.algorithms);
        self.proved(cert, valid)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let valid = verify_tls13_signature(message, cert, dss, &self.algorithms);
        self.proved(cert, valid)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_loopback_ip_literal_can_be_pinned() {
        for host in ["127.0.0.1", "127.8.9.10", "::1"] {
            assert!(is_loopback(host), "{host}");
        }
        for host in [
            "localhost",
            "127.0.0.1.example.com",
            "0.0.0.0",
            "192.168.1.2",
            "::",
            "imap.proton.me",
            "[::1]",
            "",
        ] {
            assert!(!is_loopback(host), "{host}");
        }
    }

    #[test]
    fn a_fingerprint_reads_back_its_text() {
        let fingerprint = Fingerprint::of(b"certificate");
        let text = fingerprint.to_string();
        assert_eq!(text.len(), 64);
        assert_eq!(Fingerprint::parse(&text), Some(fingerprint));
        assert_eq!(Fingerprint::parse(&text.to_uppercase()), Some(fingerprint));
        for bad in [
            "",
            "ab",
            &text[1..],
            &format!("{text}0"),
            &text.replace('a', "g"),
        ] {
            assert_eq!(Fingerprint::parse(bad), None, "{bad}");
        }
        // Not ASCII: a multi-byte character must not split a pair or panic.
        assert_eq!(Fingerprint::parse(&"é".repeat(32)), None);
    }

    #[test]
    fn the_first_proved_certificate_is_trusted_and_saved_once() {
        let (a, b) = (Fingerprint::of(b"a"), Fingerprint::of(b"b"));
        let pin = CertPin::new(None);
        assert!(pin.proved(a));
        assert_eq!(pin.unsaved(), Some(a));
        pin.saved(b);
        assert_eq!(
            pin.unsaved(),
            Some(a),
            "another fingerprint is not this one"
        );
        pin.saved(a);
        assert_eq!(pin.unsaved(), None);
        assert!(!pin.proved(b));
        assert_eq!((pin.trusted(), pin.changed()), (Some(a), Some(b)));
        pin.trust(b);
        assert!(pin.proved(b));
        assert_eq!((pin.changed(), pin.unsaved()), (None, None));
    }
}
