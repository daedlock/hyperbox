//! The pinned certificates of an Account whose servers are on this computer (Proton Bridge;
//! contract v14d note, `hyperbox_imap::CertPin`). Each service keeps its fingerprint in its
//! own `discovered` facts as `certificate_sha256`. The pins live here while the process runs,
//! so the app's "Trust the new certificate" reaches the running loop without a new build.

use std::net::IpAddr;
use std::sync::Arc;

use hyperbox_core::contract::model::Account;
use hyperbox_imap::{CertPin, Fingerprint, ImapSettings, is_loopback};
use serde_json::Value;

/// The key in a service's `discovered`: 64 lowercase hex digits.
pub const CERTIFICATE: &str = "certificate_sha256";

/// The service whose server a certificate is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pinned {
    Mail,
    Submit,
}

pub(crate) struct AccountPins {
    mail: Arc<CertPin>,
    submit: Arc<CertPin>,
}

impl AccountPins {
    /// The pins of an Account with a server on a loopback address; `None` for the rest.
    ///
    /// Bridge uses one certificate for IMAP and SMTP. When both are on the same loopback IP
    /// and the records do not keep two different certificates, the two services share one pin:
    /// SMTP, which connects first at the first send, maybe days later, then accepts only the
    /// certificate IMAP trusted, and one "Trust the new certificate" trusts both.
    pub(crate) fn of(account: &Account, settings: &ImapSettings) -> Option<Self> {
        let (imap, smtp) = (&settings.imap.host, &settings.smtp.host);
        if !is_loopback(imap) && !is_loopback(smtp) {
            return None;
        }
        let mail = saved(&account.mail.discovered);
        let submit = saved(&account.submit.discovered);
        let one_server = is_loopback(imap) && imap.parse::<IpAddr>() == smtp.parse::<IpAddr>();
        let two_saved = matches!((mail, submit), (Some(m), Some(s)) if m != s);
        Some(if one_server && !two_saved {
            let pin = CertPin::new(mail.or(submit));
            Self {
                mail: Arc::clone(&pin),
                submit: pin,
            }
        } else {
            Self {
                mail: CertPin::new(mail),
                submit: CertPin::new(submit),
            }
        })
    }

    pub(crate) fn get(&self, pinned: Pinned) -> &Arc<CertPin> {
        match pinned {
            Pinned::Mail => &self.mail,
            Pinned::Submit => &self.submit,
        }
    }

    /// Each pin with `fingerprint(pin)`.
    pub(crate) fn each(
        &self,
        fingerprint: impl Fn(&CertPin) -> Option<Fingerprint>,
    ) -> Vec<(Pinned, Fingerprint)> {
        [Pinned::Mail, Pinned::Submit]
            .into_iter()
            .filter_map(|p| Some((p, fingerprint(self.get(p))?)))
            .collect()
    }
}

/// The saved fingerprint; none trusts the first certificate. A value that does not read
/// trusts no certificate: a damaged record never trusts a new one by itself.
fn saved(discovered: &Value) -> Option<Fingerprint> {
    discovered.get(CERTIFICATE).map(|saved| {
        saved
            .as_str()
            .and_then(Fingerprint::parse)
            .unwrap_or_else(|| Fingerprint::of(&[]))
    })
}

/// Writes `fingerprint` in the service's `discovered`, and keeps its other facts.
pub fn record_certificate(account: &mut Account, pinned: Pinned, fingerprint: Fingerprint) {
    let discovered = match pinned {
        Pinned::Mail => &mut account.mail.discovered,
        Pinned::Submit => &mut account.submit.discovered,
    };
    if !discovered.is_object() {
        *discovered = Value::Object(Default::default());
    }
    discovered[CERTIFICATE] = Value::String(fingerprint.to_string());
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// No value trusts the first certificate; a damaged value trusts none, never the next one.
    #[test]
    fn a_saved_value_that_does_not_read_trusts_no_certificate() {
        let bridge = Fingerprint::of(b"bridge");
        assert_eq!(saved(&Value::Null), None);
        assert_eq!(saved(&json!({ "quirks": {} })), None);
        assert_eq!(
            saved(&json!({ CERTIFICATE: bridge.to_string() })),
            Some(bridge)
        );
        for damaged in [json!(null), json!(""), json!("zz"), json!(42), json!([])] {
            let trusted = saved(&json!({ CERTIFICATE: damaged }));
            assert!(trusted.is_some_and(|t| t != bridge), "{damaged}");
        }
    }

    #[test]
    fn a_recorded_certificate_keeps_the_other_facts() {
        let mut account = crate::tests::proton_like();
        account.mail.discovered = json!({ "quirks": { "a": true } });
        let fingerprint = Fingerprint::of(b"bridge");
        record_certificate(&mut account, Pinned::Mail, fingerprint);
        record_certificate(&mut account, Pinned::Submit, fingerprint);
        assert_eq!(account.mail.discovered["quirks"]["a"], true);
        assert_eq!(
            account.mail.discovered[CERTIFICATE],
            fingerprint.to_string()
        );
        assert_eq!(
            account.submit.discovered,
            json!({ CERTIFICATE: fingerprint.to_string() })
        );
    }
}
