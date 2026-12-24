//! Sets up, updates and removes a mailbox in the person's own Cloudflare account (docs/adr/0031):
//! the Worker of `services/mailbox`, its bucket, the sending and receiving of the domain, and the DNS
//! record that leads a mail app to it. The app then uses it as any other JMAP account. The set-up has
//! three stages, and the app asks the person between them:
//!
//! - [`Cloudflare::sign_in`]: the token, the domains it opens, the permissions it does not have.
//! - [`Cloudflare::plan`]: reads only. What is there, what Hyperbox makes, each DNS record, what is
//!   in the way (`plan.rs`).
//! - [`Cloudflare::set_up`]: makes what the plan shows, and proves the mailbox with a real message
//!   (`setup.rs`). It can stop anywhere, and the next one goes on from there.
//!
//! A mailbox in use has two more ways, each with a plan first and the person's yes between the two:
//!
//! - [`Cloudflare::plan_update`], [`Cloudflare::update`]: the new code, with the way back to the
//!   version before (`update.rs`). [`installed_version`] says without a token if there is one.
//! - [`Cloudflare::plan_removal`], [`Cloudflare::remove`]: the end of the mailbox and its mail
//!   (`removal.rs`, `remove.rs`).
//!
//! [`token_page`] is where the person makes the token. [`Cloudflare::new_password`] is for a
//! mailbox that is complete when nobody has its password any more.
//!
//! The token goes to `api.cloudflare.com` only (`api.rs`) and is never written anywhere. The
//! mailbox answers on `workers.dev`, and gets its own password only (`web.rs`, `hyperbox-jmap`).
//!
//! This crate stores nothing. It waits for Cloudflare (`wait.rs`), but it makes no change a second
//! time in one run, except the last mark of a set-up. Dropping a future stops the run.

mod account;
mod address;
mod api;
mod claim;
mod dns;
mod error;
mod mailbox;
mod marks;
mod permission;
mod plan;
mod removal;
mod remove;
mod setup;
mod update;
mod wait;
mod web;
mod worker;

use std::time::Duration;

use futures_util::future::join_all;
use hyperbox_core::contract::Result;
use hyperbox_jmap::Jmap;
use hyperbox_providers::cloudflare::mailbox_host;
use reqwest::Url;
use serde::Serialize;

pub use account::MailSize;
pub use api::Token;
pub use dns::Record;
pub use permission::{Permission, Row, token_page};
pub use plan::{Blocker, Complete, Part, Plan, Planned, Taken, Warning, What};
pub use removal::{Goes, InTheWay, Kept, LaterMail, PlannedRemoval, Removal, Stays, Why};
pub use remove::{RemovalProgress, RemovalStep};
pub use setup::{Mailbox, Progress, Reason, Step, Stopped};
pub use update::{PlannedUpdate, UpdatePlan, UpdateProgress, UpdateStep, Updated};
pub use worker::built_version;

use crate::address::Address;
use crate::api::Api;
use crate::error::Refusal;
use crate::wait::Pace;
use crate::web::Web;

/// This JMAP session is a mailbox of Hyperbox on Cloudflare, by its URL.
pub fn is_mailbox(session: &str) -> bool {
    mailbox_host(session).is_some()
}

/// The first version of the mailbox with a calendar.
const CALENDAR_SINCE: u32 = 3;

/// The CalDAV calendar home of the mailbox with this JMAP session, which has this version. `None` when
/// that version has no calendar, and for each session that is not one of Hyperbox. The calendar takes
/// the address and the password of the mail.
pub fn calendar_home(session: &str, version: u32) -> Option<String> {
    let host = mailbox_host(session)?;
    (version >= CALENDAR_SINCE).then(|| format!("https://{host}/dav/calendars/"))
}

/// The version of a mailbox, as it says itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Installed {
    /// An update is there when it is older than [`built_version`].
    pub version: u32,
    /// The mailbox opens its mail. Else an update was interrupted, or did not work.
    pub works: bool,
}

/// The version of the mailbox with this JMAP session, without a token. `None` when the mailbox does
/// not answer, or not to this password, and for each session that is not one of Hyperbox, which gets
/// no request.
pub async fn installed_version(session: &str, address: &str, password: &str) -> Option<Installed> {
    let web = Web::new(None).ok()?;
    version_at(&web, session, address, password).await
}

/// [`installed_version`] for a test fake (feature `fake`), as [`Cloudflare::routed`].
#[cfg(feature = "fake")]
pub async fn installed_version_routed(
    origin: &str,
    session: &str,
    address: &str,
    password: &str,
) -> Option<Installed> {
    let web = Web::new(Some(Url::parse(origin).ok()?)).ok()?;
    version_at(&web, session, address, password).await
}

async fn version_at(web: &Web, session: &str, address: &str, password: &str) -> Option<Installed> {
    let host = mailbox_host(session)?;
    let said = web.version(host, (address, password)).await?;
    Some(Installed {
        version: said.version,
        works: said.is_open(),
    })
}

/// The person's Cloudflare account, opened with a token.
pub struct Cloudflare {
    api: Api,
    web: Web,
    pace: Pace,
    /// Where the mail client's requests go instead: a test fake's origin.
    #[cfg(feature = "fake")]
    route: Option<Url>,
}

/// What a token opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SignedIn {
    pub domains: Vec<Domain>,
    /// What the token cannot even read, for the first active domain. A token can open less of
    /// another domain, and a token that only reads looks the same here: the plan and the set-up
    /// say so when they meet it.
    pub missing: Vec<Permission>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Domain {
    pub name: String,
    /// The name of the Cloudflare account that has it.
    pub account: String,
    /// Cloudflare answers for the domain's DNS: only then it can have a mailbox.
    pub active: bool,
}

impl Cloudflare {
    pub fn new(token: Token) -> Result<Self> {
        Self::build(token, None, Duration::from_secs(1))
    }

    /// For a test fake (feature `fake`): every request goes to `origin` over plain HTTP, with the
    /// path that it has on its real host, and a second of waiting takes 20 ms.
    #[cfg(feature = "fake")]
    pub fn routed(token: Token, origin: &str) -> Result<Self> {
        let origin = Url::parse(origin).map_err(|_| {
            hyperbox_core::contract::Error::Invalid("bad fake Cloudflare address".into())
        })?;
        Self::build(token, Some(origin), Duration::from_millis(20))
    }

    fn build(token: Token, route: Option<Url>, second: Duration) -> Result<Self> {
        Ok(Self {
            api: Api::new(token, route.clone())?,
            web: Web::new(route.clone())?,
            pace: Pace { second },
            #[cfg(feature = "fake")]
            route,
        })
    }

    /// The domains that the token opens. `Auth`: Cloudflare does not know the token, or it is off
    /// or too old.
    pub async fn sign_in(&self) -> Result<SignedIn> {
        let zones = match account::zones(&self.api, None).await {
            Ok(zones) => zones,
            Err(refusal) if refusal.denied() => {
                // A token that works, but not for this call.
                return match account::token_works(&self.api).await {
                    Ok(true) => Ok(SignedIn {
                        domains: Vec::new(),
                        missing: vec![Permission::Zone],
                    }),
                    Err(other) if other.error.is_transient() => Err(other.error),
                    _ => Err(refusal.error),
                };
            }
            Err(refusal) => return Err(refusal.error),
        };
        let missing = match zones.iter().find(|z| z.active) {
            Some(zone) => self.missing(zone).await?,
            None => Vec::new(),
        };
        let domains = zones
            .into_iter()
            .map(|z| Domain {
                name: z.name,
                account: z.account_name,
                active: z.active,
            })
            .collect();
        Ok(SignedIn { domains, missing })
    }

    /// The permissions without which a read of `zone` or of its account is refused. One read for
    /// each, all at the same time; the order of [`Permission::ALL`] says which error counts.
    async fn missing(&self, zone: &account::Zone) -> Result<Vec<Permission>> {
        let looks = join_all(Permission::ALL.map(|p| self.look(zone, p))).await;
        let mut missing = Vec::new();
        for (permission, look) in Permission::ALL.into_iter().zip(looks) {
            match look {
                Err(refusal) if refusal.denied() => missing.push(permission),
                Err(refusal) if refusal.error.is_transient() => return Err(refusal.error),
                // Another refusal is for the plan of the domain that the person picks.
                _ => {}
            }
        }
        Ok(missing)
    }

    /// A read of `zone` or of its account that needs `permission`.
    async fn look(
        &self,
        zone: &account::Zone,
        permission: Permission,
    ) -> std::result::Result<(), Refusal> {
        let (api, account) = (&self.api, zone.account.as_str());
        match permission {
            // The domain is here because of it.
            Permission::Zone => Ok(()),
            Permission::Workers => account::workers_dev(api, account).await.map(drop),
            Permission::Storage => account::bucket(api, account, "hyperbox").await.map(drop),
            Permission::Sending => account::sends_to_anybody(api, account).await.map(drop),
            Permission::Dns => account::opens_dns(api, zone).await,
            Permission::ZoneSettings => account::routing(api, zone).await.map(drop),
            Permission::RoutingRules => account::rules(api, zone).await.map(drop),
        }
    }

    /// What a set-up of `address` finds and makes. It changes nothing.
    pub async fn plan(&self, address: &str) -> Result<Planned> {
        plan::plan(&self.api, &self.web, &Address::parse(address)?).await
    }

    /// Makes what `agreed` shows, and nothing else. `progress` hears of each step as it starts.
    ///
    /// The password in the result is nowhere else: check that the keyring is open before this
    /// call, and save the password at once.
    pub async fn set_up(
        &self,
        agreed: &Plan,
        progress: &Progress<'_>,
    ) -> std::result::Result<Mailbox, Stopped> {
        setup::set_up(self, agreed, progress).await
    }

    /// Gives a complete mailbox a new password. Only for a person who asks for it: each computer
    /// with the old password must sign in again.
    pub async fn new_password(&self, mailbox: &Complete) -> std::result::Result<Mailbox, Reason> {
        setup::change_password(self, mailbox).await
    }

    /// What an update of `mailbox` changes. It changes nothing itself. Only with the password
    /// Hyperbox can see that a version works, and only the address in the session gets it.
    pub async fn plan_update(
        &self,
        mailbox: &Mailbox,
    ) -> std::result::Result<PlannedUpdate, Reason> {
        update::plan(self, mailbox).await
    }

    /// Puts the version of this Hyperbox in the mailbox. When it does not work in time, the version
    /// before it runs again ([`Updated::WentBack`]). After a stop or an interruption, plan again.
    pub async fn update(
        &self,
        agreed: &UpdatePlan,
        password: &str,
        progress: &UpdateProgress<'_>,
    ) -> std::result::Result<Updated, Stopped<UpdateStep>> {
        update::update(self, agreed, password, progress).await
    }

    /// What goes with the mailbox of `address`, and what stays. It changes nothing. With the `sign_in`
    /// the plan knows how much mail there is, also for a large mailbox; a mailbox at another address
    /// than the one in the session does not get it.
    pub async fn plan_removal(
        &self,
        address: &str,
        sign_in: Option<&Mailbox>,
    ) -> std::result::Result<PlannedRemoval, Reason> {
        let address = Address::parse(address).map_err(Reason::Failed)?;
        removal::plan(self, &address, sign_in).await
    }

    /// Deletes what `agreed` shows, for good. Only after a clear yes of the person. `dmarc_too` is the
    /// answer to [`Removal::dmarc_choice`]. After a stop or an interruption, plan again: the removal
    /// goes on, until the plan is [`PlannedRemoval::NoMailbox`].
    pub async fn remove(
        &self,
        agreed: &Removal,
        dmarc_too: bool,
        progress: &RemovalProgress<'_>,
    ) -> std::result::Result<(), Stopped<RemovalStep>> {
        remove::remove(self, agreed, dmarc_too, progress).await
    }

    /// The app's client for the mailbox: its password goes to `host` only.
    fn jmap(&self, host: &str, mailbox: &Mailbox) -> Result<Jmap> {
        let sign_in = mailbox::sign_in(&mailbox.address, &mailbox.password);
        #[cfg(feature = "fake")]
        if let Some(route) = &self.route {
            return Jmap::unlimited(sign_in, &mailbox.session, &[host], route.as_str());
        }
        Jmap::new(sign_in, &mailbox.session, &[host])
    }
}
