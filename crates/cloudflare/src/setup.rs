//! The set-up: makes what the plan shows, step by step, and stops at the first thing that is not
//! as the plan says.
//!
//! - **Safe to run again.** Nothing is kept on this computer. Each step looks first and makes only
//!   what is not there, so a new plan and a new set-up go on after any interruption, also on
//!   another computer. An answer that was lost is not guessed: the set-up stops, and the next look
//!   shows what Cloudflare did.
//! - **The Worker comes first, without code**: it has the name and the marks (`marks.rs`), so
//!   everything that comes later has an owner. Then the bucket, and then the code.
//! - **Receiving opens last.** Mail that comes to a Worker that does not work is lost for its
//!   sender, so the rule comes after the Worker answered. The record that leads a mail app to the
//!   mailbox comes after the rule.
//! - **One set-up at a time.** Each writes its own random word in the marks when it starts, and
//!   looks for it before it changes the password, the domain or the rules. So a set-up that
//!   another one overtook stops. Cloudflare has no call that changes a mark only if it is still
//!   the same. So the two that decide who has the mailbox (the start on a mailbox that has a
//!   password, and "complete") write, wait until each older call is there, and look again. A
//!   password that Hyperbox gives to a person then opens the mailbox.
//! - **Nothing is deleted** but the test message, and nothing that Hyperbox did not make is changed.

use std::fmt;

use hyperbox_core::contract::Error;
use serde::Serialize;

use crate::Cloudflare;
use crate::account::{self, Bucket, Zone};
use crate::address::{Address, new_password};
use crate::claim::Claim;
use crate::dns::{self, Dns};
use crate::error::{BUCKET_TAKEN, Refusal};
use crate::mailbox;
use crate::marks::{Added, Dmarc, Marks, State};
use crate::permission::Permission;
use crate::plan::{self, Complete, Found, Plan, Planned, What};
use crate::worker;

/// A deleted bucket's name is free again after 60 seconds.
const BUCKET_FREE_WITHIN: u32 = 90;
/// A new address answers after some seconds, and by Cloudflare's word after up to two minutes.
pub(crate) const ANSWERS_WITHIN: u32 = 300;
/// To write that the mailbox is complete. The password is still only here.
const MARKED_WITHIN: u32 = 30;
/// A call of another set-up that was on its way is there by then.
pub(crate) const SETTLES_WITHIN: u32 = 5;

/// A step of a set-up, in the order of [`Step::ALL`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// The account is still as the plan says.
    Check,
    /// The name of the mailbox and its bucket.
    Storage,
    /// The code of the Worker, and its address.
    Worker,
    /// The Worker answers at its address: seconds, or minutes for a new one.
    Answer,
    /// Email Sending for the domain.
    Sending,
    /// Email Routing for the domain.
    Receiving,
    /// The rule for the address.
    Rule,
    /// The DNS record with which a mail app finds the mailbox.
    Discovery,
    /// A message from the mailbox to itself: up to some minutes for a new sending domain.
    Test,
    /// The mailbox is marked as complete.
    Finish,
}

impl Step {
    pub const ALL: [Step; 10] = [
        Step::Check,
        Step::Storage,
        Step::Worker,
        Step::Answer,
        Step::Sending,
        Step::Receiving,
        Step::Rule,
        Step::Discovery,
        Step::Test,
        Step::Finish,
    ];
}

/// Why a set-up stopped. A new plan and a new set-up go on from there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// The account is not as the plan says (any more). Hyperbox made no change that the plan did
    /// not show: make a new plan and ask the person again.
    Changed,
    /// The token does not have this permission, or only to read.
    Permission(Permission),
    /// Cloudflare took each change, but the mailbox does not work yet. It can need more time.
    /// `last` is why the last try did not work, when there is an error for it.
    NotReady { last: Option<Error> },
    /// The kind says what to do, as for each other call: `Offline` and `Server` can work later.
    Failed(Error),
}

/// Where a set-up, an update or a removal stopped, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped<S = Step> {
    pub step: S,
    pub reason: Reason,
}

/// The sign-in to a mailbox that works. The password is nowhere else.
#[derive(Clone, PartialEq, Eq)]
pub struct Mailbox {
    /// Also the user name.
    pub address: String,
    /// The URL of the JMAP session.
    pub session: String,
    pub password: String,
    /// What the mailbox said last, when somebody asked: an unfinished mailbox keeps its older code.
    pub version: Option<u32>,
}

/// Without the password.
impl fmt::Debug for Mailbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mailbox")
            .field("address", &self.address)
            .field("session", &self.session)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

/// The caller hears of each step as it starts.
pub type Progress<'a> = dyn Fn(Step) + Send + Sync + 'a;

pub(crate) type Done<T> = Result<T, Reason>;

pub(crate) fn blocked() -> Reason {
    Reason::Failed(Error::Invalid(
        "This plan has a blocker. Make a new plan.".into(),
    ))
}

/// A refused call that needs `permission`.
pub(crate) fn needs(permission: Permission) -> impl Fn(Refusal) -> Reason {
    move |refusal| {
        if refusal.denied() {
            Reason::Permission(permission)
        } else {
            Reason::Failed(refusal.error)
        }
    }
}

pub(crate) async fn set_up(
    cloudflare: &Cloudflare,
    agreed: &Plan,
    progress: &Progress<'_>,
) -> Result<Mailbox, Stopped> {
    let start = |step: Step| {
        progress(step);
        move |reason| Stopped { step, reason }
    };

    let at = start(Step::Check);
    let run = Run {
        cloudflare,
        agreed,
        zone: &agreed.own.zone,
        name: &agreed.own.name,
        claim: Claim::new(
            &cloudflare.api,
            &agreed.own.zone,
            &agreed.own.name,
            &agreed.address,
        )
        .map_err(at)?,
    };
    run.check().await.map_err(at)?;

    let at = start(Step::Storage);
    run.claim().await.map_err(at)?;
    run.bucket().await.map_err(at)?;

    let at = start(Step::Worker);
    let workers_dev = run.workers_dev().await.map_err(at)?;
    let password = new_password().map_err(|e| at(Reason::Failed(e)))?;
    run.deploy(&password).await.map_err(at)?;

    let host = plan::host(run.name, &workers_dev);
    let mut mailbox = Mailbox {
        address: agreed.address.clone(),
        session: plan::session(&host),
        password,
        version: None,
    };
    let at = start(Step::Answer);
    let version = answers(cloudflare, &host, &mailbox).await.map_err(at)?;
    mailbox.version = Some(version);

    let at = start(Step::Sending);
    run.sending().await.map_err(at)?;
    let at = start(Step::Receiving);
    run.receiving().await.map_err(at)?;
    let at = start(Step::Rule);
    run.rule().await.map_err(at)?;
    let at = start(Step::Discovery);
    run.discovery(&host).await.map_err(at)?;

    let at = start(Step::Test);
    let jmap = cloudflare
        .jmap(&host, &mailbox)
        .map_err(|e| at(Reason::Failed(e)))?;
    mailbox::proves_itself(&jmap, &mailbox.address, cloudflare.pace)
        .await
        .map_err(|last| at(Reason::NotReady { last }))?;

    let at = start(Step::Finish);
    run.finish().await.map_err(at)?;
    Ok(mailbox)
}

/// Another password for a mailbox that is complete. Each computer with the old one must sign in
/// again.
pub(crate) async fn change_password(
    cloudflare: &Cloudflare,
    complete: &Complete,
) -> Result<Mailbox, Reason> {
    let api = &cloudflare.api;
    let address = Address::parse(&complete.address).map_err(Reason::Failed)?;
    // The mailbox must still be there, and complete.
    let planned = plan::plan(api, &cloudflare.web, &address)
        .await
        .map_err(Reason::Failed)?;
    if planned != Planned::Complete(complete.clone()) {
        return Err(Reason::Changed);
    }
    let password = new_password().map_err(Reason::Failed)?;
    let refused = needs(Permission::Workers);
    let worker = account::worker(api, &complete.account, &address.name())
        .await
        .map_err(&refused)?
        .ok_or(Reason::Changed)?;
    account::set_password(api, &complete.account, &worker, &password)
        .await
        .map_err(refused)?;
    let mut mailbox = Mailbox {
        address: address.full,
        session: complete.session.clone(),
        password,
        version: None,
    };
    mailbox.version = Some(answers(cloudflare, &complete.host, &mailbox).await?);
    Ok(mailbox)
}

/// Waits until the Worker answers and takes the new password, and gives its version. The Worker with the
/// password before it can answer for some seconds more.
async fn answers(cloudflare: &Cloudflare, host: &str, mailbox: &Mailbox) -> Done<u32> {
    let web = &cloudflare.web;
    let mut wait = cloudflare.pace.wait(ANSWERS_WITHIN);
    let sign_in = (mailbox.address.as_str(), mailbox.password.as_str());
    loop {
        if let Some(said) = web.version(host, sign_in).await {
            return Ok(said.version);
        }
        if !wait.again().await {
            return Err(Reason::NotReady { last: None });
        }
    }
}

/// One set-up. Every change is behind a look at the state that it changes.
struct Run<'a> {
    cloudflare: &'a Cloudflare,
    agreed: &'a Plan,
    zone: &'a Zone,
    name: &'a str,
    claim: Claim<'a>,
}

impl Run<'_> {
    async fn check(&self) -> Done<()> {
        if !self.agreed.blockers.is_empty() {
            return Err(blocked());
        }
        let address = Address::parse(&self.agreed.address).map_err(Reason::Failed)?;
        let Cloudflare { api, web, .. } = self.cloudflare;
        match plan::plan(api, web, &address).await {
            Ok(Planned::SetUp(now)) if *now == *self.agreed => Ok(()),
            Ok(_) => Err(Reason::Changed),
            Err(err) => Err(Reason::Failed(err)),
        }
    }

    /// The plan says that the set-up makes this part.
    fn makes(&self, what: impl Fn(&What) -> bool) -> bool {
        self.agreed.parts.iter().any(|p| !p.exists && what(&p.what))
    }

    /// The Worker that holds the name and the marks belongs to this set-up from here on.
    async fn claim(&self) -> Done<()> {
        let found = self.claim.worker().await?;
        // Another computer started or ended a set-up just now, or removes the mailbox.
        let other = |(_, marks): &(_, Marks)| marks.state != State::SettingUp;
        if found.as_ref().is_some_and(other) || found.is_some() != self.agreed.resumes {
            return Err(Reason::Changed);
        }
        let marks = Marks {
            state: State::SettingUp,
            run: self.claim.word.clone(),
            added: found.as_ref().map(|(_, m)| m.added).unwrap_or_default(),
        };
        if let Some((worker, _)) = found {
            self.claim.mark(&worker, &marks).await?;
            if worker.deployed {
                // The older set-up can have looked just before this mark, and be about to write
                // that the mailbox is complete. The look before the password must see that.
                self.cloudflare.pace.sleep(SETTLES_WITHIN).await;
            }
            return Ok(());
        }
        let tags = marks.write(&[], &self.agreed.address);
        account::make_worker(&self.cloudflare.api, &self.zone.account, self.name, &tags)
            .await
            .map_err(needs(Permission::Workers))
    }

    /// Makes `change`, which adds `added` to the domain, with its mark first.
    async fn add(
        &self,
        added: Added,
        permission: Permission,
        change: impl Future<Output = Result<(), Refusal>>,
    ) -> Done<()> {
        let (worker, before) = self.claim.ours().await?;
        let marks = Marks {
            added: before.added.and(added),
            ..before.clone()
        };
        self.claim.mark(&worker, &marks).await?;
        let Err(refusal) = change.await else {
            return Ok(());
        };
        // A refused change added nothing, and the person can now make it without Hyperbox. After
        // another error nobody knows, so the mark stays. The refusal can come late, when another
        // set-up has the mailbox: its marks stay too.
        if !refusal.error.is_transient()
            && let Ok((worker, _)) = self.claim.ours().await
        {
            // The set-up stops for the refusal, also when this does not work.
            let _ = self.claim.mark(&worker, &before).await;
        }
        Err(needs(permission)(refusal))
    }

    async fn bucket(&self) -> Done<()> {
        let api = &self.cloudflare.api;
        let account = &self.zone.account;
        let refused = needs(Permission::Storage);
        if !self.makes(|w| matches!(w, What::Bucket { .. })) {
            return Ok(());
        }
        let mut wait = self.cloudflare.pace.wait(BUCKET_FREE_WITHIN);
        loop {
            match account::make_bucket(api, account, self.name).await {
                Err(refusal) if refusal.is(BUCKET_TAKEN) => {}
                made => return made.map_err(refused),
            }
            // Cloudflare says the same of a bucket that is there and of one that was deleted a
            // minute ago.
            let bucket = account::bucket(api, account, self.name).await;
            if bucket.map_err(&refused)? != Bucket::Missing {
                return Err(Reason::Changed);
            }
            if !wait.again().await {
                return Err(Reason::NotReady { last: None });
            }
        }
    }

    /// The account's name on `workers.dev`, made when the plan says so.
    async fn workers_dev(&self) -> Done<String> {
        let api = &self.cloudflare.api;
        let refused = needs(Permission::Workers);
        let planned = self.agreed.parts.iter().find_map(|p| match &p.what {
            What::WorkersDev { name } => Some(name),
            _ => None,
        });
        let name = planned.ok_or(Reason::Changed)?;
        let there = account::workers_dev(api, &self.zone.account).await;
        match there.map_err(&refused)? {
            Some(there) if there == *name => {}
            Some(_) => return Err(Reason::Changed),
            None => account::make_workers_dev(api, &self.zone.account, name)
                .await
                .map_err(refused)?,
        }
        Ok(name.clone())
    }

    /// The code with a new password. A Worker that has its code from an earlier try gets the
    /// password only: its Durable Object class is there, and making it again is an error.
    async fn deploy(&self, password: &str) -> Done<()> {
        // The last look before the old password goes: another computer can have completed the
        // mailbox with it.
        let (worker, _) = self.claim.ours().await?;
        let api = &self.cloudflare.api;
        let account = &self.zone.account;
        if worker.deployed {
            account::set_password(api, account, &worker, password).await
        } else {
            let version = worker::first_version(self.name, &self.agreed.address, password);
            account::deploy(api, account, &worker.id, version).await
        }
        .map_err(needs(Permission::Workers))?;
        account::open_address(api, account, self.name)
            .await
            .map_err(needs(Permission::Workers))
    }

    async fn sending(&self) -> Done<()> {
        let api = &self.cloudflare.api;
        let sending = account::sending(api, self.zone)
            .await
            .map_err(needs(Permission::Sending))?;
        if sending.on {
            return Ok(());
        }
        let records = account::dns(api, self.zone)
            .await
            .map_err(needs(Permission::Dns))?;
        let dns = self.dns(&records);
        let routing = account::routing(api, self.zone)
            .await
            .map_err(needs(Permission::ZoneSettings))?;
        let in_use = plan::in_use(&routing, &self.found_rule().await?);
        let now = plan::to_send(&dns, &sending, in_use).map_err(|r| Reason::Failed(r.error))?;
        let as_planned = self.makes(|w| *w == What::Sending)
            && sending.conflicts.is_empty()
            && self.agreed.shows(&now.records);
        if !as_planned {
            return Err(Reason::Changed);
        }
        let (own, cloudflares) = match now.dmarc {
            Some(Dmarc::None) => (now.dmarc, None),
            with_the_domain => (None, with_the_domain),
        };
        if own.is_some() {
            let added = Added {
                dmarc: own,
                ..Added::default()
            };
            let record = dns::dmarc(&self.zone.name, Dmarc::None);
            let change = account::add_text(api, self.zone, &record);
            self.add(added, Permission::Dns, change).await?;
        }
        let added = Added {
            dmarc: cloudflares,
            sending: true,
            ..Added::default()
        };
        let change = account::add_sending(api, self.zone);
        self.add(added, Permission::Sending, change).await
    }

    async fn receiving(&self) -> Done<()> {
        let Cloudflare { api, web, .. } = self.cloudflare;
        let routing = account::routing(api, self.zone)
            .await
            .map_err(needs(Permission::ZoneSettings))?;
        let records = account::dns(api, self.zone)
            .await
            .map_err(needs(Permission::Dns))?;
        let dns = self.dns(&records);
        // Email Sending is on now: it must not have added a second policy.
        if dns.dmarc() > 1 {
            return Err(Reason::Changed);
        }
        let now = plan::to_receive(web, &dns, &routing, &self.found_rule().await?)
            .await
            .map_err(|r| Reason::Failed(r.error))?;
        let as_planned = now.blockers.is_empty()
            && self.agreed.shows(&now.records)
            && now
                .warnings
                .iter()
                .all(|w| self.agreed.warnings.contains(w));
        if !as_planned || (now.turn_on && !self.makes(|w| *w == What::Routing)) {
            return Err(Reason::Changed);
        }
        if !now.turn_on {
            return Ok(());
        }
        let added = Added {
            // Email Routing that is on without its records was the person's before.
            routing: !routing.on,
            ..Added::default()
        };
        let change = account::add_routing(api, self.zone);
        self.add(added, Permission::ZoneSettings, change).await
    }

    async fn found_rule(&self) -> Done<Found> {
        let address = Address::parse(&self.agreed.address).map_err(Reason::Failed)?;
        let rules = account::rules(&self.cloudflare.api, self.zone)
            .await
            .map_err(needs(Permission::RoutingRules))?;
        Ok(plan::rule(&rules, self.name, &address))
    }

    async fn rule(&self) -> Done<()> {
        // Two set-ups at once would each add a rule.
        self.claim.ours().await?;
        let found = self.found_rule().await?;
        if !found.blockers(true).is_empty() {
            return Err(Reason::Changed);
        }
        if found.ours {
            return Ok(());
        }
        let api = &self.cloudflare.api;
        account::add_rule(api, self.zone, self.name, &self.agreed.address)
            .await
            .map_err(needs(Permission::RoutingRules))
    }

    /// The record that leads a mail app to the mailbox on `host`. A domain that has one for another
    /// service keeps it, and gets none.
    async fn discovery(&self, host: &str) -> Done<()> {
        let api = &self.cloudflare.api;
        let records = account::dns(api, self.zone)
            .await
            .map_err(needs(Permission::Dns))?;
        if self.dns(&records).has_jmap() {
            return Ok(());
        }
        let service = dns::jmap(&self.zone.name, host);
        if !self.agreed.shows(&[service.record()]) {
            return Err(Reason::Changed);
        }
        let added = Added {
            discovery: true,
            ..Added::default()
        };
        let change = account::add_service(api, self.zone, &service);
        self.add(added, Permission::Dns, change).await
    }

    /// Writes that the mailbox is complete. The next set-up gives a mailbox without this mark
    /// another password, which would sign out the person who has this one. So the set-up is a
    /// success only when the mark is there, and after a lost answer Hyperbox looks and writes it
    /// again.
    async fn finish(&self) -> Done<()> {
        let api = &self.cloudflare.api;
        let records = account::dns(api, self.zone)
            .await
            .map_err(needs(Permission::Dns))?;
        let dns = self.dns(&records);
        if dns.dmarc() > 1 || dns.root_spf().len() > 1 {
            return Err(Reason::Changed);
        }
        let pace = self.cloudflare.pace;
        let mut wait = pace.wait(MARKED_WITHIN);
        loop {
            match self.complete().await {
                Err(Reason::Failed(err)) if err.is_transient() && wait.again().await => {}
                Err(reason) => return Err(reason),
                Ok(()) => break,
            }
        }
        // Another set-up can have looked just before this mark, and have written its own over it. A
        // removal of another mailbox can have looked too, and have written the older state back with
        // the marks that it hands over: then "complete" is written again.
        pace.sleep(SETTLES_WITHIN).await;
        let mut wait = pace.wait(MARKED_WITHIN);
        loop {
            match self.complete().await {
                Err(Reason::Changed) => return Err(Reason::Changed),
                Err(Reason::Failed(err)) if err.is_transient() && wait.again().await => {}
                // The mark was written. Without this look the password is most likely the right
                // one, and it would be lost.
                _ => return Ok(()),
            }
        }
    }

    async fn complete(&self) -> Done<()> {
        let (worker, marks) = self.claim.ours().await?;
        if marks.state == State::Complete {
            return Ok(());
        }
        let marks = Marks {
            state: State::Complete,
            ..marks
        };
        self.claim.mark(&worker, &marks).await
    }

    fn dns<'a>(&'a self, records: &'a [crate::Record]) -> Dns<'a> {
        Dns {
            domain: &self.zone.name,
            records,
        }
    }
}
