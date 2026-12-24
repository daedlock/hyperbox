//! The plan of a set-up: what is there, what Hyperbox makes, each DNS record that is added, what is
//! in the way, and what the person must know. Making a plan changes nothing.
//!
//! The set-up takes the plan that the person agreed to and changes nothing that the plan does not
//! show. So a plan holds kinds and values, and two plans of the same state are equal.

use hyperbox_core::contract::Error;
use hyperbox_providers::cloudflare::SESSION_PATH;
use serde::Serialize;

use crate::account::{self, Bucket, Routing, Rule, Sending, Worker, Zone};
use crate::address::{Address, workers_dev_name};
use crate::api::Api;
use crate::dns::{self, Dns, Record, StsPolicy};
use crate::error::{self, Refusal};
use crate::marks::{Dmarc, Marks, State};
use crate::permission::Permission;
use crate::web::Web;

/// What Hyperbox found for an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Planned {
    /// There is no mailbox yet, or a set-up that was not completed: this is what is left to do.
    SetUp(Box<Plan>),
    /// The mailbox is there and works. The person signs in with the password that another computer
    /// has, or asks for a new one ([`Cloudflare::new_password`](crate::Cloudflare::new_password)).
    Complete(Complete),
}

/// A mailbox whose set-up was completed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Complete {
    pub address: String,
    /// The URL of the JMAP session.
    pub session: String,
    /// The id of the Cloudflare account that has it.
    #[serde(skip)]
    pub(crate) account: String,
    #[serde(skip)]
    pub(crate) host: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plan {
    pub address: String,
    pub domain: String,
    /// The Cloudflare account that gets the mailbox.
    pub account: String,
    /// An earlier set-up stopped part-way. The mailbox gets a new password: nobody has the old one.
    pub resumes: bool,
    /// Each part of a mailbox. Empty when a permission is missing: Hyperbox then cannot know.
    pub parts: Vec<Part>,
    /// Every DNS record that is added, by Hyperbox or by Cloudflare.
    pub records: Vec<Record>,
    /// The set-up starts only without any of these. After the person changed something, a new plan
    /// checks again.
    pub blockers: Vec<Blocker>,
    pub warnings: Vec<Warning>,
    #[serde(skip)]
    pub(crate) own: Own,
}

/// What the set-up needs of a plan, and no screen shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Own {
    pub zone: Zone,
    /// The name of the Worker and of the bucket.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Part {
    #[serde(flatten)]
    pub what: What,
    /// It is there already; else the set-up makes it.
    pub exists: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum What {
    /// The account's name on `workers.dev`: a part of the address of each Worker it has.
    WorkersDev { name: String },
    /// The R2 bucket that holds the mail.
    Bucket { name: String },
    /// The Worker that receives, stores and sends.
    Worker { name: String },
    /// Email Sending for the domain.
    Sending,
    /// Email Routing for the domain: Cloudflare gets its mail.
    Routing,
    /// The rule that gives the mail of the address to the Worker.
    Rule,
    /// The DNS record with which a mail app finds the mailbox from the address alone. It is no part
    /// of the plan when the domain has another record for this, which stays as it is.
    Discovery,
}

/// Something that only the person can change. Hyperbox changes nothing while there is one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "blocker", rename_all = "snake_case")]
pub enum Blocker {
    /// Cloudflare does not answer for the domain's DNS (yet).
    DomainNotActive,
    /// The token does not have it. Make another token ([`token_page`](crate::token_page)).
    Permission { permission: Permission },
    /// The account has something with the name of this mailbox and without the mark of Hyperbox.
    /// The name comes from the address, so it is most likely a part of an earlier mailbox that lost
    /// its mark, and it can hold mail. Hyperbox never writes over it.
    NameTaken { what: Taken, name: String },
    /// R2 needs a subscription, also for its free part.
    R2Off,
    /// The account sends only to its own verified addresses. Sending to everybody needs the
    /// Workers Paid plan.
    VerifiedOnly,
    /// Another provider gets the mail of the domain.
    OtherProvider { hosts: Vec<String> },
    /// The domain's MTA-STS policy tells senders not to deliver to Cloudflare, or is not
    /// `readable`: a sender can still have it. Senders keep it for its `max_age`, so it must change
    /// first, and the person must wait: Hyperbox cannot see what a sender keeps.
    MtaSts { readable: bool },
    /// The domain has an SPF record without Cloudflare, or more than one. Cloudflare does not
    /// change it, and a second one is an error (RFC 7208 §3.2). The person must add
    /// `include:_spf.mx.cloudflare.net` to the one record.
    RootSpf { records: Vec<String> },
    /// Another routing rule has the address.
    AddressInUse,
    /// Records are in the way of Email Sending, with Cloudflare's codes for them.
    SendingRecords { codes: Vec<String> },
    /// The person deletes this mailbox, and the removal is not at its end. It goes on with
    /// [`Cloudflare::plan_removal`](crate::Cloudflare::plan_removal); after that the address is free.
    Removing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Taken {
    Worker,
    Bucket,
    Rule,
}

impl Blocker {
    /// Cloudflare's page where the person changes it.
    pub fn page(&self) -> String {
        let place = match self {
            Blocker::Permission { .. } => return crate::token_page(),
            Blocker::DomainNotActive => ":zone/",
            Blocker::NameTaken {
                what: Taken::Worker,
                ..
            }
            | Blocker::Removing => WORKERS,
            Blocker::NameTaken {
                what: Taken::Bucket,
                ..
            }
            | Blocker::R2Off => "r2/overview",
            Blocker::VerifiedOnly => "billing",
            Blocker::NameTaken {
                what: Taken::Rule, ..
            }
            | Blocker::AddressInUse => "email-service/routing",
            Blocker::OtherProvider { .. } | Blocker::MtaSts { .. } | Blocker::RootSpf { .. } => {
                ":zone/dns/records"
            }
            Blocker::SendingRecords { .. } => "email-service/sending",
        };
        dash(place)
    }
}

/// The place of the Workers for [`dash`].
pub(crate) const WORKERS: &str = "workers-and-pages";

/// A page of the account in Cloudflare's dashboard.
pub(crate) fn dash(place: &str) -> String {
    format!("https://dash.cloudflare.com/?to=/:account/{place}")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "warning", rename_all = "snake_case")]
pub enum Warning {
    /// Another service seems to send mail of this domain (`signs` are its DNS records, or a
    /// subdomain at another DNS service), and the domain has no DMARC record. Cloudflare would add
    /// one that tells receivers to refuse mail that does not pass. So Hyperbox adds one first that
    /// asks for nothing (`p=none`).
    OtherSenders { signs: Vec<String> },
    /// People can have addresses at this domain already: Email Routing is on, or it is off and has
    /// rules that are on. The domain has no DMARC record. These people can send from another
    /// service, which no DNS record shows. So Hyperbox adds `p=none` first, as for
    /// [`Warning::OtherSenders`].
    InUse,
    /// Cloudflare adds a DMARC record that tells receivers to refuse mail of this domain that does
    /// not come from Cloudflare (`p=reject`). Hyperbox found no other sender, but not each one has
    /// a DNS record: a person can send with the address from another mail service.
    StrictPolicy,
    /// Until now the DMARC policy of `domain` counts for this one, which is a part of it. The
    /// record that is added here counts in its place, also when it is less strict. Hyperbox does
    /// not see the records of `domain`.
    ParentPolicy { domain: String },
    /// The domain has no MX record but an address (`hosts`). A mail server there gets the mail of
    /// the domain today, and Cloudflare gets it from now on.
    MailAtAddress { hosts: Vec<String> },
    /// Email Routing is off and has rules that are on, to deliver mail or to drop it. They work
    /// again from now on, for these addresses; `*@` is the catch-all.
    OldRules { addresses: Vec<String> },
    /// The catch-all rule delivers the mail of the address today. The mailbox gets it from now on.
    CatchAll,
}

impl Plan {
    fn new(address: &Address, zone: Zone) -> Self {
        Self {
            address: address.full.clone(),
            domain: address.domain.clone(),
            account: zone.account_name.clone(),
            resumes: false,
            parts: Vec::new(),
            records: Vec::new(),
            blockers: Vec::new(),
            warnings: Vec::new(),
            own: Own {
                zone,
                name: address.name(),
            },
        }
    }

    /// Each of `records` is one that the plan shows.
    pub(crate) fn shows(&self, records: &[Record]) -> bool {
        records.iter().all(|r| self.records.contains(r))
    }

    fn part(&mut self, what: What, exists: bool) {
        self.parts.push(Part { what, exists });
    }
}

/// The permissions that the token does not have, as the reads find them.
#[derive(Default)]
struct Missing(Vec<Permission>);

impl Missing {
    /// The answer of a read, or `None` when the token does not open it.
    fn take<T>(
        &mut self,
        permission: Permission,
        answer: Result<T, Refusal>,
    ) -> Result<Option<T>, Error> {
        match answer {
            Ok(answer) => Ok(Some(answer)),
            Err(refusal) if refusal.denied() => {
                if !self.0.contains(&permission) {
                    self.0.push(permission);
                }
                Ok(None)
            }
            Err(refusal) => Err(refusal.error),
        }
    }
}

pub(crate) async fn plan(api: &Api, web: &Web, address: &Address) -> Result<Planned, Error> {
    let zone = find_zone(api, &address.domain).await?;
    let mut plan = Plan::new(address, zone.clone());
    if !zone.active {
        plan.blockers.push(Blocker::DomainNotActive);
        return Ok(Planned::SetUp(Box::new(plan)));
    }
    let (account, name) = (zone.account.as_str(), plan.own.name.clone());

    // None of these reads needs the answer of another, so they run at the same time. The answers are
    // then used in one order: the plan, or its error, is the same whichever came first.
    let (worker, workers_dev, bucket, anybody, records, sending, routing, rules) = tokio::join!(
        account::worker(api, account, &name),
        account::workers_dev(api, account),
        account::bucket(api, account, &name),
        account::sends_to_anybody(api, account),
        account::dns(api, &zone),
        account::sending(api, &zone),
        account::routing(api, &zone),
        account::rules(api, &zone),
    );
    let mut missing = Missing::default();
    let worker = missing.take(Permission::Workers, worker)?.flatten();
    let workers_dev = missing.take(Permission::Workers, workers_dev)?.flatten();
    let marks = worker
        .as_ref()
        .and_then(|w| Marks::read(&w.tags, &address.full));
    let state = marks.as_ref().map(|m| m.state);
    if state == Some(State::Removing) {
        plan.blockers.push(Blocker::Removing);
        return Ok(Planned::SetUp(Box::new(plan)));
    }
    if state == Some(State::Complete) {
        let host = host(&name, workers_dev.as_deref().ok_or_else(no_address)?);
        return Ok(Planned::Complete(Complete {
            address: address.full.clone(),
            session: session(&host),
            account: account.to_owned(),
            host,
        }));
    }
    let bucket = missing.take(Permission::Storage, bucket)?;
    let anybody = missing.take(Permission::Sending, anybody)?;
    let records = missing.take(Permission::Dns, records)?;
    let sending = missing.take(Permission::Sending, sending)?;
    let routing = missing.take(Permission::ZoneSettings, routing)?;
    let rules = missing.take(Permission::RoutingRules, rules)?;

    plan.resumes = marks.is_some();
    let denied = !missing.0.is_empty();
    plan.blockers = missing
        .0
        .into_iter()
        .map(|permission| Blocker::Permission { permission })
        .collect();
    if bucket == Some(Bucket::Off) {
        plan.blockers.push(Blocker::R2Off);
    }
    if anybody == Some(false) {
        plan.blockers.push(Blocker::VerifiedOnly);
    }
    if worker.is_some() && marks.is_none() {
        plan.blockers.push(Blocker::NameTaken {
            what: Taken::Worker,
            name: name.clone(),
        });
    }
    // Without the Worker's marks nothing says that the bucket is ours, and it can hold mail.
    if bucket == Some(Bucket::There) && marks.is_none() {
        plan.blockers.push(Blocker::NameTaken {
            what: Taken::Bucket,
            name: name.clone(),
        });
    }
    let (Some(bucket), Some(records), Some(sending), Some(routing), Some(rules)) =
        (bucket, records, sending, routing, rules)
    else {
        return Ok(Planned::SetUp(Box::new(plan)));
    };
    if denied {
        return Ok(Planned::SetUp(Box::new(plan)));
    }

    let dns = Dns {
        domain: &zone.name,
        records: &records,
    };
    let rule = rule(&rules, &name, address);
    let in_use = in_use(&routing, &rule);
    let to_send = to_send(&dns, &sending, in_use).map_err(|r| r.error)?;
    let to_receive = to_receive(web, &dns, &routing, &rule)
        .await
        .map_err(|r| r.error)?;
    plan.blockers.extend(to_receive.blockers);
    plan.blockers.extend(rule.blockers(marks.is_some()));
    if !sending.conflicts.is_empty() {
        plan.blockers.push(Blocker::SendingRecords {
            codes: sending.conflicts,
        });
    }

    let has_name = workers_dev.is_some();
    let dev_name = workers_dev.unwrap_or_else(|| workers_dev_name(account));
    let service = dns::jmap(&zone.name, &host(&name, &dev_name)).record();
    plan.part(What::WorkersDev { name: dev_name }, has_name);
    let there = bucket == Bucket::There;
    plan.part(What::Bucket { name: name.clone() }, there);
    let deployed = worker.is_some_and(|w: Worker| w.deployed);
    plan.part(What::Worker { name }, deployed);
    plan.part(What::Sending, sending.on);
    plan.part(What::Routing, !to_receive.turn_on);
    plan.part(What::Rule, rule.ours);
    let (ours, free) = (dns.has(&service), !dns.has_jmap());
    if ours || free {
        plan.part(What::Discovery, ours);
    }

    plan.warnings = to_send
        .dmarc
        .map(|dmarc| about_dmarc(dmarc, &dns, in_use))
        .unwrap_or_default();
    plan.warnings.extend(to_receive.warnings);
    plan.records = to_send.records;
    for record in to_receive.records {
        if !plan.records.contains(&record) {
            plan.records.push(record);
        }
    }
    if free {
        plan.records.push(service);
    }
    Ok(Planned::SetUp(Box::new(plan)))
}

/// The zone of the domain. Two accounts can have one, and then only one of them is active.
pub(crate) async fn find_zone(api: &Api, domain: &str) -> Result<Zone, Error> {
    let mut zones = account::zones(api, Some(domain))
        .await
        .map_err(|r| r.error)?;
    zones.retain(|z| z.name == domain);
    let active = zones.iter().position(|z| z.active).unwrap_or(0);
    if zones.is_empty() {
        return Err(Error::NotFound(
            "This token does not open the domain of the address.".into(),
        ));
    }
    Ok(zones.swap_remove(active))
}

pub(crate) fn host(name: &str, workers_dev: &str) -> String {
    format!("{name}.{workers_dev}.workers.dev")
}

pub(crate) fn session(host: &str) -> String {
    format!("https://{host}{SESSION_PATH}")
}

pub(crate) fn no_address() -> Error {
    Error::Rejected("The Cloudflare account of the mailbox has no workers.dev name.".into())
}

/// What Email Sending adds.
#[derive(Debug, Default)]
pub(crate) struct ToSend {
    pub records: Vec<Record>,
    pub dmarc: Option<Dmarc>,
}

/// People have addresses at the domain, or had them before Email Routing was turned off.
pub(crate) fn in_use(routing: &Routing, rule: &Found) -> bool {
    routing.on || !rule.others.is_empty()
}

/// Nothing for a domain that sends already. An existing DMARC record is never touched. Without one,
/// Cloudflare adds `p=reject`; when another service sends mail of the domain, or can do so because
/// the domain is `in_use`, `p=none` comes first.
pub(crate) fn to_send(dns: &Dns, sending: &Sending, in_use: bool) -> Result<ToSend, Refusal> {
    if sending.on {
        return Ok(ToSend::default());
    }
    // Without the list, the plan could not show what Cloudflare adds.
    if sending.needed.is_empty() {
        return Err(error::unreadable());
    }
    let (theirs, mut records): (Vec<Record>, Vec<Record>) = sending
        .needed
        .iter()
        .filter(|r| !dns.has(r))
        .cloned()
        .partition(|r| dns::is_dmarc(r, dns.domain));
    let dmarc = if dns.dmarc() > 0 {
        None
    } else if in_use || !dns.other_senders().is_empty() {
        records.push(dns::dmarc(dns.domain, Dmarc::None));
        Some(Dmarc::None)
    } else {
        let added = (!theirs.is_empty()).then_some(Dmarc::Reject);
        records.extend(theirs);
        added
    };
    Ok(ToSend { records, dmarc })
}

/// What the new DMARC record does to other mail.
fn about_dmarc(dmarc: Dmarc, dns: &Dns, in_use: bool) -> Vec<Warning> {
    let mut out = Vec::new();
    let signs = dns.other_senders();
    if !signs.is_empty() {
        out.push(Warning::OtherSenders { signs });
    }
    if in_use {
        out.push(Warning::InUse);
    }
    if dmarc == Dmarc::Reject {
        out.push(Warning::StrictPolicy);
    }
    // Receivers look there when a domain has no policy of its own (RFC 7489 §6.6.3).
    if let Some(parent) = psl::domain_str(dns.domain).filter(|parent| *parent != dns.domain) {
        out.push(Warning::ParentPolicy {
            domain: parent.to_owned(),
        });
    }
    out
}

/// What Email Routing adds, what is in its way, and which mail goes another way.
#[derive(Debug, Default)]
pub(crate) struct ToReceive {
    pub turn_on: bool,
    pub records: Vec<Record>,
    pub blockers: Vec<Blocker>,
    pub warnings: Vec<Warning>,
}

pub(crate) async fn to_receive(
    web: &Web,
    dns: &Dns<'_>,
    routing: &Routing,
    rule: &Found,
) -> Result<ToReceive, Refusal> {
    let mut out = ToReceive::default();
    let hosts = dns.foreign_mx();
    if !hosts.is_empty() {
        out.blockers.push(Blocker::OtherProvider { hosts });
    }
    let is_root = |r: &Record, kind: &str| r.kind == kind && r.name == dns.domain;
    let has_mx = dns
        .records
        .iter()
        .any(|r| is_root(r, "MX") && dns::is_cloudflare_mx(&r.content));
    out.turn_on = !(routing.on && has_mx);
    if !out.turn_on {
        // A rule for the address goes before the catch-all.
        if rule.catch_all && !rule.ours {
            out.warnings.push(Warning::CatchAll);
        }
        return Ok(out);
    }
    let servers: Vec<&str> = routing
        .needed
        .iter()
        .filter(|r| is_root(r, "MX"))
        .map(|r| r.content.as_str())
        .collect();
    // Without the list, the plan could not show what Cloudflare adds.
    if servers.is_empty() {
        return Err(error::unreadable());
    }
    let hosts = dns.mail_at_address();
    if !hosts.is_empty() {
        out.warnings.push(Warning::MailAtAddress { hosts });
    }
    if !rule.others.is_empty() {
        out.warnings.push(Warning::OldRules {
            addresses: rule.others.clone(),
        });
    }
    let spf = dns.root_spf();
    let merged = matches!(spf[..], [one] if dns::has_cloudflare_spf(&one.content));
    if !spf.is_empty() && !merged {
        out.blockers.push(Blocker::RootSpf {
            records: spf.iter().map(|r| r.content.clone()).collect(),
        });
    }
    // The answer does not matter for a domain whose mail goes to Cloudflare already.
    if dns.has_sts() {
        let text = web.sts_policy(dns.domain).await;
        let policy = text.as_deref().and_then(StsPolicy::parse);
        let stops = policy.as_ref().map(|p| p.stops_cloudflare(&servers));
        if stops.unwrap_or(true) {
            out.blockers.push(Blocker::MtaSts {
                readable: stops.is_some(),
            });
        }
    }
    out.records = routing
        .needed
        .iter()
        .filter(|r| !dns.has(r))
        // Cloudflare adds no second SPF record.
        .filter(|r| !(merged && is_root(r, "TXT") && dns::is_spf(&r.content)))
        .cloned()
        .collect();
    Ok(out)
}

/// The routing rules that concern the mailbox.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Found {
    /// The rule of the mailbox is there.
    pub ours: bool,
    /// Another rule has the address.
    pub in_use: bool,
    /// The mailbox's name, when a rule with it is for something else.
    pub name_taken: Option<String>,
    /// The addresses of the other rules that are on; `*@` is the catch-all.
    pub others: Vec<String>,
    /// The catch-all is on and delivers the mail.
    pub catch_all: bool,
}

pub(crate) fn rule(rules: &[Rule], name: &str, address: &Address) -> Found {
    let ours = |r: &Rule| r.enabled && r.is_of(name, address);
    let to_address = |r: &Rule| r.to.as_ref() == Some(&address.full);
    let mut others: Vec<String> = rules
        .iter()
        .filter(|r| r.enabled && !to_address(r))
        .map(|r| {
            r.to.clone()
                .unwrap_or_else(|| format!("*@{}", address.domain))
        })
        .collect();
    others.sort();
    Found {
        ours: rules.iter().any(ours),
        in_use: rules.iter().any(|r| to_address(r) && !ours(r)),
        name_taken: rules
            .iter()
            .any(|r| r.name == name && !to_address(r))
            .then(|| name.to_owned()),
        others,
        catch_all: rules
            .iter()
            .any(|r| r.to.is_none() && r.enabled && r.delivers),
    }
}

impl Rule {
    /// The set-up of the mailbox made this rule; the person can have switched it off.
    pub fn is_of(&self, name: &str, address: &Address) -> bool {
        self.name == name
            && self.to.as_ref() == Some(&address.full)
            && self.worker.as_deref() == Some(name)
    }
}

impl Found {
    /// `marked`: the Worker says that Hyperbox made it. Without that, a rule that looks like ours
    /// is somebody else's.
    pub fn blockers(&self, marked: bool) -> Vec<Blocker> {
        let mut out = Vec::new();
        if self.in_use || (self.ours && !marked) {
            out.push(Blocker::AddressInUse);
        }
        if let Some(name) = &self.name_taken {
            out.push(Blocker::NameTaken {
                what: Taken::Rule,
                name: name.clone(),
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record of ours in a part of a domain takes the place of the policy of the whole domain.
    #[test]
    fn a_new_policy_below_another_domain_is_a_warning() {
        let parent = |domain: &str| {
            let dns = Dns {
                domain,
                records: &[],
            };
            about_dmarc(Dmarc::None, &dns, false)
        };
        assert_eq!(parent("example.com"), []);
        assert_eq!(parent("example.co.uk"), []);
        assert_eq!(
            parent("mail.example.com"),
            [Warning::ParentPolicy {
                domain: "example.com".into()
            }]
        );
    }
}
