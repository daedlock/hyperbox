//! The ladder over a fake network: DNS, HTTPS and TCP answers from tables, each after a set
//! delay, under tokio's paused clock.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::Instant;

use super::*;
use crate::{FASTMAIL, GOOGLE, ICLOUD, PROTON, is_host};

const ADDRESS: &str = "lina@example.org";
const OWN: &str = "https://autoconfig.example.org/mail/config-v1.1.xml";
const WELL_KNOWN: &str = "https://example.org/.well-known/autoconfig/mail/config-v1.1.xml";
const ISPDB: &str = "https://autoconfig.thunderbird.net/v1.1/example.org";
const TENANT: &str =
    "https://login.microsoftonline.com/example.org/v2.0/.well-known/openid-configuration";

#[derive(Clone, Default)]
struct Fake(Arc<Inner>);

#[derive(Default)]
struct Inner {
    http: HashMap<String, Vec<u8>>,
    mx: HashMap<String, Vec<String>>,
    srv: HashMap<String, Vec<Srv>>,
    open: HashSet<(String, u16)>,
    /// How long a question takes; 10 ms when not named.
    delay: HashMap<String, Duration>,
    asked: Mutex<Vec<String>>,
    /// Questions dropped before their answer: the ladder cancelled them.
    dropped: AtomicUsize,
}

/// Counts a question as dropped unless it answered.
struct Pending<'a>(&'a AtomicUsize, bool);

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if !self.1 {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
}

impl Fake {
    fn inner(&mut self) -> &mut Inner {
        Arc::get_mut(&mut self.0).expect("set up before the run")
    }
    fn http(mut self, url: &str, body: &str) -> Self {
        self.inner().http.insert(url.into(), body.into());
        self
    }
    fn mx(mut self, domain: &str, hosts: &[&str]) -> Self {
        let hosts = hosts.iter().map(|h| (*h).to_owned()).collect();
        self.inner().mx.insert(domain.into(), hosts);
        self
    }
    fn srv(mut self, name: &str, port: u16, target: &str) -> Self {
        let record = Srv {
            priority: 0,
            weight: 0,
            port,
            target: target.into(),
        };
        self.inner()
            .srv
            .entry(name.into())
            .or_default()
            .push(record);
        self
    }
    fn open(mut self, host: &str, port: u16) -> Self {
        self.inner().open.insert((host.into(), port));
        self
    }
    fn slow(mut self, question: &str, delay: Duration) -> Self {
        self.inner().delay.insert(question.into(), delay);
        self
    }
    fn asked(&self) -> Vec<String> {
        self.0.asked.lock().unwrap().clone()
    }
    fn dropped(&self) -> usize {
        self.0.dropped.load(Ordering::SeqCst)
    }

    async fn answer<T>(&self, question: String, answer: T) -> T {
        self.0.asked.lock().unwrap().push(question.clone());
        let mut pending = Pending(&self.0.dropped, false);
        let delay = self.0.delay.get(&question).copied();
        tokio::time::sleep(delay.unwrap_or(Duration::from_millis(10))).await;
        pending.1 = true;
        answer
    }
}

impl Net for Fake {
    fn get<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Option<Vec<u8>>> {
        Box::pin(self.answer(url.to_owned(), self.0.http.get(url).cloned()))
    }
    fn mx<'a>(&'a self, domain: &'a str) -> BoxFuture<'a, Vec<String>> {
        let hosts = self.0.mx.get(domain).cloned().unwrap_or_default();
        Box::pin(self.answer(format!("MX {domain}"), hosts))
    }
    fn srv<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Vec<Srv>> {
        let records = self.0.srv.get(name).cloned().unwrap_or_default();
        Box::pin(self.answer(format!("SRV {name}"), records))
    }
    fn reachable<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, bool> {
        let open = self.0.open.contains(&(host.to_owned(), port));
        Box::pin(self.answer(format!("TCP {host}:{port}"), open))
    }
}

async fn find(fake: &Fake, address: &str) -> Result<Found, Error> {
    Ladder::new(fake.clone())
        .find(address, &Cancel::new())
        .await
}

fn hosts(found: &Found) -> (&str, &str) {
    (&found.mail[0].value.host, &found.submit[0].value.host)
}

/// A known address domain is found by its profile, and nothing goes on the network.
#[tokio::test(start_paused = true)]
async fn a_known_domain_needs_no_network() {
    let fake = Fake::default();
    let found = find(&fake, "lina@fastmail.fm").await.unwrap();
    assert_eq!(found.profile, Some(&FASTMAIL));
    assert_eq!((found.from, found.verified), (Step::Profile, true));
    assert_eq!(hosts(&found), ("imap.fastmail.com", "smtp.fastmail.com"));
    assert_eq!(found.calendar[0].value, "https://caldav.fastmail.com/");
    assert!(fake.asked().is_empty());

    // iCloud signs in with the address, then the name part, on the same server.
    let icloud = find(&fake, " lina@me.com ").await.unwrap();
    assert_eq!(icloud.profile, Some(&ICLOUD));
    let users: Vec<_> = icloud.mail.iter().map(|c| c.value.user.as_str()).collect();
    assert_eq!(users, ["lina@me.com", "lina"]);
    assert_eq!(find(&fake, "lina@").await, Err(Error::NotAnAddress));
    assert_eq!(by_profile("lina@example.org"), Err(Error::NothingFound));
}

/// A Proton address (and a custom domain on Proton) reads and sends through Bridge on this
/// computer, with the address as the login; nothing goes on the network for a Proton domain.
#[tokio::test(start_paused = true)]
async fn a_proton_address_is_found_on_bridge() {
    let fake = Fake::default();
    for address in ["lina@proton.me", "lina@protonmail.com", "lina@pm.me"] {
        let found = find(&fake, address).await.unwrap();
        assert_eq!(found.profile, Some(&PROTON), "{address}");
        assert_eq!((found.from, found.verified), (Step::Profile, true));
        assert_eq!(hosts(&found), ("127.0.0.1", "127.0.0.1"));
        let ports = (found.mail[0].value.port, found.submit[0].value.port);
        assert_eq!(ports, (1143, 1025));
        assert_eq!(found.mail[0].value.user, address);
        assert_eq!(found.auth, [CredentialRef::Password]);
        assert!(found.calendar.is_empty());
    }
    assert!(fake.asked().is_empty());

    let fake = Fake::default().mx("example.org", &["mail.protonmail.ch."]);
    let found = find(&fake, ADDRESS).await.unwrap();
    assert_eq!(found.profile, Some(&PROTON));
    assert_eq!(found.from, Step::MxProfile);
    assert_eq!(hosts(&found), ("127.0.0.1", "127.0.0.1"));
}

#[tokio::test(start_paused = true)]
async fn a_fastmail_custom_domain_is_found_by_mx() {
    let fake = Fake::default().mx("example.org", &["in1-smtp.messagingengine.com."]);
    let found = find(&fake, ADDRESS).await.unwrap();
    assert_eq!(found.profile, Some(&FASTMAIL));
    assert_eq!((found.from, found.verified), (Step::MxProfile, false));
    assert_eq!(hosts(&found), ("imap.fastmail.com", "smtp.fastmail.com"));
    assert_eq!(found.mail[0].value.user, ADDRESS);
    assert!(!found.mail[0].verified);
    assert_eq!(found.auth, FASTMAIL.credentials);
}

#[tokio::test(start_paused = true)]
async fn an_m365_custom_domain_is_found_by_mx() {
    let fake = Fake::default().mx("example.org", &["example-org.mail.protection.outlook.com"]);
    let found = find(&fake, ADDRESS).await.unwrap();
    assert_eq!(found.profile, Some(&MICROSOFT_365));
    assert_eq!((found.from, found.verified), (Step::MxProfile, false));
    assert_eq!(
        hosts(&found),
        ("outlook.office365.com", "smtp.office365.com")
    );
}

/// The MX is a mail filter: the tenant lookup finds Microsoft 365, after the MX's ISPDB entry
/// failed.
#[tokio::test(start_paused = true)]
async fn an_m365_domain_behind_proofpoint_is_found_by_the_tenant() {
    let fake = Fake::default()
        .mx(
            "example.org",
            &["mx0a-0012.pphosted.com.", "mx0b-0012.pphosted.com."],
        )
        .http(TENANT, tenant::TENANT);
    let found = find(&fake, ADDRESS).await.unwrap();
    assert_eq!(found.profile, Some(&MICROSOFT_365));
    assert_eq!((found.from, found.verified), (Step::MicrosoftTenant, false));
    let asked = fake.asked();
    assert!(
        asked
            .iter()
            .any(|q| q == "https://autoconfig.thunderbird.net/v1.1/pphosted.com")
    );
    assert_eq!(asked.iter().filter(|q| q.starts_with("MX ")).count(), 1);

    // Not a tenant: no Microsoft.
    let other = Fake::default()
        .mx("example.org", &["mx0a-0012.pphosted.com."])
        .http(TENANT, r#"{"error":"invalid_tenant"}"#);
    assert_eq!(find(&other, ADDRESS).await, Err(Error::NothingFound));
}

#[tokio::test(start_paused = true)]
async fn an_srv_target_on_another_site_is_unverified() {
    let fake = Fake::default()
        .srv("_imaps._tcp.example.org", 993, "imap.fastmail.com.")
        .srv("_submission._tcp.example.org", 587, "mail.example.org.");
    let found = find(&fake, ADDRESS).await.unwrap();
    assert_eq!((found.from, found.verified), (Step::Srv, false));
    assert_eq!(hosts(&found), ("imap.fastmail.com", "mail.example.org"));
    assert!(!found.mail[0].verified);
    assert!(found.submit[0].verified);
    assert_eq!(found.profile, Some(&FASTMAIL));
    // The address, then the name part.
    let users: Vec<_> = found.mail.iter().map(|c| c.value.user.as_str()).collect();
    assert_eq!(users, [ADDRESS, "lina"]);

    let own = Fake::default()
        .srv("_imaps._tcp.example.org", 993, "imap.example.org.")
        .srv("_submissions._tcp.example.org", 465, "example.org.");
    let found = find(&own, ADDRESS).await.unwrap();
    assert_eq!((found.from, found.verified), (Step::Srv, true));
    assert_eq!(found.profile, None);
}

/// The best step wins as soon as it answers, and the steps still running are dropped.
#[tokio::test(start_paused = true)]
async fn the_winner_cancels_the_rest() {
    let slow = Duration::from_secs(60);
    let fake = Fake::default()
        .http(OWN, autoconfig::FILE)
        .slow("MX example.org", slow)
        .slow(TENANT, slow)
        .slow("SRV _imaps._tcp.example.org", slow)
        .slow("TCP imap.example.org:993", slow);
    let started = Instant::now();
    let found = find(&fake, ADDRESS).await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!((found.from, found.verified), (Step::DomainAutoconfig, true));
    assert_eq!(hosts(&found), ("imap.example.com", "smtp.example.com"));
    assert!(fake.dropped() >= 4, "{} dropped", fake.dropped());
}

/// A lower step that answers first waits for the better steps to fail.
#[tokio::test(start_paused = true)]
async fn a_better_step_wins_even_when_it_answers_later() {
    let fake = Fake::default()
        .http(WELL_KNOWN, &autoconfig::FILE.replace("IMAP.Example", "own"))
        .slow(WELL_KNOWN, Duration::from_millis(900))
        .http(ISPDB, &autoconfig::FILE.replace("IMAP.Example", "list"));
    let found = find(&fake, ADDRESS).await.unwrap();
    assert_eq!(found.from, Step::WellKnownAutoconfig);
    assert_eq!(found.mail[0].value.host, "own.com");

    let failing = Fake::default()
        .slow(WELL_KNOWN, Duration::from_millis(900))
        .http(ISPDB, &autoconfig::FILE.replace("IMAP.Example", "list"));
    let started = Instant::now();
    let found = find(&failing, ADDRESS).await.unwrap();
    assert_eq!(found.from, Step::Ispdb);
    assert!(started.elapsed() >= Duration::from_millis(900));
}

/// At the time limit the best answer so far wins; with none, the person enters the settings.
#[tokio::test(start_paused = true)]
async fn the_time_limit_takes_the_best_answer_so_far() {
    let stuck = Duration::from_secs(30);
    let fake = Fake::default()
        .slow(OWN, stuck)
        .srv("_imaps._tcp.example.org", 993, "imap.example.org.")
        .srv("_submissions._tcp.example.org", 465, "smtp.example.org.");
    let started = Instant::now();
    let found = find(&fake, ADDRESS).await.unwrap();
    assert_eq!(found.from, Step::Srv);
    assert_eq!(started.elapsed(), TIME_LIMIT);

    let nothing = Fake::default().slow(OWN, stuck);
    assert_eq!(find(&nothing, ADDRESS).await, Err(Error::NothingFound));
}

#[tokio::test(start_paused = true)]
async fn cancel_ends_the_run() {
    let fake = Fake::default().slow(OWN, Duration::from_secs(30));
    let ladder = Ladder::new(fake.clone());
    let cancel = Cancel::new();
    let run = ladder.find(ADDRESS, &cancel);
    let stop = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        cancel.cancel();
    };
    let (found, ()) = tokio::join!(run, stop);
    assert_eq!(found, Err(Error::Cancelled));
    assert!(fake.dropped() > 0);
}

/// A domain whose OAuth-only autoconfig names Microsoft's server gets the Microsoft profile.
#[tokio::test(start_paused = true)]
async fn an_oauth_only_entry_is_kept_and_names_its_provider() {
    let file = autoconfig::FILE
        .replace("IMAP.Example.com", "outlook.office365.com")
        .replace("password-cleartext", "OAuth2")
        .replace(
            "</outgoingServer>",
            "<authentication>OAuth2</authentication></outgoingServer>",
        );
    let fake = Fake::default().http(ISPDB, &file);
    let found = find(&fake, ADDRESS).await.unwrap();
    assert_eq!(found.from, Step::Ispdb);
    assert_eq!(
        found.auth,
        [CredentialRef::OAuth {
            grant: hyperbox_core::contract::model::GrantId::Mail
        }]
    );
    assert_eq!(found.profile.map(|p| p.id), Some(MICROSOFT_365.id));
}

#[tokio::test(start_paused = true)]
async fn the_probe_finds_open_conventional_hosts() {
    let fake = Fake::default()
        .open("mail.example.org", 993)
        .open("smtp.example.org", 587);
    let found = find(&fake, ADDRESS).await.unwrap();
    assert_eq!((found.from, found.verified), (Step::Probe, false));
    assert_eq!(hosts(&found), ("mail.example.org", "smtp.example.org"));
    assert_eq!(found.submit[0].value.security, Security::StartTls);
    // Only one side open: nothing.
    let half = Fake::default().open("imap.example.org", 993);
    assert_eq!(find(&half, ADDRESS).await, Err(Error::NothingFound));
}

/// A Google Workspace domain is found by MX before the tenant lookup, even if the domain is
/// also a tenant.
#[tokio::test(start_paused = true)]
async fn mx_ranks_above_the_tenant() {
    let fake = Fake::default()
        .mx("example.org", &["aspmx.l.google.com."])
        .http(TENANT, tenant::TENANT);
    let found = find(&fake, ADDRESS).await.unwrap();
    assert_eq!(
        (found.profile, found.from),
        (Some(&GOOGLE), Step::MxProfile)
    );
}

/// DNS answers and HTTPS bodies are untrusted: garbage never panics, and every host found is a
/// valid host name.
#[tokio::test(start_paused = true)]
async fn survives_garbage_answers() {
    let inputs =
        crate::address::fuzz_inputs(b"<>/=\"' &;%.-_:@aimapsmtp019{}[],SSLSTARTTLS\xc3\xa9", 400);
    for (i, input) in inputs.iter().enumerate() {
        let text = String::from_utf8_lossy(input).into_owned();
        let port = u16::from_le_bytes([input.first().copied().unwrap_or(0), i as u8]);
        let fake = Fake::default()
            .http(OWN, &text)
            .http(ISPDB, &format!("<clientConfig>{text}"))
            .http(TENANT, &text)
            .mx("example.org", &[&text, "mx.example.org"])
            .srv("_imaps._tcp.example.org", port, &text)
            .srv(
                "_submission._tcp.example.org",
                port,
                &format!("{text}.example.org"),
            );
        if let Ok(found) = find(&fake, ADDRESS).await {
            for endpoint in found.mail.iter().chain(&found.submit) {
                assert!(is_host(&endpoint.value.host), "{:?}", endpoint.value.host);
                assert!(endpoint.value.port > 0);
            }
        }
        let _ = site(&text);
        let _ = tenant::is_tenant(input);
    }
}
