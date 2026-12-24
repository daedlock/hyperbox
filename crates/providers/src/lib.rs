//! What Hyperbox knows about each mail provider (docs/adr/0016 D9): the address domains it
//! hosts, the MX hosts of its custom domains, its servers, how a person signs in, how it keeps
//! mail, where its calendar is, and its help pages. One file per provider; each file names the
//! official pages its values come from. Check them again before a release.
//!
//! The profiles are data. [`discovery`] finds the settings of an address from them and from the
//! network.

mod address;
mod aol;
pub mod cloudflare;
pub mod discovery;
mod fastmail;
mod generic;
mod gmx;
mod google;
mod icloud;
mod microsoft;
mod proton;
mod webde;
mod yahoo;
mod yandex;
mod zoho;

use std::time::Duration;

use hyperbox_core::contract::model::{
    Account, ArchiveMode, CredentialRef, MailBackend, MailSemantics, ProfileId, Security,
};

pub use address::{domain_of, is_address, is_host, local_part};
pub use aol::AOL;
pub use fastmail::FASTMAIL;
pub use generic::GENERIC;
pub use gmx::{GMX_COM, GMX_NET};
pub use google::GOOGLE;
pub use icloud::ICLOUD;
pub use microsoft::{MICROSOFT_365, OUTLOOK};
pub use proton::PROTON;
pub use webde::WEB_DE;
pub use yahoo::YAHOO;
pub use yandex::YANDEX;
pub use zoho::ZOHO;

/// Every provider with a profile. [`GENERIC`] is for the rest.
pub const PROFILES: &[&Profile] = &[
    &GOOGLE,
    &OUTLOOK,
    &MICROSOFT_365,
    &FASTMAIL,
    &ICLOUD,
    &YAHOO,
    &AOL,
    &ZOHO,
    &GMX_COM,
    &GMX_NET,
    &WEB_DE,
    &YANDEX,
    &PROTON,
];

/// One mail provider.
#[derive(Debug, PartialEq, Eq)]
pub struct Profile {
    /// A stable name for logs and tests ("fastmail").
    pub key: &'static str,
    /// What the Account record keeps. `Generic` for a provider the contract does not name yet.
    pub id: ProfileId,
    /// The name people know ("iCloud").
    pub name: &'static str,
    /// The address domains the provider hosts, lowercase.
    pub domains: &'static [&'static str],
    /// The MX host suffixes of custom domains the provider hosts, lowercase.
    pub mx_suffixes: &'static [&'static str],
    /// IMAP. `None` only for [`GENERIC`].
    pub mail: Option<Server>,
    /// SMTP submission. `None` only for [`GENERIC`].
    pub submit: Option<Server>,
    pub login: Login,
    /// The SMTP server saves its own copy in Sent, so Hyperbox must not save a second one.
    pub smtp_saves_sent: bool,
    /// The largest message the provider sends, in MB (10^6 bytes) as sent: files in base64.
    /// `None` when it does not document one: [`DEFAULT_SEND_LIMIT_MB`].
    pub send_limit_mb: Option<u32>,
    /// The secrets that open mail, the one to offer first at the start.
    pub credentials: &'static [CredentialRef],
    pub semantics: MailSemantics,
    /// What the IMAP server lets one account read and send, kept on our side.
    pub imap_limits: ImapLimits,
    pub calendar: Option<Calendar>,
    /// The authserv-id of the Authentication-Results header that the provider's receiving
    /// server writes (RFC 8601), when the provider documents it. `None`: no mail is trusted to
    /// change the calendar; invitations show unverified.
    pub authserv_id: Option<&'static str>,
    pub help: Help,
}

/// A server of a profile. The login name comes from the address ([`Login`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Server {
    pub host: &'static str,
    pub port: u16,
    pub security: Security,
}

/// The login name on the mail servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    /// The whole address.
    Address,
    /// The whole address; when the server refuses it, the name part (iCloud).
    AddressThenLocalPart,
    /// The name part of the address; when the server refuses it, the whole address (Yandex).
    LocalPartThenAddress,
}

/// Where the calendar of an Account on this provider is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calendar {
    pub service: CalendarService,
    /// The secret that opens the calendar.
    pub credential: CredentialRef,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarService {
    /// The Google Calendar API.
    GoogleApi,
    /// Microsoft Graph.
    Graph,
    /// CalDAV, from this URL (RFC 6764 discovery starts here).
    CalDav(&'static str),
}

/// Help pages, for the setup cards and the sign-in errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Help {
    /// Where the person makes an app password, when the provider needs one.
    pub app_password: Option<&'static str>,
    /// The provider's page with its IMAP and SMTP settings (or how to turn IMAP on).
    pub settings: Option<&'static str>,
    /// The provider's plans, when a plan can be without IMAP (docs/adr/0016 D9).
    pub plans: Option<&'static str>,
}

/// How most providers keep mail: folders, Archive is a move, 4 connections, a check each
/// minute.
pub(crate) const FOLDERS: MailSemantics = MailSemantics {
    labels: false,
    archive: ArchiveMode::MoveToArchive,
    max_connections: 4,
    poll: Duration::from_secs(60),
};

/// A provider's IMAP budget for one account. `None` is a limit the provider does not publish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImapLimits {
    /// The bytes of the server's answers.
    pub bytes: Option<Rate>,
    /// The commands the client sends.
    pub commands: Option<Rate>,
}

/// A steady rate and what can go at once after a quiet time. The most in any `t` seconds is
/// `burst + per_second * t`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rate {
    pub per_second: u32,
    pub burst: u32,
}

/// No published IMAP limit.
pub(crate) const NO_LIMITS: ImapLimits = ImapLimits {
    bytes: None,
    commands: None,
};

/// The profile of an Account record. Microsoft's two profiles have the same servers' limits.
/// Several providers share `ProfileId::Generic` (AOL, GMX, web.de, Yandex, Zoho), so the id
/// alone gives [`GENERIC`] for it, never one of theirs: only the account's own servers or
/// address tell which provider it is.
pub fn by_id(id: ProfileId) -> &'static Profile {
    if id == ProfileId::Generic {
        return &GENERIC;
    }
    PROFILES
        .iter()
        .copied()
        .find(|p| p.id == id)
        .unwrap_or(&GENERIC)
}

/// The provider profile of a saved Account: its own id, else the profile whose IMAP server it
/// uses (several providers share `ProfileId::Generic`), else its address's domain.
pub fn of_account(account: &Account) -> &'static Profile {
    if account.profile != ProfileId::Generic {
        return by_id(account.profile);
    }
    match &account.mail.backend {
        MailBackend::Imap(endpoint) => discovery::by_server(&endpoint.host),
        _ => None,
    }
    .unwrap_or_else(|| by_address(&account.address))
}

/// The message size that most providers take, for a provider that documents none.
pub const DEFAULT_SEND_LIMIT_MB: u32 = 25;

/// The largest message, in MB as sent, that an Account can send: its provider's limit. An
/// Account on the generic profile whose SMTP server is a known provider's (Google Workspace
/// set up by hand) gets that provider's limit.
pub fn send_limit_mb(profile: ProfileId, smtp_host: Option<&str>) -> u32 {
    let known = if profile == ProfileId::Generic {
        smtp_host.and_then(|host| {
            PROFILES.iter().copied().find(|p| {
                p.submit
                    .is_some_and(|server| server.host.eq_ignore_ascii_case(host.trim()))
            })
        })
    } else {
        Some(by_id(profile))
    };
    known
        .and_then(|p| p.send_limit_mb)
        .unwrap_or(DEFAULT_SEND_LIMIT_MB)
}

/// The profile of the address's domain, else [`GENERIC`].
pub fn by_address(address: &str) -> &'static Profile {
    match (local_part(address), domain_of(address)) {
        (Some(_), Some(domain)) => by_domain(&domain),
        _ => &GENERIC,
    }
}

/// The profile that hosts this address domain, else [`GENERIC`].
pub fn by_domain(domain: &str) -> &'static Profile {
    let domain = domain.trim_end_matches('.').to_ascii_lowercase();
    PROFILES
        .iter()
        .find(|p| p.domains.contains(&domain.as_str()))
        .copied()
        .unwrap_or(&GENERIC)
}

/// The profile whose servers take mail for this MX host (a custom domain), if one does.
pub fn by_mx(host: &str) -> Option<&'static Profile> {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    PROFILES.iter().copied().find(|p| {
        p.mx_suffixes.iter().any(|suffix| {
            host == *suffix
                || host
                    .strip_suffix(suffix)
                    .is_some_and(|rest| rest.ends_with('.'))
        })
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn each_provider_has_its_sending_limit() {
        let limit = |id| send_limit_mb(id, None);
        assert_eq!(limit(ProfileId::Google), 25);
        assert_eq!(limit(ProfileId::Yahoo), 25);
        assert_eq!(limit(ProfileId::Icloud), 20);
        assert_eq!(limit(ProfileId::Fastmail), 70);
        assert_eq!(limit(ProfileId::Proton), 25);
        // Graph could take 150 MB, but Outlook and Exchange recipients take 35 MB.
        assert_eq!(limit(ProfileId::Microsoft), 35);
        assert_eq!(MICROSOFT_365.send_limit_mb, OUTLOOK.send_limit_mb);
        assert_eq!(limit(ProfileId::Generic), DEFAULT_SEND_LIMIT_MB);
        // A generic account on a known provider's SMTP server: that provider's limit.
        let generic = |host| send_limit_mb(ProfileId::Generic, Some(host));
        assert_eq!(generic("smtp.mail.me.com"), 20);
        assert_eq!(generic("SMTP.fastmail.com "), 70);
        assert_eq!(generic("smtp.gmail.com"), 25);
        assert_eq!(generic("smtp.aol.com"), DEFAULT_SEND_LIMIT_MB);
        assert_eq!(generic("mail.example.com"), DEFAULT_SEND_LIMIT_MB);
    }

    #[test]
    fn unknown_domains_and_bad_addresses_are_generic() {
        for address in [
            "lina@example.com",
            "lina@gmail.com.example.com",
            "lina@notgmail.com",
            "lina@mail.icloud.com",
            "gmail.com",
            "@gmail.com",
            "lina@",
            "",
        ] {
            let p = by_address(address);
            assert_eq!((p.key, p.id), ("generic", ProfileId::Generic), "{address}");
        }
        assert_eq!(by_domain("example.org").key, "generic");
    }

    #[test]
    fn the_domain_picks_the_profile_in_any_case() {
        for (address, key) in [
            ("Lina@GMail.com", "google"),
            ("lina@googlemail.com", "google"),
            ("lina@Outlook.com", "outlook"),
            ("lina@hotmail.co.uk", "outlook"),
            ("lina@fastmail.fm", "fastmail"),
            ("lina@me.com", "icloud"),
            ("lina@ymail.com", "yahoo"),
            ("lina@aol.com", "aol"),
            ("lina@zohomail.com", "zoho"),
            ("lina@gmx.com", "gmx"),
            ("lina@gmx.de", "gmx.net"),
            ("lina@web.de", "web.de"),
            ("lina@yandex.ru", "yandex"),
            ("lina@proton.me", "proton"),
            ("lina@ProtonMail.com", "proton"),
            ("lina@protonmail.ch", "proton"),
            ("lina@pm.me", "proton"),
        ] {
            assert_eq!(by_address(address).key, key, "{address}");
        }
        assert_eq!(by_domain("GMAIL.COM.").key, "google");
    }

    #[test]
    fn mx_hosts_of_custom_domains() {
        for (host, key) in [
            ("in1-smtp.messagingengine.com.", "fastmail"),
            ("example-com.mail.protection.outlook.com", "microsoft365"),
            ("ASPMX.L.GOOGLE.COM", "google"),
            ("mx01.mail.icloud.com", "icloud"),
            ("contoso-com.o-v1.mx.microsoft", "microsoft365"),
            ("mx.yandex.net", "yandex"),
            ("mail.protonmail.ch.", "proton"),
            ("mailsec.protonmail.ch", "proton"),
        ] {
            assert_eq!(by_mx(host).map(|p| p.key), Some(key), "{host}");
        }
        for host in [
            "mx.example.com",
            "notgoogle.com",
            "google.com.example.net",
            "mta5.am0.yahoodns.net",
        ] {
            assert_eq!(by_mx(host).map(|p| p.key), None, "{host}");
        }
    }

    /// A domain or an MX suffix in two profiles would make the pick depend on the list order.
    #[test]
    fn each_domain_and_mx_suffix_has_one_profile() {
        let mut keys = HashSet::new();
        let mut domains = HashSet::new();
        let mut suffixes = HashSet::new();
        for p in PROFILES.iter().copied().chain([&GENERIC]) {
            assert!(keys.insert(p.key), "{}", p.key);
            for d in p.domains {
                assert!(domains.insert(*d), "{d} is in two profiles");
                assert!(is_host(d) && *d == d.to_ascii_lowercase(), "{d}");
            }
            for s in p.mx_suffixes {
                assert!(suffixes.insert(*s), "{s} is in two profiles");
                assert!(is_host(s) && *s == s.to_ascii_lowercase(), "{s}");
            }
        }
    }

    /// Every known provider has servers and help over https, and opens mail with a secret the
    /// contract knows; only the generic profile has nothing.
    #[test]
    fn every_profile_is_complete() {
        for p in PROFILES {
            assert!(p.mail.is_some() && p.submit.is_some(), "{}", p.key);
            assert!(
                !p.domains.is_empty() || !p.mx_suffixes.is_empty(),
                "{}",
                p.key
            );
            assert!(!p.credentials.is_empty(), "{}", p.key);
            assert!(p.semantics.max_connections > 0, "{}", p.key);
            let urls = [p.help.app_password, p.help.settings]
                .into_iter()
                .flatten()
                .chain(p.calendar.as_ref().and_then(|c| match c.service {
                    CalendarService::CalDav(url) => Some(url),
                    _ => None,
                }));
            for url in urls {
                assert!(url.starts_with("https://"), "{}: {url}", p.key);
            }
            for server in [p.mail, p.submit].into_iter().flatten() {
                // Bridge listens on this computer: its address, never a name.
                let host = is_host(server.host) || is_loopback_v4(server.host);
                assert!(host && server.port > 0, "{}", p.key);
            }
        }
        assert!(GENERIC.mail.is_none() && GENERIC.submit.is_none());
        assert_eq!(GENERIC.semantics, FOLDERS);
    }

    fn is_loopback_v4(host: &str) -> bool {
        host.parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback())
    }

    /// Several providers share `ProfileId::Generic`: the id alone names none of them. AOL
    /// came first, and an account on its own domain got AOL's calendar host and help pages.
    #[test]
    fn the_shared_generic_id_names_no_provider() {
        assert_eq!(by_id(ProfileId::Generic), &GENERIC);
        for p in PROFILES.iter().filter(|p| p.id != ProfileId::Generic) {
            assert_eq!(by_id(p.id).id, p.id, "{}", p.key);
        }
    }

    /// Proton is Bridge on this computer only (D9): STARTTLS on loopback, the Bridge password,
    /// no OAuth, no calendar. No other profile has a loopback server.
    #[test]
    fn proton_reads_and_sends_through_bridge_on_this_computer() {
        let servers = [PROTON.mail.unwrap(), PROTON.submit.unwrap()];
        assert_eq!(
            servers.map(|s| (s.host, s.port, s.security)),
            [
                ("127.0.0.1", 1143, Security::StartTls),
                ("127.0.0.1", 1025, Security::StartTls),
            ]
        );
        assert_eq!(PROTON.credentials, &[CredentialRef::Password]);
        assert!(PROTON.calendar.is_none());
        for p in PROFILES.iter().filter(|p| p.key != "proton") {
            for server in [p.mail, p.submit].into_iter().flatten() {
                assert!(!is_loopback_v4(server.host), "{}", p.key);
            }
        }
        assert_ne!(by_id(ProfileId::Generic).key, "proton");
        // The record keeps `Proton` (contract v13c note), so the account finds its profile.
        assert_eq!(by_id(ProfileId::Proton).key, "proton");
        assert_eq!(by_address("lina@pm.me").id, ProfileId::Proton);
    }

    /// The domains that setup sent to the Microsoft sign-in before profiles.
    #[test]
    fn microsoft_domains_are_the_same_as_before_profiles() {
        let before = [
            "outlook.com",
            "hotmail.com",
            "live.com",
            "msn.com",
            "outlook.de",
            "outlook.fr",
            "hotmail.co.uk",
            "hotmail.fr",
            "hotmail.de",
            "hotmail.it",
            "hotmail.es",
            "live.co.uk",
            "live.fr",
        ];
        let now: Vec<_> = PROFILES
            .iter()
            .filter(|p| p.id == ProfileId::Microsoft)
            .flat_map(|p| p.domains.iter().copied())
            .collect();
        assert_eq!(now, before);
        assert_eq!(by_address("lina@Outlook.com").id, ProfileId::Microsoft);
        assert_eq!(
            by_address("lina@outlook.com.example.net").id,
            ProfileId::Generic
        );
    }

    #[test]
    fn microsoft_profiles_sign_in_with_microsoft_only() {
        for p in [&OUTLOOK, &MICROSOFT_365] {
            assert_eq!(p.id, ProfileId::Microsoft);
            assert_eq!(
                p.credentials,
                &[CredentialRef::OAuth {
                    grant: hyperbox_core::contract::model::GrantId::Mail
                }]
            );
            assert_eq!(p.semantics.max_connections, 3);
            assert_eq!(p.semantics.poll, Duration::from_secs(120));
        }
        let microsoft: Vec<_> = PROFILES
            .iter()
            .filter(|p| p.id == ProfileId::Microsoft)
            .map(|p| p.key)
            .collect();
        assert_eq!(microsoft, ["outlook", "microsoft365"]);
        assert_eq!(by_id(ProfileId::Microsoft).imap_limits, OUTLOOK.imap_limits);
    }

    /// Microsoft's 150 MB in any 5 minutes holds for a burst after a quiet time.
    #[test]
    fn microsoft_reads_stay_under_150_mb_in_5_minutes() {
        for p in [&OUTLOOK, &MICROSOFT_365] {
            let bytes = p.imap_limits.bytes.expect("a byte budget");
            let most = u64::from(bytes.burst) + u64::from(bytes.per_second) * 300;
            assert!(most <= 150_000_000, "{}: {most}", p.key);
        }
        for p in PROFILES.iter().filter(|p| p.id != ProfileId::Microsoft) {
            assert_eq!(p.imap_limits, NO_LIMITS, "{}", p.key);
        }
    }
}
