//! RFC 6186 and RFC 8314 SRV records for IMAP and submission.
//!
//! The system resolver need not authenticate DNS, so a target off the address's site (eTLD+1)
//! is kept but unverified: RFC 6186 §6 asks for the person's yes before a password goes there.

use hyperbox_core::contract::model::{CredentialRef, Security};

use super::{Found, Net, Srv, Step, address_then_local, by_server, same_site};

pub(super) async fn find(net: &impl Net, address: &str, domain: &str) -> Option<Found> {
    let ask = |service: &str| {
        let name = format!("_{service}._tcp.{domain}");
        async move { net.srv(&name).await }
    };
    let (imaps, imap, submissions, submission) = tokio::join!(
        ask("imaps"),
        ask("imap"),
        ask("submissions"),
        ask("submission")
    );
    let mail = choose(domain, &imaps, &imap)?;
    let submit = choose(domain, &submissions, &submission)?;
    Some(Found {
        profile: by_server(&mail.host),
        verified: mail.verified && submit.verified,
        mail: address_then_local(address, &mail.host, mail.port, mail.security, mail.verified),
        submit: address_then_local(
            address,
            &submit.host,
            submit.port,
            submit.security,
            submit.verified,
        ),
        calendar: Vec::new(),
        auth: vec![CredentialRef::Password],
        from: Step::Srv,
    })
}

#[derive(Debug, PartialEq, Eq)]
struct Target {
    host: String,
    port: u16,
    security: Security,
    /// On the site of the address domain.
    verified: bool,
}

/// The target to use: the lowest priority, implicit TLS on a tie, then by weight (RFC 2782).
fn choose(domain: &str, implicit: &[Srv], upgrade: &[Srv]) -> Option<Target> {
    let mut candidates = Vec::new();
    for (records, security) in [(implicit, Security::Tls), (upgrade, Security::StartTls)] {
        for record in records {
            let host = record.target.trim_end_matches('.').to_ascii_lowercase();
            // Target "." or port 0: the service is not offered there.
            if record.port > 0 && crate::is_host(&host) {
                let verified = same_site(&host, domain);
                candidates.push((
                    record,
                    Target {
                        host,
                        port: record.port,
                        security,
                        verified,
                    },
                ));
            }
        }
    }
    let rank = |record: &Srv, target: &Target| (record.priority, target.security != Security::Tls);
    let best = candidates.iter().map(|(r, t)| rank(r, t)).min()?;
    candidates.retain(|(r, t)| rank(r, t) == best);
    // RFC 2782: zero weights precede positive weights; a draw of zero can select either
    // when all weights are zero, or a zero-weight target when mixed.
    fastrand::shuffle(&mut candidates);
    candidates.sort_by_key(|(r, _)| r.weight != 0);
    let total: u64 = candidates.iter().map(|(r, _)| u64::from(r.weight)).sum();
    let draw = fastrand::u64(0..=total);
    let mut sum = 0;
    candidates.into_iter().find_map(|(r, t)| {
        sum += u64::from(r.weight);
        (sum >= draw).then_some(t)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn srv(priority: u16, port: u16, host: &str) -> Srv {
        Srv {
            priority,
            weight: 0,
            port,
            target: host.into(),
        }
    }

    #[test]
    fn respects_srv_priority_ports_and_implicit_tls_on_ties() {
        let tls = [srv(10, 1993, "MAIL.example.org.")];
        let upgrade = [srv(10, 1143, "other.example.org.")];
        let found = choose("example.org", &tls, &upgrade).unwrap();
        assert_eq!(
            found,
            Target {
                host: "mail.example.org".into(),
                port: 1993,
                security: Security::Tls,
                verified: true,
            }
        );
        let preferred = [srv(5, 1143, "other.example.org.")];
        assert_eq!(
            choose("example.org", &tls, &preferred).unwrap().security,
            Security::StartTls
        );
    }

    #[test]
    fn skips_unavailable_targets() {
        let unavailable = [srv(0, 993, "."), srv(0, 0, "mail.example.org.")];
        assert!(choose("example.org", &unavailable, &[]).is_none());
        let own = [srv(0, 1587, "example.org.")];
        assert_eq!(
            choose("example.org", &unavailable, &own).unwrap().port,
            1587
        );
    }

    /// The eTLD+1 guard: a target on another site is kept, unverified.
    #[test]
    fn a_target_on_another_site_is_unverified() {
        for (domain, host, verified) in [
            ("example.org", "imap.example.org.", true),
            ("mail.example.co.uk", "imap.example.co.uk.", true),
            ("example.org", "example.org.evil.test.", false),
            ("example.org", "notexample.org.", false),
            ("example.org", "imap.fastmail.com.", false),
            ("example.co.uk", "imap.other.co.uk.", false),
        ] {
            let target = choose(domain, &[srv(0, 993, host)], &[]).unwrap();
            assert_eq!(target.verified, verified, "{domain} → {host}");
        }
    }
}
