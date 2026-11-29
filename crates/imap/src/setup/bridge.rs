//! Setup of an Account on Proton Mail Bridge (docs/adr/0016 D9, contract v14d note). Bridge
//! runs on this computer with a certificate that no authority signs, so Mozilla's roots refuse
//! it. Setup first looks at the certificate with no sign-in ([`bridge_certificate`]); the
//! person trusts it; the test ([`check_bridge`]) then accepts only that certificate, so the
//! Bridge password never goes to another server. Both are for a loopback IP literal only.

use std::sync::{Arc, Mutex, PoisonError};

use rustls::client::Resumption;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use time::{Date, Month};
use tokio::time::timeout;

use super::check::{CHECK_TIMEOUT, Checked, Problem, ProblemKind, Refusal, Side, check_with_tls};
use crate::limits::Limits;
use crate::pin::{CertPin, Fingerprint, is_loopback, pinned_tls};
use crate::session::Session;
use crate::settings::{ImapSettings, Server};

/// The certificate a server on this computer showed, after it proved it holds the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeCertificate {
    pub fingerprint: Fingerprint,
    /// Its "not before" date; `None` when the certificate does not read.
    pub valid_from: Option<Date>,
}

impl BridgeCertificate {
    /// [`Self::valid_from`] as `YYYY-MM-DD`.
    pub fn valid_from_text(&self) -> Option<String> {
        self.valid_from
            .map(|d| format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day()))
    }
}

/// Connects to the IMAP server on this computer and reads its certificate, with no sign-in.
/// A server that does not answer (Bridge is not running) is [`ProblemKind::CannotConnect`];
/// a host that is not a loopback IP literal is refused before any connect, with the same kind.
pub async fn bridge_certificate(server: &Server) -> Result<BridgeCertificate, ProblemKind> {
    if !is_loopback(&server.host) {
        return Err(ProblemKind::CannotConnect);
    }
    let seen = Arc::new(Mutex::new(None));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let algorithms = provider.signature_verification_algorithms;
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| ProblemKind::CannotConnect)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Seen {
            seen: Arc::clone(&seen),
            algorithms,
        }))
        .with_no_client_auth();
    config.resumption = Resumption::disabled();
    let reached = timeout(
        CHECK_TIMEOUT,
        Session::reach(server, Arc::new(config), Arc::new(Limits::unlimited())),
    )
    .await;
    if !matches!(reached, Ok(Ok(_))) {
        return Err(ProblemKind::CannotConnect);
    }
    let der = seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .ok_or(ProblemKind::CannotConnect)?;
    Ok(BridgeCertificate {
        fingerprint: Fingerprint::of(&der),
        valid_from: not_before(&der),
    })
}

/// [`super::check`] for Bridge: IMAP and SMTP on a loopback IP literal accept only the
/// `trusted` certificate. Another one is [`super::CertificateReason::Changed`], before any
/// sign-in. A server elsewhere is refused before any connect.
pub async fn check_bridge(
    settings: &ImapSettings,
    password: &str,
    trusted: Fingerprint,
    started: impl FnMut(Side),
) -> Result<Checked, Problem> {
    for (side, server) in [(Side::Imap, &settings.imap), (Side::Smtp, &settings.smtp)] {
        if !is_loopback(&server.host) {
            return Err(Problem {
                side,
                kind: ProblemKind::CannotConnect,
            });
        }
    }
    let pin = CertPin::new(Some(trusted));
    let tls = || Ok((pinned_tls(Arc::clone(&pin)), Refusal::default()));
    check_with_tls(settings, None, password, &tls, started).await
}

/// Keeps the certificate whose key signed the handshake; checks nothing else. Only the probe
/// uses it: it never signs in.
#[derive(Debug)]
struct Seen {
    seen: Arc<Mutex<Option<Vec<u8>>>>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl Seen {
    fn proved(
        &self,
        cert: &CertificateDer<'_>,
        valid: Result<HandshakeSignatureValid, rustls::Error>,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let valid = valid?;
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(cert.to_vec());
        Ok(valid)
    }
}

impl ServerCertVerifier for Seen {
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
        self.proved(
            cert,
            verify_tls12_signature(message, cert, dss, &self.algorithms),
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.proved(
            cert,
            verify_tls13_signature(message, cert, dss, &self.algorithms),
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// One DER element: its tag, its content and what follows it.
fn element(input: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = input.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let len = if first < 0x80 {
        usize::from(first)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 || rest.len() < count {
            return None;
        }
        let (bytes, after) = rest.split_at(count);
        rest = after;
        bytes.iter().fold(0, |len, &b| len << 8 | usize::from(b))
    };
    (rest.len() >= len).then(|| (tag, &rest[..len], &rest[len..]))
}

/// The "not before" date of an X.509 certificate (RFC 5280 4.1.2.5): UTCTime or
/// GeneralizedTime. Anything else is `None`.
fn not_before(der: &[u8]) -> Option<Date> {
    const SEQUENCE: u8 = 0x30;
    let (SEQUENCE, certificate, _) = element(der)? else {
        return None;
    };
    let (SEQUENCE, mut fields, _) = element(certificate)? else {
        return None;
    };
    // [0] version, then the serial number, the signature algorithm and the issuer.
    if element(fields)?.0 == 0xa0 {
        fields = element(fields)?.2;
    }
    for _ in 0..3 {
        fields = element(fields)?.2;
    }
    let (SEQUENCE, validity, _) = element(fields)? else {
        return None;
    };
    let (tag, time, _) = element(validity)?;
    let (year, rest) = match tag {
        // UTCTime: YYMMDD…, 50–99 are 1950–1999.
        0x17 => {
            let yy = digits(time.get(..2)?)?;
            (if yy >= 50 { 1900 + yy } else { 2000 + yy }, &time[2..])
        }
        0x18 => (digits(time.get(..4)?)?, &time[4..]),
        _ => return None,
    };
    let month = Month::try_from(u8::try_from(digits(rest.get(..2)?)?).ok()?).ok()?;
    let day = u8::try_from(digits(rest.get(2..4)?)?).ok()?;
    Date::from_calendar_date(i32::try_from(year).ok()?, month, day).ok()
}

fn digits(text: &[u8]) -> Option<u32> {
    text.iter().try_fold(0, |n: u32, &b| {
        b.is_ascii_digit().then(|| n * 10 + u32::from(b - b'0'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        if content.len() < 0x80 {
            out.push(content.len() as u8);
        } else {
            out.extend([0x82, (content.len() >> 8) as u8, content.len() as u8]);
        }
        out.extend(content);
        out
    }

    /// A certificate's outer shape with `time` as its "not before", and padding that makes
    /// the issuer take the long length form.
    fn certificate(version: bool, time: &[u8]) -> Vec<u8> {
        let mut tbs = Vec::new();
        if version {
            tbs.extend(tlv(0xa0, &tlv(0x02, &[2])));
        }
        tbs.extend(tlv(0x02, &[1, 2, 3]));
        tbs.extend(tlv(0x30, &tlv(0x06, &[1, 2])));
        tbs.extend(tlv(0x30, &[0x05; 200]));
        tbs.extend(tlv(
            0x30,
            &[time.to_vec(), tlv(0x17, b"991231235959Z")].concat(),
        ));
        tlv(0x30, &tlv(0x30, &tbs))
    }

    #[test]
    fn reads_the_not_before_date() {
        let date = |y, m, d| Date::from_calendar_date(y, m, d).unwrap();
        let utc = tlv(0x17, b"261118093000Z");
        assert_eq!(
            not_before(&certificate(true, &utc)),
            Some(date(2026, Month::November, 18))
        );
        assert_eq!(
            not_before(&certificate(false, &tlv(0x17, b"750101000000Z"))),
            Some(date(1975, Month::January, 1))
        );
        let generalized = tlv(0x18, b"20260302000000Z");
        assert_eq!(
            not_before(&certificate(true, &generalized)),
            Some(date(2026, Month::March, 2))
        );
        for bad in [
            tlv(0x17, b"261318000000Z"),
            tlv(0x17, b"26a118000000Z"),
            tlv(0x17, b"2611"),
            tlv(0x13, b"261118000000Z"),
        ] {
            assert_eq!(not_before(&certificate(true, &bad)), None);
        }
    }

    /// Certificate bytes come from whatever listens on the port: no input may panic.
    #[test]
    fn survives_garbage_certificates() {
        let good = certificate(true, &tlv(0x17, b"261118093000Z"));
        for input in crate::fuzz::inputs(
            &[0x30, 0x17, 0x18, 0x82, 0x84, 0xa0, 0, 1, 0xff, b'9'],
            5000,
        ) {
            let _ = not_before(&input);
            let _ = not_before(&[good.as_slice(), &input].concat());
        }
        for cut in 0..good.len() {
            let _ = not_before(&good[..cut]);
        }
    }
}
