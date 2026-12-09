//! The discovery ladder (docs/adr/0016 D8): the mail, submission and calendar settings of an
//! address, from the best source that answers.
//!
//! The steps run at the same time and are ranked ([`Step`] order, as Thunderbird's
//! `parallelAutoDiscovery`): a step's answer wins when every step above it has failed, and the
//! winner cancels the rest. A known address domain wins at once and nothing goes on the
//! network. The address and the password never leave the device: only the domain goes into
//! DNS questions and URLs, and the password goes to a server only in the sign-in check, after
//! the person confirms an unverified one ([`Found::verified`]).
//!
//! All network goes through [`Net`]: [`SystemNet`] (the system resolver, `hyperbox-net`'s
//! rustls client, TCP) in the app, a fake in tests.

mod autoconfig;
mod net;
mod site;
mod srv;
mod tenant;

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use hyperbox_core::contract::model::{CredentialRef, Endpoint, Security};
use tokio::sync::OnceCell;

use crate::{Login, MICROSOFT_365, PROFILES, Profile, by_domain, by_mx, domain_of, local_part};

pub use net::{Net, Srv, SystemNet};
pub use site::{same_site, site};
/// Cancels a running [`Discovery::find`] (Back while it runs).
pub use tokio_util::sync::CancellationToken as Cancel;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The spec's limit for "Looking for settings" (journey spec `first-run-imap.md`, F3): after
/// it, the best answer so far wins, else the person enters the settings.
pub const TIME_LIMIT: Duration = Duration::from_secs(2);

/// Finds the settings of an address.
pub trait Discovery: Send + Sync {
    fn find<'a>(
        &'a self,
        address: &'a str,
        cancel: &'a Cancel,
    ) -> BoxFuture<'a, Result<Found, Error>>;
}

/// The settings found for one address: mail, submission and calendar together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The provider, when a step knows it (by domain, MX, tenant or server host).
    pub profile: Option<&'static Profile>,
    /// IMAP servers and login names, the best first. A second login on the same server is the
    /// one to try when the server refuses the first (iCloud: the address after the name part).
    pub mail: Vec<Candidate<Endpoint>>,
    /// SMTP submission servers, the best first.
    pub submit: Vec<Candidate<Endpoint>>,
    /// CalDAV URLs where RFC 6764 discovery starts.
    pub calendar: Vec<Candidate<String>>,
    /// The secrets that can open mail, the one to offer first at the start. OAuth-only
    /// autoconfig entries are kept: they give only `OAuth`.
    pub auth: Vec<CredentialRef>,
    /// The step that found it.
    pub from: Step,
    /// The first mail and submission servers are verified, so the password can go to them
    /// without a question. False for an answer from DNS (MX, tenant, SRV off the site, probe).
    pub verified: bool,
}

/// A value found, and whether the domain's owner vouches for it over HTTPS (or Hyperbox knows
/// it). An unverified one needs the person's yes before a password goes to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate<T> {
    pub value: T,
    pub verified: bool,
}

/// The rungs of the ladder, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Step {
    /// A profile hosts the address domain.
    Profile,
    /// `https://autoconfig.<domain>/mail/config-v1.1.xml`.
    DomainAutoconfig,
    /// `https://<domain>/.well-known/autoconfig/mail/config-v1.1.xml`.
    WellKnownAutoconfig,
    /// Thunderbird's provider database.
    Ispdb,
    /// A profile takes mail for the domain's MX host (a custom domain).
    MxProfile,
    /// Thunderbird's provider database for the MX host's site.
    MxIspdb,
    /// The domain is a Microsoft Entra tenant (its MX is a mail filter such as Proofpoint).
    MicrosoftTenant,
    /// RFC 6186 SRV records.
    Srv,
    /// `imap.`/`mail.`/`smtp.` hosts of the domain that take a connection.
    Probe,
}

impl Step {
    /// Every step, in rank order.
    pub const ALL: [Step; 9] = [
        Step::Profile,
        Step::DomainAutoconfig,
        Step::WellKnownAutoconfig,
        Step::Ispdb,
        Step::MxProfile,
        Step::MxIspdb,
        Step::MicrosoftTenant,
        Step::Srv,
        Step::Probe,
    ];
}

/// Why nothing was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The text is not a mail address.
    NotAnAddress,
    /// No step answered in [`TIME_LIMIT`]: the person enters the settings.
    NothingFound,
    /// The caller cancelled.
    Cancelled,
}

/// The settings of an address whose domain a profile hosts, with no network. The demo and the
/// first rung of [`Ladder`] use it.
pub fn by_profile(address: &str) -> Result<Found, Error> {
    let domain = domain_of(address).ok_or(Error::NotAnAddress)?;
    local_part(address).ok_or(Error::NotAnAddress)?;
    let profile = by_domain(&domain);
    from_profile(profile, address, Step::Profile, true).ok_or(Error::NothingFound)
}

/// The settings of a profile for an address on any domain, with no network: a provider that
/// another mail app on this computer names for the address (docs/adr/0027).
pub fn with_profile(profile: &'static Profile, address: &str) -> Result<Found, Error> {
    domain_of(address).ok_or(Error::NotAnAddress)?;
    local_part(address).ok_or(Error::NotAnAddress)?;
    from_profile(profile, address, Step::Profile, true).ok_or(Error::NothingFound)
}

/// The ranked parallel ladder over a [`Net`].
pub struct Ladder<N> {
    net: N,
}

impl Ladder<SystemNet> {
    /// The ladder on the real network. `None` when the system resolver or the HTTP client
    /// cannot start.
    pub fn system() -> Option<Self> {
        SystemNet::new().map(Ladder::new)
    }
}

impl<N: Net> Ladder<N> {
    pub fn new(net: N) -> Self {
        Self { net }
    }

    async fn run(&self, address: &str, cancel: &Cancel) -> Result<Found, Error> {
        let address = address.trim();
        let found = by_profile(address);
        if !matches!(found, Err(Error::NothingFound)) {
            return found;
        }
        let domain = domain_of(address).ok_or(Error::NotAnAddress)?;
        let run = Run {
            net: &self.net,
            address,
            domain: &domain,
            mx: OnceCell::new(),
        };
        let mut pending: FuturesUnordered<_> = Step::ALL[1..]
            .iter()
            .map(|&step| {
                let run = &run;
                async move { (step, run.step(step).await) }
            })
            .collect();
        let mut done: Vec<(Step, Option<Found>)> = vec![(Step::Profile, None)];
        let deadline = tokio::time::sleep(TIME_LIMIT);
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(Error::Cancelled),
                next = pending.next() => match next {
                    Some(answer) => {
                        done.push(answer);
                        if let Some(found) = winner(&mut done) {
                            // Dropping `pending` cancels the steps still running.
                            return Ok(found);
                        }
                    }
                    None => break,
                },
                () = &mut deadline => break,
            }
        }
        // Out of time (or every step answered): the best answer so far.
        done.sort_by_key(|(step, _)| *step);
        done.into_iter()
            .find_map(|(_, found)| found)
            .ok_or(Error::NothingFound)
    }
}

impl<N: Net> Discovery for Ladder<N> {
    fn find<'a>(
        &'a self,
        address: &'a str,
        cancel: &'a Cancel,
    ) -> BoxFuture<'a, Result<Found, Error>> {
        Box::pin(self.run(address, cancel))
    }
}

/// The answer of the best step, once every step above it has failed.
fn winner(done: &mut [(Step, Option<Found>)]) -> Option<Found> {
    for step in Step::ALL {
        match done.iter_mut().find(|(s, _)| *s == step) {
            Some((_, found @ Some(_))) => return found.take(),
            Some((_, None)) => continue,
            None => return None,
        }
    }
    None
}

/// One run of the ladder for one address.
struct Run<'a, N> {
    net: &'a N,
    address: &'a str,
    domain: &'a str,
    /// The MX hosts, asked once for both MX steps.
    mx: OnceCell<Vec<String>>,
}

impl<N: Net> Run<'_, N> {
    async fn step(&self, step: Step) -> Option<Found> {
        let domain = self.domain;
        match step {
            Step::Profile => None,
            Step::DomainAutoconfig => {
                self.autoconfig(
                    step,
                    &format!("https://autoconfig.{domain}/mail/config-v1.1.xml"),
                    true,
                )
                .await
            }
            Step::WellKnownAutoconfig => {
                self.autoconfig(
                    step,
                    &format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
                    true,
                )
                .await
            }
            Step::Ispdb => self.autoconfig(step, &ispdb(domain), true).await,
            Step::MxProfile => {
                let profile = self.mx().await.first().and_then(|host| by_mx(host))?;
                from_profile(profile, self.address, step, false)
            }
            Step::MxIspdb => {
                let base = self.mx().await.first().and_then(|host| site(host))?;
                // The same site as the address: the Ispdb step asks for it already.
                if site(domain).as_deref() == Some(base.as_str()) {
                    return None;
                }
                self.autoconfig(step, &ispdb(&base), false).await
            }
            Step::MicrosoftTenant => {
                let url = format!(
                    "https://login.microsoftonline.com/{domain}/v2.0/.well-known/openid-configuration"
                );
                let body = self.net.get(&url).await?;
                tenant::is_tenant(&body).then_some(())?;
                // The sign-in check verifies the tenant.
                from_profile(&MICROSOFT_365, self.address, step, false)
            }
            Step::Srv => srv::find(self.net, self.address, domain).await,
            Step::Probe => self.probe().await,
        }
    }

    async fn mx(&self) -> &[String] {
        self.mx.get_or_init(|| self.net.mx(self.domain)).await
    }

    async fn autoconfig(&self, step: Step, url: &str, verified: bool) -> Option<Found> {
        let body = self.net.get(url).await?;
        let found = autoconfig::parse(&String::from_utf8(body).ok()?, self.address)?;
        let candidate = |value| Candidate { value, verified };
        Some(Found {
            profile: by_server(&found.mail.host),
            mail: vec![candidate(found.mail)],
            submit: vec![candidate(found.submit)],
            calendar: Vec::new(),
            auth: found.auth,
            from: step,
            verified,
        })
    }

    /// The conventional hosts of the domain that take a TCP connection. Nothing says they are
    /// the domain's mail servers: unverified.
    async fn probe(&self) -> Option<Found> {
        let domain = self.domain;
        let open = |names: [(&'static str, u16, Security); 4]| {
            futures_util::future::join_all(names.map(|(name, port, security)| async move {
                let host = format!("{name}.{domain}");
                let open = crate::is_host(&host) && self.net.reachable(&host, port).await;
                open.then_some((host, port, security))
            }))
        };
        let (mail, submit) = tokio::join!(
            open([
                ("imap", 993, Security::Tls),
                ("mail", 993, Security::Tls),
                ("imap", 143, Security::StartTls),
                ("mail", 143, Security::StartTls),
            ]),
            open([
                ("smtp", 465, Security::Tls),
                ("mail", 465, Security::Tls),
                ("smtp", 587, Security::StartTls),
                ("mail", 587, Security::StartTls),
            ]),
        );
        let (mail, submit) = (
            self.logins(mail.into_iter().flatten().next()?),
            self.logins(submit.into_iter().flatten().next()?),
        );
        Some(Found {
            profile: None,
            mail,
            submit,
            calendar: Vec::new(),
            auth: vec![CredentialRef::Password],
            from: Step::Probe,
            verified: false,
        })
    }

    /// A server with the address as the login, then the name part.
    fn logins(&self, (host, port, security): (String, u16, Security)) -> Vec<Candidate<Endpoint>> {
        address_then_local(self.address, &host, port, security, false)
    }
}

fn ispdb(domain: &str) -> String {
    format!("https://autoconfig.thunderbird.net/v1.1/{domain}")
}

/// The profile whose IMAP server this is (an autoconfig file for a hosted domain, or the server
/// that another mail app on this computer uses).
pub fn by_server(host: &str) -> Option<&'static Profile> {
    PROFILES
        .iter()
        .copied()
        .find(|p| p.mail.is_some_and(|s| s.host.eq_ignore_ascii_case(host)))
}

/// One server, with the address as the login and then the name part.
fn address_then_local(
    address: &str,
    host: &str,
    port: u16,
    security: Security,
    verified: bool,
) -> Vec<Candidate<Endpoint>> {
    let endpoint = |user: &str| Candidate {
        value: Endpoint {
            host: host.to_owned(),
            port,
            security,
            user: user.to_owned(),
        },
        verified,
    };
    [Some(address), local_part(address)]
        .into_iter()
        .flatten()
        .map(endpoint)
        .collect()
}

/// The settings of a profile for this address; `None` for a profile without servers.
fn from_profile(
    profile: &'static Profile,
    address: &str,
    from: Step,
    verified: bool,
) -> Option<Found> {
    let address = address.trim();
    let users = match profile.login {
        Login::Address => vec![address],
        Login::AddressThenLocalPart => vec![address, local_part(address)?],
        Login::LocalPartThenAddress => vec![local_part(address)?, address],
    };
    let endpoints = |server: crate::Server| -> Vec<Candidate<Endpoint>> {
        users
            .iter()
            .map(|user| Candidate {
                value: Endpoint {
                    host: server.host.to_owned(),
                    port: server.port,
                    security: server.security,
                    user: (*user).to_owned(),
                },
                verified,
            })
            .collect()
    };
    let calendar = profile
        .calendar
        .as_ref()
        .and_then(|c| match c.service {
            crate::CalendarService::CalDav(url) => Some(Candidate {
                value: url.to_owned(),
                verified,
            }),
            _ => None,
        })
        .into_iter()
        .collect();
    Some(Found {
        profile: Some(profile),
        mail: endpoints(profile.mail?),
        submit: endpoints(profile.submit?),
        calendar,
        auth: profile.credentials.to_vec(),
        from,
        verified,
    })
}

#[cfg(test)]
mod tests;
