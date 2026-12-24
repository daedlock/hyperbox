//! The removal: deletes what the plan of `removal.rs` shows, for good, and stops at the first thing
//! that is not as the plan says.
//!
//! - **It can go on after any interruption.** The first change marks the mailbox as "removing". From
//!   then on a set-up and an update stop, and only a new plan and a new removal go on. Each step
//!   looks first, and what is gone already is no error.
//! - **The Worker goes last**, as it has the marks: after an interruption nothing else would say that
//!   the bucket is ours. It also deletes the mail, so a message that a part of Cloudflare still
//!   wrote after the first look can be deleted too.
//! - **No new mail comes in first.** The rule goes, then deliveries on their way have time to end.
//!   The mail can still be read until the Worker gets the code that deletes it.
//! - **A mark goes with its part.** The person can make the same thing again before the removal goes on,
//!   and that one is not from Hyperbox.
//! - **The other mailbox of the domain** gets the marks of what stays, so the removal of the last one
//!   still knows what Hyperbox added.
//! - **The mail** is deleted by the Worker (`services/mailbox/src/removal.ts`), not over the API,
//!   which has a limit on calls. Its code for this comes with a new password, so nobody else reaches
//!   it, and the password of the person is not needed.

use serde::Serialize;

use crate::Cloudflare;
use crate::account;
use crate::address::{Address, new_password};
use crate::claim::Claim;
use crate::dns::{self, Dns};
use crate::error::{self, BUCKET_NOT_EMPTY};
use crate::marks::{Added, Dmarc, Marks, State};
use crate::permission::Permission;
use crate::removal::{self, Goes, PlannedRemoval, Removal};
use crate::setup::{ANSWERS_WITHIN, Done, Reason, SETTLES_WITHIN, Stopped, blocked, needs};
use crate::worker;

/// A delivery that began before the rule went ends by then.
const DELIVERIES_END_WITHIN: u32 = 30;
/// Looks at a bucket that has an object again, just after the Worker found none.
const EMPTY_WITHIN: u32 = 60;

/// A step of a removal, in the order of [`RemovalStep::ALL`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RemovalStep {
    /// The account is still as the plan says.
    Check,
    /// The mailbox is marked, so that nothing but the removal goes on with it.
    Mark,
    /// The rule for the address.
    Rule,
    /// Mail that is on its way arrives: half a minute.
    Deliveries,
    /// The DNS record with which a mail app finds the mailbox.
    Discovery,
    /// Email Sending, Email Routing and the DMARC record, as far as the plan shows them.
    Domain,
    /// Each message: many minutes for a large mailbox.
    Mail,
    Bucket,
    /// The Worker, with the folders and the marks.
    Worker,
}

impl RemovalStep {
    pub const ALL: [RemovalStep; 9] = [
        RemovalStep::Check,
        RemovalStep::Mark,
        RemovalStep::Rule,
        RemovalStep::Deliveries,
        RemovalStep::Discovery,
        RemovalStep::Domain,
        RemovalStep::Mail,
        RemovalStep::Bucket,
        RemovalStep::Worker,
    ];
}

/// The caller hears of each step as it starts. In the step [`RemovalStep::Mail`] it then hears how
/// many messages are left, as far as Hyperbox knows.
pub type RemovalProgress<'a> = dyn Fn(RemovalStep, Option<u64>) + Send + Sync + 'a;

pub(crate) async fn remove(
    cloudflare: &Cloudflare,
    agreed: &Removal,
    dmarc_too: bool,
    progress: &RemovalProgress<'_>,
) -> Result<(), Stopped<RemovalStep>> {
    let start = |step| {
        progress(step, None);
        move |reason| Stopped { step, reason }
    };
    let own = &agreed.own;

    let at = start(RemovalStep::Check);
    let run = Run {
        cloudflare,
        agreed,
        dmarc_too,
        address: Address::parse(&agreed.address).map_err(|e| at(Reason::Failed(e)))?,
        claim: Claim::new(&cloudflare.api, &own.zone, &own.name, &agreed.address).map_err(at)?,
    };
    run.check().await.map_err(at)?;
    let at = start(RemovalStep::Mark);
    run.mark().await.map_err(at)?;
    run.hand_over().await.map_err(at)?;
    let at = start(RemovalStep::Rule);
    run.rule().await.map_err(at)?;
    progress(RemovalStep::Deliveries, None);
    cloudflare.pace.sleep(DELIVERIES_END_WITHIN).await;
    let at = start(RemovalStep::Discovery);
    run.discovery().await.map_err(at)?;
    let at = start(RemovalStep::Domain);
    run.domain().await.map_err(at)?;
    if let Some(host) = &own.host
        && agreed.has(|p| matches!(p, Goes::Bucket { .. }))
    {
        let at = start(RemovalStep::Mail);
        let left = |left| progress(RemovalStep::Mail, Some(left));
        let password = run.open_removal().await.map_err(at)?;
        run.mail(host, &password, &left).await.map_err(at)?;
        let at = start(RemovalStep::Bucket);
        run.bucket(Some((host, &password))).await.map_err(at)?;
    } else {
        let at = start(RemovalStep::Bucket);
        run.bucket(None).await.map_err(at)?;
    }
    let at = start(RemovalStep::Worker);
    run.worker().await.map_err(at)
}

struct Run<'a> {
    cloudflare: &'a Cloudflare,
    agreed: &'a Removal,
    /// The person said yes to [`Removal::dmarc_choice`].
    dmarc_too: bool,
    address: Address,
    claim: Claim<'a>,
}

impl Run<'_> {
    async fn check(&self) -> Done<()> {
        if !self.agreed.blockers.is_empty() {
            return Err(blocked());
        }
        // How much mail there is does not matter here, so the mailbox is not asked.
        match removal::plan(self.cloudflare, &self.address, None).await? {
            PlannedRemoval::Removal(now) if self.agreed.is_still(&now) => Ok(()),
            _ => Err(Reason::Changed),
        }
    }

    async fn mark(&self) -> Done<()> {
        let (worker, marks) = self.claim.worker().await?.ok_or(Reason::Changed)?;
        let marks = Marks {
            state: State::Removing,
            run: self.claim.word.clone(),
            added: marks.added.without(self.agreed.own.stale),
        };
        self.claim.mark(&worker, &marks).await?;
        // A set-up or a removal can have looked just before this mark, and write its own over it.
        self.cloudflare.pace.sleep(SETTLES_WITHIN).await;
        self.claim.ours().await.map(drop)
    }

    /// The mark of a part of the domain that is gone now.
    async fn unmark(&self, gone: Added) -> Done<()> {
        let (worker, marks) = self.claim.ours().await?;
        let without = Marks {
            added: marks.added.without(gone),
            ..marks.clone()
        };
        if without == marks {
            return Ok(());
        }
        self.claim.mark(&worker, &without).await
    }

    /// The other mailbox of the domain gets the marks of what Hyperbox added.
    async fn hand_over(&self) -> Done<()> {
        let own = &self.agreed.own;
        let Some(heir) = &own.heir else {
            return Ok(());
        };
        let other = Claim {
            name: &heir.name,
            address: &heir.address,
            word: String::new(),
            ..self.claim
        };
        let (worker, marks) = other.worker().await?.ok_or(Reason::Changed)?;
        let both = Marks {
            added: heir.added.and(marks.added),
            ..marks.clone()
        };
        if both == marks {
            return Ok(());
        }
        other.mark(&worker, &both).await
    }

    async fn rule(&self) -> Done<()> {
        self.claim.ours().await?;
        let api = &self.cloudflare.api;
        let zone = &self.agreed.own.zone;
        let refused = needs(Permission::RoutingRules);
        let mut rules = account::rules(api, zone).await.map_err(&refused)?;
        rules.retain(|rule| rule.is_of(self.claim.name, &self.address));
        if rules.is_empty() == self.agreed.has(|p| *p == Goes::Rule) {
            return Err(Reason::Changed);
        }
        for rule in rules {
            let id = rule.id.ok_or_else(|| refused(error::unreadable()))?;
            account::delete_rule(api, zone, &id)
                .await
                .map_err(&refused)?;
        }
        Ok(())
    }

    async fn discovery(&self) -> Done<()> {
        let own = &self.agreed.own;
        let planned = self.agreed.has(|p| matches!(p, Goes::Discovery { .. }));
        let (Some(host), true) = (&own.host, planned) else {
            return Ok(());
        };
        let api = &self.cloudflare.api;
        let ours = dns::jmap(&own.zone.name, host).record();
        let next = own.heir.as_ref().and_then(|heir| heir.host.as_deref());
        for id in self.ids_of(&ours).await? {
            match next {
                Some(host) => {
                    let service = dns::jmap(&own.zone.name, host);
                    account::change_service(api, &own.zone, &id, &service).await
                }
                None => account::delete_record(api, &own.zone, &id).await,
            }
            .map_err(needs(Permission::Dns))?;
        }
        Ok(())
    }

    /// The ids of the records on the domain that are exactly this one: at least one, as the plan
    /// shows it.
    async fn ids_of(&self, record: &crate::Record) -> Done<Vec<String>> {
        let records = account::dns_with_ids(&self.cloudflare.api, &self.agreed.own.zone)
            .await
            .map_err(needs(Permission::Dns))?;
        let same = |r: &crate::Record| {
            (&r.kind, &r.name, &r.content) == (&record.kind, &record.name, &record.content)
        };
        let ours = records.into_iter().filter(|(_, r)| same(r));
        let ids: Vec<String> = ours.map(|(id, _)| id).collect();
        if ids.is_empty() {
            return Err(Reason::Changed);
        }
        Ok(ids)
    }

    /// The parts of the domain. Each has a look just before it goes: since the plan the person can
    /// have made another mailbox, another rule or a Worker that sends, which needs them.
    async fn domain(&self) -> Done<()> {
        let api = &self.cloudflare.api;
        let zone = &self.agreed.own.zone;
        if self.agreed.has(|p| *p == Goes::Sending) {
            self.is_free().await?;
            let refused = needs(Permission::Sending);
            let sending = account::sending(api, zone).await.map_err(&refused)?;
            if !sending.on {
                return Err(Reason::Changed);
            }
            let id = sending.id.ok_or_else(|| refused(error::unreadable()))?;
            account::delete_sending(api, zone, &id)
                .await
                .map_err(refused)?;
            self.unmark(Added {
                sending: true,
                ..Added::default()
            })
            .await?;
        }
        if self.agreed.has(|p| *p == Goes::Routing) {
            self.is_free().await?;
            let refused = needs(Permission::ZoneSettings);
            let routing = account::routing(api, zone).await.map_err(&refused)?;
            let records = account::dns(api, zone)
                .await
                .map_err(needs(Permission::Dns))?;
            let dns = Dns {
                domain: &zone.name,
                records: &records,
            };
            if !routing.on || !dns.routes_as_added(&routing) {
                return Err(Reason::Changed);
            }
            account::delete_routing(api, zone).await.map_err(refused)?;
            self.unmark(Added {
                routing: true,
                ..Added::default()
            })
            .await?;
        }
        let chosen = self.agreed.dmarc_choice.as_ref().filter(|_| self.dmarc_too);
        let marked = || {
            let goes = self.agreed.has(|p| *p == Goes::Dmarc);
            let is_dmarc = |r: &&crate::Record| goes && dns::is_dmarc(r, &zone.name);
            self.agreed.records.iter().find(is_dmarc)
        };
        if let Some(record) = chosen.or_else(marked) {
            self.is_free().await?;
            for id in self.ids_of(record).await? {
                account::delete_record(api, zone, &id)
                    .await
                    .map_err(needs(Permission::Dns))?;
            }
            self.unmark(Added {
                dmarc: Some(Dmarc::Reject),
                ..Added::default()
            })
            .await?;
        }
        Ok(())
    }

    /// No other mailbox, rule or Worker needs the domain, and no other removal goes on with this
    /// mailbox.
    async fn is_free(&self) -> Done<()> {
        self.claim.ours().await?;
        let api = &self.cloudflare.api;
        let zone = &self.agreed.own.zone;
        let (needed, rules) = tokio::join!(
            removal::is_needed(api, zone, &self.address),
            account::rules(api, zone),
        );
        let rules = rules.map_err(needs(Permission::RoutingRules))?;
        let free =
            !needed? && removal::other_rules(&rules, self.claim.name, &self.address).is_empty();
        if free { Ok(()) } else { Err(Reason::Changed) }
    }

    /// Puts the code for the removal in use. The result is its password.
    async fn open_removal(&self) -> Done<String> {
        let (worker, _) = self.claim.ours().await?;
        let api = &self.cloudflare.api;
        let (account, name) = (&self.agreed.own.zone.account, self.claim.name);
        let password = new_password().map_err(Reason::Failed)?;
        let version = worker::removal_version(name, &self.agreed.address, &password);
        let refused = needs(Permission::Workers);
        let made = account::upload(api, account, &worker.id, version)
            .await
            .map_err(&refused)?;
        account::use_version(api, account, name, &made.id)
            .await
            .map_err(&refused)?;
        // A set-up can have stopped before it opened the address.
        account::open_address(api, account, name)
            .await
            .map_err(refused)?;
        Ok(password)
    }

    /// Until the Worker finds no message any more.
    async fn mail(
        &self,
        host: &str,
        password: &str,
        left: &(dyn Fn(u64) + Send + Sync),
    ) -> Done<()> {
        let Cloudflare { web, pace, .. } = self.cloudflare;
        let sign_in = (self.agreed.address.as_str(), password);
        let mut wait = pace.wait(ANSWERS_WITHIN);
        loop {
            match web.delete_mail(host, sign_in).await {
                Some(answer) if answer.left == 0 => return Ok(()),
                Some(answer) if answer.deleted > 0 => {
                    left(answer.left);
                    wait = pace.wait(ANSWERS_WITHIN);
                }
                // The version before can answer for some seconds more, and R2 can fail.
                _ => {
                    if !wait.again().await {
                        return Err(Reason::NotReady { last: None });
                    }
                }
            }
        }
    }

    /// The empty bucket. `worker` is the host and the password of the Worker that can delete what is
    /// in it.
    async fn bucket(&self, worker: Option<(&str, &str)>) -> Done<()> {
        if !self.agreed.has(|p| matches!(p, Goes::Bucket { .. })) {
            return Ok(());
        }
        self.claim.ours().await?;
        let account = &self.agreed.own.zone.account;
        let mut wait = self.cloudflare.pace.wait(EMPTY_WITHIN);
        loop {
            let api = &self.cloudflare.api;
            match account::delete_bucket(api, account, self.claim.name).await {
                Err(refusal) if refusal.is(BUCKET_NOT_EMPTY) => {}
                gone => return gone.map_err(needs(Permission::Storage)),
            }
            // A message was written after the last look, or the person put a file there: a new plan
            // shows that one.
            let Some((host, password)) = worker else {
                return Err(Reason::Changed);
            };
            if !wait.again().await {
                return Err(Reason::Changed);
            }
            self.mail(host, password, &|_| {}).await?;
        }
    }

    async fn worker(&self) -> Done<()> {
        let (worker, _) = self.claim.ours().await?;
        // Cloudflare is told not to look at this itself.
        if worker.used_by.as_ref().is_none_or(|by| !by.is_empty()) {
            return Err(Reason::Changed);
        }
        let api = &self.cloudflare.api;
        account::delete_worker(api, &self.agreed.own.zone.account, &worker)
            .await
            .map_err(needs(Permission::Workers))
    }
}
