//! The plan of a removal: each thing that goes, each thing on the domain that stays and why, and
//! what happens to mail that comes after. Making it changes nothing, and `remove.rs` deletes
//! nothing that the plan does not show.
//!
//! A part of the domain (Email Sending, Email Routing, the DMARC record) goes only when nothing else
//! can need it: no other mailbox of Hyperbox is on the domain, no other routing rule is on, no other
//! Worker can send mail of the domain, the marks say that Hyperbox added it, and its records are as
//! they were added. A mark can be missing
//! (docs/adr/0031 section 5). So a DMARC record without a mark that is exactly the one of a set-up is
//! a question to the person. Everything else stays.

use futures_util::future::join_all;
use serde::Serialize;
use serde_json::Value;

use crate::Cloudflare;
use crate::account::{self, Bucket, MailSize, Rule, Worker, Zone};
use crate::address::Address;
use crate::api::Api;
use crate::dns::{self, Dns, Record};
use crate::error::{self, Refusal};
use crate::marks::{Added, Dmarc, Marks, State};
use crate::permission::Permission;
use crate::plan::{self, dash};
use crate::setup::{Done, Mailbox, Reason, needs};

/// Pages of 1,000 messages that Hyperbox counts over the API, when the mailbox does not say how many
/// it has.
const COUNTED_PAGES: usize = 5;

/// What Hyperbox found for the removal of a mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlannedRemoval {
    Removal(Box<Removal>),
    /// The Cloudflare account of this token has no mailbox for the address, or no longer.
    NoMailbox,
    /// The account has a Worker with the name of the mailbox and without the mark of Hyperbox.
    NotOurs,
}

impl PlannedRemoval {
    /// Cloudflare's page with what Hyperbox does not touch.
    pub fn page(&self) -> Option<String> {
        matches!(self, Self::NotOurs).then(|| dash(plan::WORKERS))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Removal {
    pub address: String,
    pub domain: String,
    /// The Cloudflare account that has the mailbox.
    pub account: String,
    /// An earlier removal stopped part-way: this is what is left.
    pub resumes: bool,
    pub goes: Vec<Goes>,
    /// Every DNS record that goes with the parts in `goes`.
    pub records: Vec<Record>,
    /// A DMARC record that is exactly as a set-up adds it, but no mark says so. It goes only when
    /// the person says so too.
    pub dmarc_choice: Option<Record>,
    /// What is on the domain and stays.
    pub stays: Vec<Stays>,
    pub later_mail: LaterMail,
    /// The removal starts only without any of these.
    pub blockers: Vec<InTheWay>,
    #[serde(skip)]
    pub(crate) own: Own,
}

/// What the removal needs of a plan, and no screen shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Own {
    pub zone: Zone,
    /// The name of the Worker and of the bucket.
    pub name: String,
    /// `None` when the Worker has no code: then it has no mail either.
    pub host: Option<String>,
    /// The other mailbox of the domain that gets the marks.
    pub heir: Option<Heir>,
    /// Marks of parts that are not there: an earlier removal took them away.
    pub stale: Added,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Heir {
    pub address: String,
    pub name: String,
    /// It gets the marks of these.
    pub added: Added,
    /// It gets the record for mail apps too.
    pub host: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum Goes {
    /// The rule that gives the mail of the address to the Worker.
    Rule,
    /// The Worker, with the folders, what was read, and the calendar.
    Worker {
        name: String,
    },
    /// The bucket with the mail.
    Bucket {
        name: String,
        mail: MailSize,
    },
    /// The calendar that the Worker has, when the mailbox says how many events are in it.
    Calendar {
        events: u64,
    },
    /// The DNS record with which a mail app finds the mailbox. It leads to the mailbox `then` from
    /// now on, when the domain has another one.
    Discovery {
        then: Option<String>,
    },
    Sending,
    Routing,
    Dmarc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stays {
    #[serde(flatten)]
    pub part: Kept,
    #[serde(flatten)]
    pub why: Why,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum Kept {
    Sending,
    Routing,
    Dmarc,
    Discovery,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Why {
    /// These mailboxes of Hyperbox are on the domain too.
    OtherMailboxes { addresses: Vec<String> },
    /// These other routing rules are on; `*@` is the catch-all.
    OtherRules { addresses: Vec<String> },
    /// These other Workers have a binding with which they can send mail of the domain.
    OtherSenders { workers: Vec<String> },
    /// No mark says that Hyperbox added it.
    NotAdded,
    /// Hyperbox added it, and its DNS records are not as they were.
    Changed,
    /// Of the record for mail apps: it leads to something else.
    LeadsElsewhere,
}

/// What happens to mail to the address after the removal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LaterMail {
    /// Its sender gets an answer that the address does not exist.
    Bounces,
    /// Another rule delivers it: one for the address, or the catch-all.
    OtherRule,
    /// Another rule drops it, and its sender hears nothing.
    Dropped,
    /// The mail of the domain goes to another provider.
    OtherProvider,
}

/// Something that the removal would break or delete, and that is not of the mailbox. The person
/// changes it on Cloudflare's page first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "blocker", rename_all = "snake_case")]
pub enum InTheWay {
    /// Other Workers, queues, domains or routing rules lead to the Worker of the mailbox. A rule can be
    /// of another domain of the account.
    WorkerInUse { by: Vec<String> },
    /// These other Workers use the bucket with the mail.
    BucketInUse { by: Vec<String> },
    /// The bucket has files that are not mail.
    OtherFiles { bucket: String },
}

impl InTheWay {
    /// Cloudflare's page where the person changes it.
    pub fn page(&self) -> String {
        dash(match self {
            InTheWay::WorkerInUse { .. } | InTheWay::BucketInUse { .. } => plan::WORKERS,
            InTheWay::OtherFiles { .. } => "r2/overview",
        })
    }
}

impl Removal {
    /// The mailbox that goes has this JMAP session. A domain that moved to another Cloudflare
    /// account can have a new mailbox for the same address: that one is not the mailbox of an app
    /// that still has the old session.
    pub fn is_of(&self, session: &str) -> bool {
        self.own.host.as_deref().map(plan::session).as_deref() == Some(session)
    }

    pub(crate) fn has(&self, part: impl Fn(&Goes) -> bool) -> bool {
        self.goes.iter().any(part)
    }

    /// The same, but for the mail and the events: a message that came since is no other plan.
    pub(crate) fn is_still(&self, now: &Removal) -> bool {
        let without_counts = |plan: &Removal| {
            let mut plan = plan.clone();
            plan.goes
                .retain(|part| !matches!(part, Goes::Calendar { .. }));
            for part in &mut plan.goes {
                if let Goes::Bucket { mail, .. } = part {
                    *mail = MailSize::default();
                }
            }
            plan
        };
        without_counts(self) == without_counts(now)
    }
}

/// Another mailbox of Hyperbox on the domain.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Other {
    pub state: State,
    pub address: String,
    pub name: String,
}

/// Every Worker of the account. A list without the one of the mailbox is not whole, and then it can
/// hide another mailbox of the domain too.
async fn all_workers(api: &Api, account: &str, name: &str) -> Done<Vec<Worker>> {
    let workers = account::workers(api, account)
        .await
        .map_err(needs(Permission::Workers))?;
    if workers.iter().any(|w| w.name == name) {
        Ok(workers)
    } else {
        Err(Reason::Failed(error::unreadable().error))
    }
}

/// Another mailbox is on the domain now, or another Worker can send mail of it.
pub(crate) async fn is_needed(api: &Api, zone: &Zone, address: &Address) -> Done<bool> {
    let name = address.name();
    let workers = all_workers(api, &zone.account, &name).await?;
    if !others_in(&workers, address).is_empty() {
        return Ok(true);
    }
    let users = users(api, zone, &name, &workers).await?;
    Ok(!users.of_sending.is_empty())
}

/// The address and the marks of a Worker that is a mailbox of Hyperbox.
fn mailbox_in(worker: &Worker) -> Option<(Address, Marks)> {
    let address = Address::parse(Marks::address(&worker.tags)?).ok()?;
    let marks = Marks::read(&worker.tags, &address.full)?;
    (address.name() == worker.name).then_some((address, marks))
}

/// The other mailboxes on the domain of `address`, the ones in use first.
fn others_in(workers: &[Worker], address: &Address) -> Vec<Other> {
    let mut found: Vec<Other> = workers
        .iter()
        .filter_map(|worker| {
            let (other, marks) = mailbox_in(worker)?;
            let is_one = other.domain == address.domain && other.full != address.full;
            is_one.then_some(Other {
                state: marks.state,
                address: other.full,
                name: worker.name.clone(),
            })
        })
        .collect();
    found.sort();
    found
}

/// The addresses of the rules that are on and not of the mailbox.
pub(crate) fn other_rules(rules: &[Rule], name: &str, address: &Address) -> Vec<String> {
    let mut found: Vec<String> = rules
        .iter()
        .filter(|r| r.enabled && !r.is_of(name, address))
        .map(|r| shown(r, &address.domain))
        .collect();
    found.sort();
    found
}

fn shown(rule: &Rule, domain: &str) -> String {
    rule.to.clone().unwrap_or_else(|| format!("*@{domain}"))
}

/// The addresses of other domains of the account whose rule leads to the Worker `name`. Cloudflare's
/// list of what needs a Worker has no rules, and its list of all rules needs one more permission. A
/// domain that is not active gets no mail from Cloudflare.
async fn rules_elsewhere(api: &Api, zone: &Zone, name: &str) -> Result<Vec<String>, Refusal> {
    let zones = account::zones(api, None).await?;
    let is_other = |z: &&Zone| z.active && z.account == zone.account && z.id != zone.id;
    let looks = zones.iter().filter(is_other).map(|other| async move {
        let rules = account::rules(api, other).await?;
        let leads_here = rules.iter().filter(|r| r.worker.as_deref() == Some(name));
        let addresses = leads_here.map(|r| shown(r, &other.name));
        Ok(addresses.collect::<Vec<_>>())
    });
    let mut found = Vec::new();
    for look in join_all(looks).await {
        found.extend(look?);
    }
    found.sort();
    Ok(found)
}

pub(crate) async fn plan(
    cloudflare: &Cloudflare,
    address: &Address,
    sign_in: Option<&Mailbox>,
) -> Done<PlannedRemoval> {
    let api = &cloudflare.api;
    let zone = plan::find_zone(api, &address.domain)
        .await
        .map_err(Reason::Failed)?;
    let (account, name) = (zone.account.as_str(), address.name());

    // As in the plan of a set-up: all at the same time, and used in one order.
    let (workers, worker, workers_dev, bucket, records, sending, routing, rules, elsewhere) = tokio::join!(
        all_workers(api, account, &name),
        account::worker(api, account, &name),
        account::workers_dev(api, account),
        account::bucket(api, account, &name),
        account::dns(api, &zone),
        account::sending(api, &zone),
        account::routing(api, &zone),
        account::rules(api, &zone),
        rules_elsewhere(api, &zone, &name),
    );
    let of_workers = needs(Permission::Workers);
    let Some(worker) = worker.map_err(&of_workers)? else {
        return Ok(PlannedRemoval::NoMailbox);
    };
    let Some(marks) = Marks::read(&worker.tags, &address.full) else {
        return Ok(PlannedRemoval::NotOurs);
    };
    let workers = workers?;
    let workers_dev = workers_dev.map_err(&of_workers)?;
    let bucket = bucket.map_err(needs(Permission::Storage))?;
    let records = records.map_err(needs(Permission::Dns))?;
    let sending = sending.map_err(needs(Permission::Sending))?;
    let routing = routing.map_err(needs(Permission::ZoneSettings))?;
    let rules = rules.map_err(needs(Permission::RoutingRules))?;
    let elsewhere = elsewhere.map_err(needs(Permission::RoutingRules))?;

    let host_of = |name: &str| {
        let dev = workers_dev.as_deref().ok_or_else(plan::no_address);
        dev.map(|dev| plan::host(name, dev)).map_err(Reason::Failed)
    };
    let host = worker.deployed.then(|| host_of(&name)).transpose()?;
    let others = others_in(&workers, address);
    let other_rules = other_rules(&rules, &name, address);
    let dns = Dns {
        domain: &zone.name,
        records: &records,
    };

    let mut goes = Vec::new();
    let mut gone = Vec::new();
    let mut stays = Vec::new();
    let mut blockers = Vec::new();
    if rules.iter().any(|r| r.is_of(&name, address)) {
        goes.push(Goes::Rule);
    }
    goes.push(Goes::Worker { name: name.clone() });
    let mut by = worker
        .used_by
        .ok_or_else(|| Reason::Failed(error::unreadable().error))?;
    let leads_here = |r: &&Rule| r.worker.as_ref() == Some(&name) && !r.is_of(&name, address);
    let of_domain = |r| shown(r, &address.domain);
    by.extend(rules.iter().filter(leads_here).map(of_domain));
    by.extend(elsewhere);
    if !by.is_empty() {
        blockers.push(InTheWay::WorkerInUse { by });
    }
    let users = users(api, &zone, &name, &workers).await?;
    if bucket == Bucket::There {
        // The password is for the mailbox of its session only.
        let is_of = |m: &&Mailbox, host: &str| plan::session(host) == m.session;
        let sign_in = host
            .as_deref()
            .and_then(|host| Some((host, sign_in.filter(|m| is_of(m, host))?)));
        let (mail, other_files) = tokio::join!(
            size(cloudflare, account, &name, sign_in),
            account::has_other_files(api, account, &name),
        );
        let (mail, events) = mail?;
        goes.push(Goes::Bucket {
            name: name.clone(),
            mail,
        });
        goes.extend(events.map(|events| Goes::Calendar { events }));
        if !users.of_bucket.is_empty() {
            blockers.push(InTheWay::BucketInUse {
                by: users.of_bucket,
            });
        }
        if other_files.map_err(needs(Permission::Storage))? {
            blockers.push(InTheWay::OtherFiles {
                bucket: name.clone(),
            });
        }
    }

    // The record can lead only to a mailbox that is in use.
    let next = others.first().filter(|o| o.state == State::Complete);
    let mut leads_to_next = None;
    let service = host
        .as_deref()
        .map(|host| dns::jmap(&zone.name, host).record());
    if let Some(service) = service.filter(|s| dns.has(s)) {
        leads_to_next = next.map(|next| host_of(&next.name)).transpose()?;
        goes.push(Goes::Discovery {
            then: next.map(|next| next.address.clone()),
        });
        gone.push(service);
    } else if dns.has_jmap() {
        stays.push(Stays {
            part: Kept::Discovery,
            why: Why::LeadsElsewhere,
        });
    }

    let addresses = |others: &[Other]| others.iter().map(|o| o.address.clone()).collect();
    let needed_by = if !others.is_empty() {
        Some(Why::OtherMailboxes {
            addresses: addresses(&others),
        })
    } else if !other_rules.is_empty() {
        Some(Why::OtherRules {
            addresses: other_rules,
        })
    } else if !users.of_sending.is_empty() {
        Some(Why::OtherSenders {
            workers: users.of_sending,
        })
    } else {
        None
    };
    let stays_for = |marked: bool, whole: bool| match &needed_by {
        _ if !marked => Some(Why::NotAdded),
        Some(why) => Some(why.clone()),
        None if !whole => Some(Why::Changed),
        None => None,
    };
    let mut part = |kept: Kept, goes_as: Goes, why: Option<Why>, records: Vec<Record>| match why {
        Some(why) => stays.push(Stays { part: kept, why }),
        None => {
            goes.push(goes_as);
            gone.extend(records);
        }
    };
    let stale = Added {
        dmarc: marks.added.dmarc.filter(|_| dns.dmarc() == 0),
        sending: !sending.on,
        routing: !routing.on,
        discovery: false,
    };
    let added = marks.added.without(stale);
    if sending.on {
        let of_sending = |r: &&Record| !dns::is_dmarc(r, dns.domain);
        let own: Vec<Record> = sending.needed.iter().filter(of_sending).cloned().collect();
        let why = stays_for(added.sending, dns.has_whole(&own));
        part(Kept::Sending, Goes::Sending, why, own);
    }
    if routing.on {
        let why = stays_for(added.routing, dns.routes_as_added(&routing));
        part(Kept::Routing, Goes::Routing, why, routing.needed.clone());
    }
    let mut dmarc_choice = None;
    if dns.dmarc() > 0 {
        let found = own_dmarc(&dns);
        let as_added = |(_, kind): &(Record, Dmarc)| added.dmarc == Some(*kind);
        let why = stays_for(added.dmarc.is_some(), found.as_ref().is_some_and(as_added));
        match (why, found) {
            (Some(Why::NotAdded), Some((record, _))) if needed_by.is_none() => {
                dmarc_choice = Some(record);
            }
            (why, found) => {
                let records = found.map(|(record, _)| record).into_iter().collect();
                part(Kept::Dmarc, Goes::Dmarc, why, records);
            }
        }
    }

    let heir = others.first().map(|other| Heir {
        address: other.address.clone(),
        name: other.name.clone(),
        added: Added {
            discovery: leads_to_next.is_some(),
            ..added
        },
        host: leads_to_next,
    });
    gone.sort();
    Ok(PlannedRemoval::Removal(Box::new(Removal {
        address: address.full.clone(),
        domain: address.domain.clone(),
        account: zone.account_name.clone(),
        resumes: marks.state == State::Removing,
        goes,
        records: gone,
        dmarc_choice,
        stays,
        later_mail: later_mail(&dns, &rules, &name, address),
        blockers,
        own: Own {
            zone,
            name,
            host,
            heir,
            stale,
        },
    })))
}

/// The one DMARC record of the domain, when it is exactly one that a set-up adds.
fn own_dmarc(dns: &Dns) -> Option<(Record, Dmarc)> {
    if dns.dmarc() != 1 {
        return None;
    }
    [Dmarc::None, Dmarc::Reject].into_iter().find_map(|kind| {
        let record = dns::dmarc(dns.domain, kind);
        dns.has(&record).then_some((record, kind))
    })
}

fn later_mail(dns: &Dns, rules: &[Rule], name: &str, address: &Address) -> LaterMail {
    if !dns.foreign_mx().is_empty() {
        return LaterMail::OtherProvider;
    }
    let on = |r: &&Rule| r.enabled && !r.is_of(name, address);
    let to_address = |r: &&Rule| r.to.as_ref() == Some(&address.full);
    // A rule for the address goes before the catch-all.
    let next = rules.iter().filter(on).find(to_address);
    let next = next.or_else(|| rules.iter().filter(on).find(|r| r.to.is_none()));
    match next.map(|rule| rule.delivers) {
        None => LaterMail::Bounces,
        Some(true) => LaterMail::OtherRule,
        Some(false) => LaterMail::Dropped,
    }
}

/// The mail in the bucket, and the events of the calendar. The mailbox itself says how much it is;
/// without its password, and before version 2, Hyperbox counts the first messages, and nobody knows the
/// events.
async fn size(
    cloudflare: &Cloudflare,
    account: &str,
    bucket: &str,
    sign_in: Option<(&str, &Mailbox)>,
) -> Done<(MailSize, Option<u64>)> {
    if let Some((host, mailbox)) = sign_in
        && let sign_in = (mailbox.address.as_str(), mailbox.password.as_str())
        && let Some(size) = cloudflare.web.size(host, sign_in).await
    {
        let mail = MailSize {
            messages: size.messages,
            bytes: size.bytes,
            whole: true,
        };
        return Ok((mail, size.events));
    }
    let mail = account::count(&cloudflare.api, account, bucket, COUNTED_PAGES)
        .await
        .map_err(needs(Permission::Storage))?;
    Ok((mail, None))
}

/// The other Workers that need what the mailbox has.
#[derive(Default)]
struct Users {
    of_bucket: Vec<String>,
    /// They can send mail of the domain. A mailbox of Hyperbox sends for its own address only.
    of_sending: Vec<String>,
}

/// Cloudflare has no call for the users of a bucket or of a sending domain, so it is one read for each
/// Worker with code; the limiter of `api.rs` holds them back when there are many.
async fn users(api: &Api, zone: &Zone, bucket: &str, workers: &[Worker]) -> Done<Users> {
    let others = workers.iter().filter(|w| w.deployed && w.name != bucket);
    let looks = others.map(|worker| async move {
        let bindings = account::bindings(api, &zone.account, &worker.name).await;
        bindings.map(|bindings| (worker, bindings))
    });
    let mut users = Users::default();
    for look in join_all(looks).await {
        let (worker, bindings) = look.map_err(needs(Permission::Workers))?;
        if bindings.iter().any(|b| b["bucket_name"] == bucket) {
            users.of_bucket.push(worker.name.clone());
        }
        if mailbox_in(worker).is_none() && bindings.iter().any(|b| sends_of(b, &zone.name)) {
            users.of_sending.push(worker.name.clone());
        }
    }
    users.of_bucket.sort();
    users.of_sending.sort();
    Ok(users)
}

/// With this binding a Worker can send mail of `domain`: also when it names no sender.
fn sends_of(binding: &Value, domain: &str) -> bool {
    let of_domain = |sender: &Value| {
        let sender = sender.as_str().and_then(|s| s.rsplit_once('@'));
        sender.is_none_or(|(_, at)| at.eq_ignore_ascii_case(domain))
    };
    let senders = binding["allowed_sender_addresses"].as_array();
    binding["type"] == "send_email"
        && senders.is_none_or(|all| all.is_empty() || all.iter().any(of_domain))
}
