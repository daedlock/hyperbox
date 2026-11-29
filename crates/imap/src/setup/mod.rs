//! Adding an IMAP Account (journey spec `product/journeys/first-run-imap.md`): the settings of
//! an address come from `hyperbox_providers::discovery`; [`proposal`] turns them into the IMAP
//! and SMTP settings that [`check`] tests with the password before anything is saved.

mod bridge;
mod check;

pub use bridge::{BridgeCertificate, bridge_certificate, check_bridge};
pub use check::{
    CHECK_TIMEOUT, CertificateReason, Checked, Problem, ProblemKind, Side, check, check_with_roots,
};

use hyperbox_core::contract::model::{Endpoint, Security as Encryption};
use hyperbox_providers::GOOGLE;
use hyperbox_providers::discovery::Found;

use crate::settings::{ImapSettings, Security, Server};

/// The settings to check for an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub settings: ImapSettings,
    /// A second login name to try when the server refuses the first (iCloud: the name part
    /// after the whole address).
    pub fallback_user: Option<String>,
}

/// The first mail and submission servers that discovery found, and the second login name on
/// the same mail server. `None` when a side has no server.
pub fn proposal(found: &Found) -> Option<Proposal> {
    let mail = &found.mail.first()?.value;
    let submit = &found.submit.first()?.value;
    let fallback_user = found
        .mail
        .iter()
        .skip(1)
        .map(|c| &c.value)
        .find(|e| (&e.host, e.port) == (&mail.host, mail.port) && e.user != mail.user)
        .map(|e| e.user.clone());
    Some(Proposal {
        settings: ImapSettings {
            imap: server(mail),
            smtp: server(submit),
            user: mail.user.clone(),
            sent_copy: !found.profile.is_some_and(|p| p.smtp_saves_sent),
        },
        fallback_user,
    })
}

/// A Google sign-in can return a Workspace address on a custom domain.
pub fn gmail_settings(address: &str) -> ImapSettings {
    let server = |s: hyperbox_providers::Server| Server {
        host: s.host.into(),
        port: s.port,
        security: security(s.security),
    };
    let servers = GOOGLE.mail.zip(GOOGLE.submit);
    let (imap, smtp) = servers.expect("the Google profile has servers");
    ImapSettings {
        imap: server(imap),
        smtp: server(smtp),
        user: address.to_owned(),
        sent_copy: !GOOGLE.smtp_saves_sent,
    }
}

fn server(endpoint: &Endpoint) -> Server {
    Server {
        host: endpoint.host.clone(),
        port: endpoint.port,
        security: security(endpoint.security),
    }
}

fn security(security: Encryption) -> Security {
    match security {
        Encryption::Tls => Security::Tls,
        Encryption::StartTls => Security::StartTls,
    }
}

#[cfg(test)]
mod tests {
    use hyperbox_providers::discovery::{Candidate, Step, by_profile};
    use hyperbox_providers::{MICROSOFT_365, PROFILES};

    use super::*;

    fn propose(address: &str) -> Proposal {
        proposal(&by_profile(address).unwrap()).unwrap()
    }

    #[test]
    fn gmail_uses_an_app_password_and_no_sent_copy() {
        let found = propose("Lina@GMail.com");
        let s = found.settings;
        assert_eq!(
            (s.imap.host.as_str(), s.imap.port, s.imap.security),
            ("imap.gmail.com", 993, Security::Tls)
        );
        assert_eq!(
            (s.smtp.host.as_str(), s.smtp.port, s.smtp.security),
            ("smtp.gmail.com", 465, Security::Tls)
        );
        assert_eq!(s.user, "Lina@GMail.com");
        assert!(!s.sent_copy);
        assert_eq!(found.fallback_user, None);
        assert_eq!(gmail_settings("lina@example.com").imap, s.imap);
    }

    #[test]
    fn icloud_signs_in_with_the_address_then_the_name_part() {
        let found = propose("lina@me.com");
        assert_eq!(found.settings.user, "lina@me.com");
        assert_eq!(found.fallback_user.as_deref(), Some("lina"));
        assert_eq!(found.settings.smtp.port, 587);
        assert_eq!(found.settings.smtp.security, Security::StartTls);
        assert!(found.settings.sent_copy);
    }

    /// A custom domain found by its MX gets the provider's servers and Sent copy rule.
    #[test]
    fn a_custom_domain_on_microsoft_365_needs_no_sent_copy() {
        let candidate = |host: &str, port, user: &str| Candidate {
            value: Endpoint {
                host: host.into(),
                port,
                security: Encryption::StartTls,
                user: user.into(),
            },
            verified: false,
        };
        let found = Found {
            profile: Some(&MICROSOFT_365),
            mail: vec![candidate("outlook.office365.com", 993, "lina@example.org")],
            submit: vec![candidate("smtp.office365.com", 587, "lina@example.org")],
            calendar: Vec::new(),
            auth: MICROSOFT_365.credentials.to_vec(),
            from: Step::MxProfile,
            verified: false,
        };
        let p = proposal(&found).unwrap();
        assert!(!p.settings.sent_copy);
        assert_eq!(p.fallback_user, None);
        assert_eq!(p.settings.smtp.security, Security::StartTls);

        // From DNS: the address, then the name part on the same server; another server's
        // login is not a fallback.
        let found = Found {
            profile: None,
            mail: vec![
                candidate("mail.example.org", 993, "lina@example.org"),
                candidate("other.example.org", 993, "x"),
                candidate("mail.example.org", 993, "lina"),
            ],
            ..found
        };
        let p = proposal(&found).unwrap();
        assert!(p.settings.sent_copy);
        assert_eq!(p.fallback_user.as_deref(), Some("lina"));
        assert_eq!(
            proposal(&Found {
                submit: vec![],
                ..found
            }),
            None
        );
    }

    /// The presets of setup by address before profiles (HB-215): the same servers, login and
    /// Sent copy for each domain.
    #[test]
    fn presets_are_the_same_as_before_profiles() {
        let tls = |host: &str, port| Server {
            host: host.into(),
            port,
            security: Security::Tls,
        };
        let starttls = |host: &str, port| Server {
            host: host.into(),
            port,
            security: Security::StartTls,
        };
        let fastmail = [
            "fastmail.com",
            "fastmail.fm",
            "fastmail.net",
            "fastmail.to",
            "fastmail.us",
            "fastmail.cn",
            "fastmail.co.uk",
            "fastmail.com.au",
            "fastmail.de",
            "fastmail.es",
            "fastmail.in",
            "fastmail.jp",
            "messagingengine.com",
            "sent.com",
        ];
        let yahoo = [
            "yahoo.com",
            "ymail.com",
            "rocketmail.com",
            "yahoo.co.uk",
            "yahoo.fr",
            "yahoo.de",
            "yahoo.it",
            "yahoo.es",
            "yahoo.ca",
            "yahoo.com.au",
            "yahoo.co.in",
            "yahoo.com.br",
            "yahoo.com.mx",
        ];
        let mut before: Vec<(&str, Server, Server, bool, bool)> = Vec::new();
        for d in ["gmail.com", "googlemail.com"] {
            before.push((
                d,
                tls("imap.gmail.com", 993),
                tls("smtp.gmail.com", 465),
                false,
                false,
            ));
        }
        for d in fastmail {
            before.push((
                d,
                tls("imap.fastmail.com", 993),
                tls("smtp.fastmail.com", 465),
                false,
                true,
            ));
        }
        for d in ["icloud.com", "me.com", "mac.com"] {
            before.push((
                d,
                tls("imap.mail.me.com", 993),
                starttls("smtp.mail.me.com", 587),
                true,
                true,
            ));
        }
        for d in yahoo {
            before.push((
                d,
                tls("imap.mail.yahoo.com", 993),
                tls("smtp.mail.yahoo.com", 465),
                false,
                true,
            ));
        }
        // iCloud's login is the address and then the name part (so CalDAV, which takes only the
        // address, signs in with the mail login).
        for (domain, imap, smtp, local_fallback, sent_copy) in before {
            let address = format!("lina@{domain}");
            let found = propose(&address);
            let expected = ImapSettings {
                imap,
                smtp,
                user: address,
                sent_copy,
            };
            assert_eq!(found.settings, expected, "{domain}");
            assert_eq!(
                found.fallback_user.as_deref(),
                local_fallback.then_some("lina"),
                "{domain}"
            );
        }
    }

    /// Every profile is used: each of its domains gives settings to check.
    #[test]
    fn every_profile_domain_gives_settings() {
        for p in PROFILES {
            for domain in p.domains {
                let found = propose(&format!("lina@{domain}"));
                assert_eq!(found.settings.imap.host, p.mail.unwrap().host, "{domain}");
            }
        }
    }

    #[test]
    fn survives_garbage_addresses() {
        for input in crate::fuzz::inputs(b"@.-a1 \t/?#%\xc3\xa9", 5000) {
            let text = String::from_utf8_lossy(&input);
            if let Ok(found) = by_profile(&text) {
                assert!(proposal(&found).is_some());
            }
        }
    }
}
