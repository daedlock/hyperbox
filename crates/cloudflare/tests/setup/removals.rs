//! Whole removals: what goes, what stays, and what stops them.

use std::sync::Mutex;
use std::time::Duration;

use hyperbox_cloudflare::{
    Blocker, Cloudflare, Goes, InTheWay, Kept, LaterMail, MailSize, Mailbox, Permission, Planned,
    PlannedRemoval, PlannedUpdate, Reason, Record, Removal, RemovalStep, Stays, Step, Stopped, Why,
};
use serde_json::{Value, json};

use crate::fake::{
    ADDRESS, Call, DOMAIN, Entry, Fake, FakeRule, FakeWorker, State, routing_records,
    sending_records,
};
use crate::{OTHER, assert_whole, complete, plan, set_up, set_up_other, set_up_with};

const NONE: &str = "\"v=DMARC1; p=none;\"";
const REJECT: &str = "\"v=DMARC1; p=reject;\"";

/// A mailbox with some mail, and the records before it.
async fn mailbox() -> (Fake, Mailbox, Vec<Entry>) {
    let fake = Fake::start().await;
    let before = fake.state().dns.clone();
    let mailbox = set_up(&fake.client()).await.unwrap();
    let name = name_of(&fake.state(), ADDRESS);
    fake.state().mail.insert(name, 120);
    fake.state().changes.clear();
    (fake, mailbox, before)
}

fn name_of(state: &State, address: &str) -> String {
    state.mailbox_of(address).unwrap().0.clone()
}

async fn removal(client: &Cloudflare, address: &str) -> Removal {
    match client.plan_removal(address, None).await.unwrap() {
        PlannedRemoval::Removal(plan) => *plan,
        other => panic!("no removal: {other:?}"),
    }
}

async fn remove(client: &Cloudflare, plan: &Removal) -> Result<(), Stopped<RemovalStep>> {
    client.remove(plan, false, &|_, _| {}).await
}

/// Changes the marks of the mailbox.
fn mark(state: &mut State, from: &str, to: &str) {
    let name = name_of(state, ADDRESS);
    for tag in &mut state.workers.get_mut(&name).unwrap().tags {
        *tag = tag.replace(from, to);
    }
}

/// A rule that is on; `None` is the catch-all.
fn rule(to: Option<&str>, action: &str, value: &str) -> FakeRule {
    FakeRule {
        name: "mine".into(),
        enabled: true,
        to: to.map(str::to_owned),
        action: (action.into(), vec![value.into()]),
    }
}

fn stays(part: Kept, why: Why) -> Stays {
    Stays { part, why }
}

/// The records that are in `before` and not in `after`, as a plan shows them.
fn shown(before: &[Entry], after: &[Entry]) -> Vec<(String, String)> {
    let gone = before.iter().filter(|r| !after.contains(r));
    let mut gone: Vec<_> = gone.map(|r| (r.kind.clone(), r.name.clone())).collect();
    gone.sort();
    gone
}

fn kinds(records: &[Record]) -> Vec<(String, String)> {
    let mut all: Vec<_> = records
        .iter()
        .map(|r| (r.kind.clone(), r.name.clone()))
        .collect();
    all.sort();
    all
}

fn gone(state: &State, before: &[Entry]) {
    assert_eq!(state.dns, before);
    assert_eq!(state.buckets, ["photos"]);
    assert_eq!(state.workers.keys().collect::<Vec<_>>(), ["shop"]);
    assert_eq!(state.rules.len(), 1);
    assert!(!state.sending && !state.routing);
    assert_eq!(state.wrong, Vec::<String>::new());
}

#[tokio::test]
async fn a_removal_takes_away_what_the_set_up_made_and_nothing_else() {
    let (fake, mailbox, before) = mailbox().await;
    let client = fake.client();
    let name = name_of(&fake.state(), ADDRESS);
    let planned = client.plan_removal(ADDRESS, Some(&mailbox)).await;
    let Ok(PlannedRemoval::Removal(plan)) = planned else {
        panic!("{planned:?}");
    };
    let mail = MailSize {
        messages: 120,
        bytes: 1200,
        whole: true,
    };
    assert_eq!(
        plan.goes,
        [
            Goes::Rule,
            Goes::Worker { name: name.clone() },
            Goes::Bucket {
                name: name.clone(),
                mail
            },
            Goes::Calendar { events: 0 },
            Goes::Discovery { then: None },
            Goes::Sending,
            Goes::Routing,
            Goes::Dmarc,
        ]
    );
    assert_eq!((&plan.stays[..], &plan.blockers[..]), (&[][..], &[][..]));
    assert_eq!(plan.later_mail, LaterMail::Bounces);
    assert!(!plan.resumes && plan.dmarc_choice.is_none());
    assert!(plan.is_of(&mailbox.session));
    let elsewhere = mailbox.session.replace(".lina.", ".old-account.");
    assert_ne!(elsewhere, mailbox.session);
    assert!(!plan.is_of(&elsewhere));
    let dns = fake.state().dns.clone();
    assert_eq!(kinds(&plan.records), shown(&dns, &before));
    assert_eq!(fake.state().changes, Vec::<String>::new());

    let steps = Mutex::new(Vec::new());
    let hear = |step, left: Option<u64>| {
        if left.is_none() {
            steps.lock().unwrap().push(step);
        }
    };
    client.remove(&plan, false, &hear).await.unwrap();
    assert_eq!(*steps.lock().unwrap(), RemovalStep::ALL);
    gone(&fake.state(), &before);

    // The order: no new mail first, and the marks last.
    let id = format!("id-{}", name.replace("hyperbox", "h"));
    let changes = fake.state().changes.clone();
    let without_ids: Vec<&str> = changes
        .iter()
        .map(|c| {
            let deletes_one = ["rules/", "dns_records/"]
                .iter()
                .find_map(|p| c.find(p).map(|at| at + p.len()));
            deletes_one.map_or(c.as_str(), |end| &c[..end])
        })
        .collect();
    assert_eq!(
        without_ids,
        [
            &format!("PATCH workers/workers/{id}")[..],
            "DELETE email/routing/rules/",
            "DELETE dns_records/",
            "DELETE email/sending/subdomains/1",
            &format!("PATCH workers/workers/{id}"),
            "DELETE email/routing/dns",
            &format!("PATCH workers/workers/{id}"),
            "DELETE dns_records/",
            &format!("PATCH workers/workers/{id}"),
            &format!("POST workers/workers/{id}/versions"),
            &format!("POST workers/scripts/{name}/deployments"),
            &format!("POST workers/scripts/{name}/subdomain"),
            &format!("DELETE r2/buckets/{name}"),
            &format!("DELETE workers/scripts/{name}"),
        ]
    );
    let after = client.plan_removal(ADDRESS, None).await;
    assert_eq!(after, Ok(PlannedRemoval::NoMailbox));
    // The address is free, and another set-up starts from nothing.
    fake.state().refusals = 1;
    let new = crate::plan(&client).await;
    assert!(!new.resumes && new.blockers.is_empty(), "{new:?}");
}

/// Listing them over the API is a thousand calls, and deleting them a million.
#[tokio::test]
async fn a_million_messages_go_without_a_call_for_each() {
    let (fake, mailbox, before) = mailbox().await;
    let client = fake.client();
    {
        let mut state = fake.state();
        let name = name_of(&state, ADDRESS);
        state.mail.insert(name, 1_000_000);
        state.batch = 150_000;
        state.calls.clear();
    }
    let mail_of = |plan: PlannedRemoval| match plan {
        PlannedRemoval::Removal(plan) => plan.goes.iter().find_map(|part| match part {
            Goes::Bucket { mail, .. } => Some(*mail),
            _ => None,
        }),
        _ => None,
    };
    let known = client.plan_removal(ADDRESS, Some(&mailbox)).await;
    let known = mail_of(known.unwrap()).unwrap();
    assert_eq!((known.messages, known.whole), (1_000_000, true));
    // Without the password, or with one that is not right, Hyperbox says that there are more.
    let wrong = Mailbox {
        password: "not-the-password".into(),
        ..mailbox.clone()
    };
    for sign_in in [None, Some(&wrong)] {
        let counted = client.plan_removal(ADDRESS, sign_in).await;
        let counted = mail_of(counted.unwrap()).unwrap();
        assert_eq!((counted.messages, counted.whole), (5000, false));
    }

    let plan = removal(&client, ADDRESS).await;
    let left = Mutex::new(Vec::new());
    let hear = |step, now: Option<u64>| {
        if let Some(now) = now {
            assert_eq!(step, RemovalStep::Mail);
            left.lock().unwrap().push(now);
        }
    };
    client.remove(&plan, false, &hear).await.unwrap();
    let left = left.into_inner().unwrap();
    assert_eq!((left.len(), left[0], left[5]), (6, 850_000, 100_000));
    assert!(left.is_sorted_by(|a, b| a > b));
    gone(&fake.state(), &before);
    let calls = fake.state().calls.len();
    assert!(calls < 150, "{calls}");
}

/// Only the mailbox itself knows its events, and an older one has no calendar.
#[tokio::test]
async fn the_plan_says_how_many_events_go() {
    let (fake, mailbox, before) = mailbox().await;
    let client = fake.client();
    let plan = async |sign_in: Option<&Mailbox>| {
        let planned = client.plan_removal(ADDRESS, sign_in).await;
        let Ok(PlannedRemoval::Removal(plan)) = planned else {
            panic!("no removal: {planned:?}")
        };
        plan
    };
    let events_of = |plan: &Removal| {
        plan.goes.iter().find_map(|part| match part {
            Goes::Calendar { events } => Some(*events),
            _ => None,
        })
    };
    for (version, expected) in [(2, None), (3, Some(12))] {
        fake.state().make_version(version);
        fake.state().events = 12;
        assert_eq!(events_of(&*plan(Some(&mailbox)).await), expected);
        assert_eq!(events_of(&*plan(None).await), None);
    }
    // The number is only for the screen: the removal does not ask for it again.
    let agreed = plan(Some(&mailbox)).await;
    fake.state().events = 13;
    remove(&client, &agreed).await.unwrap();
    gone(&fake.state(), &before);
}

/// The first mailbox has the marks and the record for mail apps.
#[tokio::test]
async fn the_other_mailbox_of_the_domain_works_after_each_removal_in_both_orders() {
    for (first, last) in [(ADDRESS, OTHER), (OTHER, ADDRESS)] {
        let (fake, mailbox, before) = mailbox().await;
        let client = fake.client();
        let other = set_up_other(&client).await;
        let plan = removal(&client, first).await;
        let others = Why::OtherMailboxes {
            addresses: vec![last.into()],
        };
        let is_marked = first == ADDRESS;
        let why = if is_marked { others } else { Why::NotAdded };
        let mut expected = vec![
            stays(Kept::Sending, why.clone()),
            stays(Kept::Routing, why.clone()),
            stays(Kept::Dmarc, why),
        ];
        if is_marked {
            let then = Some(last.to_owned());
            assert!(plan.goes.contains(&Goes::Discovery { then }), "{plan:?}");
        } else {
            expected.insert(0, stays(Kept::Discovery, Why::LeadsElsewhere));
        }
        assert_eq!(plan.stays, expected);
        assert_eq!(plan.dmarc_choice, None);
        remove(&client, &plan).await.unwrap();

        let kept = if last == ADDRESS { &mailbox } else { &other };
        let look = client.plan_update(kept).await;
        assert!(
            matches!(look, Ok(PlannedUpdate::UpToDate { .. })),
            "{look:?}"
        );
        {
            let state = fake.state();
            assert!(state.sending && state.routing && state.dmarc() == [REJECT]);
            let host = kept.session.split('/').nth(2).unwrap();
            let service = state.service_records();
            assert_eq!(service.len(), 1);
            assert_eq!(service[0].content, format!("1 443 {host}"));
            assert_eq!(
                state.added(),
                Some("dmarc-reject+sending+routing+discovery")
            );
        }
        // The last one takes the parts of the domain with it.
        let plan = removal(&client, last).await;
        assert_eq!(plan.stays, []);
        remove(&client, &plan).await.unwrap();
        gone(&fake.state(), &before);
    }
}

#[tokio::test]
async fn without_the_marks_only_the_person_can_say_that_the_policy_goes() {
    for (policy, too) in [(REJECT, false), (REJECT, true), (NONE, true)] {
        let (fake, _, _) = mailbox().await;
        let client = fake.client();
        {
            let mut state = fake.state();
            mark(&mut state, "dmarc-reject+sending+routing+discovery", "");
            let is_policy = |r: &&mut Entry| r.name.starts_with("_dmarc.");
            state.dns.iter_mut().find(is_policy).unwrap().content = policy.into();
        }
        let plan = removal(&client, ADDRESS).await;
        let not_added = [Kept::Sending, Kept::Routing].map(|part| stays(part, Why::NotAdded));
        assert_eq!(plan.stays, not_added);
        // This one leads to the mailbox: it is of no use to anybody else.
        assert!(plan.goes.contains(&Goes::Discovery { then: None }));
        let choice = plan.dmarc_choice.clone().unwrap();
        assert_eq!(format!("\"{}\"", choice.content), policy);
        assert!(!plan.records.contains(&choice));
        client.remove(&plan, too, &|_, _| {}).await.unwrap();
        let state = fake.state();
        assert_eq!(state.dmarc().is_empty(), too);
        assert!(state.sending && state.routing && state.service_records().is_empty());
    }
}

/// Email Routing that goes takes a changed MX record with it, and so the mail of the whole domain.
#[tokio::test]
async fn what_the_person_changed_stays() {
    let (fake, _, _) = mailbox().await;
    let client = fake.client();
    {
        let mut state = fake.state();
        for record in &mut state.dns {
            let of = |kind: &str, name: &str| record.kind == kind && record.name == name;
            if of("MX", DOMAIN) {
                record.content = "mx.example.net".into();
            } else if of("TXT", &format!("cf-bounce.{DOMAIN}")) {
                record.content = "\"v=spf1 -all\"".into();
            } else if of("TXT", &format!("_dmarc.{DOMAIN}")) {
                record.content = "\"v=DMARC1; p=reject; rua=mailto:me@example.com\"".into();
            } else if of("SRV", &format!("_jmap._tcp.{DOMAIN}")) {
                record.content = "1 443 mail.example.net".into();
            }
        }
    }
    let plan = removal(&client, ADDRESS).await;
    let mut expected = vec![stays(Kept::Discovery, Why::LeadsElsewhere)];
    let domain = [Kept::Sending, Kept::Routing, Kept::Dmarc];
    expected.extend(domain.map(|part| stays(part, Why::Changed)));
    assert_eq!(plan.stays, expected);
    assert_eq!((&plan.records[..], &plan.dmarc_choice), (&[][..], &None));
    assert_eq!(plan.later_mail, LaterMail::OtherProvider);
    let dns = fake.state().dns.clone();
    remove(&client, &plan).await.unwrap();
    assert_eq!(fake.state().dns, dns);
    assert!(fake.state().sending && fake.state().routing);
}

#[tokio::test]
async fn the_domain_stays_as_it_is_while_another_rule_is_on() {
    for (rule, addresses, later) in [
        (
            rule(Some("team@example.com"), "forward", "me@example.net"),
            "team@example.com",
            LaterMail::Bounces,
        ),
        (
            rule(None, "forward", "me@example.net"),
            "*@example.com",
            LaterMail::OtherRule,
        ),
        (rule(None, "drop", ""), "*@example.com", LaterMail::Dropped),
        (
            rule(Some(ADDRESS), "forward", "me@example.net"),
            ADDRESS,
            LaterMail::OtherRule,
        ),
    ] {
        let (fake, _, _) = mailbox().await;
        let client = fake.client();
        fake.state().rules.push(rule.clone());
        let dns = fake.state().dns.clone();
        let plan = removal(&client, ADDRESS).await;
        assert_eq!(plan.later_mail, later);
        let why = Why::OtherRules {
            addresses: vec![addresses.into()],
        };
        let domain = [Kept::Sending, Kept::Routing, Kept::Dmarc];
        assert_eq!(plan.stays, domain.map(|part| stays(part, why.clone())));
        remove(&client, &plan).await.unwrap();
        let state = fake.state();
        assert!(state.sending && state.routing && state.rules.contains(&rule));
        assert_eq!(
            state.dns.len(),
            dns.len() - 1,
            "only the record for mail apps"
        );
        assert!(state.service_records().is_empty());
    }
}

/// The person has a Worker that sends, for example the orders of a shop.
#[tokio::test]
async fn the_domain_stays_as_it_is_while_another_worker_can_send() {
    let binding = |senders: Value| {
        let mut binding = json!({ "type": "send_email", "name": "MAIL" });
        if !senders.is_null() {
            binding["allowed_sender_addresses"] = senders;
        }
        binding
    };
    let elsewhere = json!(["orders@example.net"]);
    for (senders, stays_there) in [
        (Value::Null, true),
        (json!([]), true),
        (json!(["orders@example.net", "orders@Example.com"]), true),
        (elsewhere, false),
    ] {
        let (fake, _, before) = mailbox().await;
        let client = fake.client();
        let shop = FakeWorker::bound_to(binding(senders));
        fake.state().workers.insert("shop".into(), shop);
        let plan = removal(&client, ADDRESS).await;
        let why = Why::OtherSenders {
            workers: vec!["shop".into()],
        };
        let domain = [Kept::Sending, Kept::Routing, Kept::Dmarc];
        let expected = domain.map(|part| stays(part, why.clone()));
        assert_eq!(plan.stays, if stays_there { &expected[..] } else { &[] });
        remove(&client, &plan).await.unwrap();
        if stays_there {
            let state = fake.state();
            assert!(state.sending && state.routing && state.dmarc() == [REJECT]);
        } else {
            gone(&fake.state(), &before);
        }
    }
}

/// It sends for its own address only, so it does not need this domain.
#[tokio::test]
async fn a_mailbox_of_another_domain_does_not_keep_the_parts_of_this_one() {
    let (fake, _, _) = mailbox().await;
    let mut other = FakeWorker::bound_to(json!({ "type": "send_email", "name": "EMAIL" }));
    other.tags = FakeWorker::tagged(&["hyperbox-mailbox", "hyperbox-address=me@example.net"]).tags;
    // The name that the address has.
    let name = "hyperbox-mail-71a22e27b7cc";
    fake.state().workers.insert(name.into(), other);
    assert_eq!(removal(&fake.client(), ADDRESS).await.stays, []);
}

/// The removal stopped, and the person then turned the same things on for something else.
#[tokio::test]
async fn what_the_person_makes_after_a_stop_is_not_taken_for_a_part_of_the_mailbox() {
    let (fake, _, _) = mailbox().await;
    let client = fake.client();
    let stops = |state: &mut State| state.no_write = vec![Permission::Workers];
    let done = remove_with(&fake, RemovalStep::Mail, stops).await;
    assert!(done.is_err_and(|stopped| stopped.step == RemovalStep::Mail));
    {
        let mut state = fake.state();
        state.no_write.clear();
        assert!(!state.sending && !state.routing && state.dmarc().is_empty());
        (state.sending, state.routing) = (true, true);
        state.dns.extend(sending_records());
        state.dns.extend(routing_records());
    }
    let plan = removal(&client, ADDRESS).await;
    assert!(plan.resumes);
    let not_added = [Kept::Sending, Kept::Routing].map(|part| stays(part, Why::NotAdded));
    assert_eq!(plan.stays, not_added);
    assert!(plan.dmarc_choice.is_some(), "the person decides");
    remove(&client, &plan).await.unwrap();
    let state = fake.state();
    assert!(state.sending && state.routing && state.dmarc() == [REJECT]);
}

/// The app closed between the end of a part and the end of its mark. The next removal does not give
/// the mark to another mailbox, and takes it back when it starts.
#[tokio::test]
async fn a_mark_without_its_part_goes_when_the_removal_goes_on() {
    let (fake, _, _) = mailbox().await;
    let client = fake.client();
    {
        let mut state = fake.state();
        state.sending = false;
        state.dns.retain(|r| !sending_records().contains(r));
    }
    let stops = |state: &mut State| state.no_write = vec![Permission::RoutingRules];
    remove_with(&fake, RemovalStep::Rule, stops)
        .await
        .unwrap_err();
    assert_eq!(fake.state().added(), Some("routing+discovery"));
    fake.state().no_write.clear();
    remove(&client, &removal(&client, ADDRESS).await)
        .await
        .unwrap();
}

/// The domain moved to another account that has a mailbox for the same address too.
#[tokio::test]
async fn a_mailbox_at_another_address_does_not_get_the_password() {
    let (fake, mailbox, _) = mailbox().await;
    let client = fake.client();
    fake.state().workers_dev = Some("somebody-else".into());
    fake.state().calls.clear();
    let update = client.plan_update(&mailbox).await;
    assert_eq!(update, Ok(PlannedUpdate::OtherMailbox));
    let planned = client.plan_removal(ADDRESS, Some(&mailbox)).await;
    let Ok(PlannedRemoval::Removal(plan)) = planned else {
        panic!("{planned:?}");
    };
    assert!(!plan.is_of(&mailbox.session));
    let state = fake.state();
    let is_api = |c: &Call| c.what.contains(" /client/v4/");
    assert!(state.calls.iter().all(is_api), "{:?}", state.calls);
}

#[tokio::test]
async fn what_is_not_of_the_mailbox_stops_the_removal_before_its_first_change() {
    type Change = fn(&mut State, String);
    type Expected = fn(String) -> InTheWay;
    let cases: [(Change, Expected); 7] = [
        (
            |state, name| {
                state.workers.get_mut(&name).unwrap().used_by = vec!["shop".into()];
            },
            |_| InTheWay::WorkerInUse {
                by: vec!["shop".into()],
            },
        ),
        (
            |state, name| {
                let mut rule = rule(Some("team@example.com"), "worker", &name);
                rule.enabled = false;
                state.rules.push(rule);
            },
            |_| InTheWay::WorkerInUse {
                by: vec!["team@example.com".into()],
            },
        ),
        (
            |state, name| {
                let binding = json!({ "type": "r2_bucket", "name": "X", "bucket_name": name });
                let worker = FakeWorker::bound_to(binding);
                state.workers.insert("backup".into(), worker);
            },
            |_| InTheWay::BucketInUse {
                by: vec!["backup".into()],
            },
        ),
        // Cloudflare's list of what needs the Worker has no routing rules.
        (
            |state, name| {
                let to = Some("info@example.net");
                state.elsewhere =
                    Some(vec![rule(to, "worker", &name), rule(None, "worker", &name)]);
            },
            |_| InTheWay::WorkerInUse {
                by: vec!["*@example.net".into(), "info@example.net".into()],
            },
        ),
        (
            |state, name| state.files.push((name, "mail/archive-2019.mbox".into())),
            |bucket| InTheWay::OtherFiles { bucket },
        ),
        (
            |state, name| state.files.push((name, "a-file".into())),
            |bucket| InTheWay::OtherFiles { bucket },
        ),
        (
            |state, name| state.files.push((name, "photos/1".into())),
            |bucket| InTheWay::OtherFiles { bucket },
        ),
    ];
    for (change, expected) in cases {
        let (fake, _, _) = mailbox().await;
        let client = fake.client();
        let good = removal(&client, ADDRESS).await;
        let name = name_of(&fake.state(), ADDRESS);
        change(&mut fake.state(), name.clone());
        let plan = removal(&client, ADDRESS).await;
        assert_eq!(plan.blockers, [expected(name)]);
        assert!(
            plan.blockers[0]
                .page()
                .starts_with("https://dash.cloudflare.com/")
        );
        let done = remove(&client, &plan).await.unwrap_err();
        assert!(matches!(done.reason, Reason::Failed(_)), "{done:?}");
        // Nor does the plan from before.
        let done = remove(&client, &good).await;
        assert_eq!(done, at(RemovalStep::Check, Reason::Changed));
        assert_eq!(fake.state().changes, Vec::<String>::new());
    }
}

fn at(step: RemovalStep, reason: Reason) -> Result<(), Stopped<RemovalStep>> {
    Err(Stopped { step, reason })
}

/// The removal with a change of the account just as `at` starts.
async fn remove_with(
    fake: &Fake,
    at: RemovalStep,
    change: impl Fn(&mut State) + Send + Sync,
) -> Result<(), Stopped<RemovalStep>> {
    let client = fake.client();
    let plan = removal(&client, ADDRESS).await;
    let hear = |step, left: Option<u64>| {
        if step == at && left.is_none() {
            change(&mut fake.state());
        }
    };
    client.remove(&plan, false, &hear).await
}

#[tokio::test]
async fn a_message_that_came_since_the_plan_does_not_stop_the_removal() {
    let (fake, _, before) = mailbox().await;
    let more = |state: &mut State| {
        let name = name_of(state, ADDRESS);
        *state.mail.get_mut(&name).unwrap() += 1;
    };
    remove_with(&fake, RemovalStep::Check, more).await.unwrap();
    gone(&fake.state(), &before);
}

/// The person makes a rule while the removal runs: the domain is in use again.
#[tokio::test]
async fn a_rule_that_is_new_keeps_the_domain() {
    let (fake, _, _) = mailbox().await;
    let adds = |state: &mut State| {
        let rule = rule(Some("team@example.com"), "forward", "me@example.net");
        state.rules.push(rule);
    };
    let done = remove_with(&fake, RemovalStep::Domain, adds).await;
    assert_eq!(done, at(RemovalStep::Domain, Reason::Changed));
    {
        let state = fake.state();
        assert!(state.sending && state.routing && state.dmarc() == [REJECT]);
        // The mail is still there.
        assert_eq!(state.mail[&name_of(&state, ADDRESS)], 120);
    }
    // A new plan says it, and goes on.
    let client = fake.client();
    let plan = removal(&client, ADDRESS).await;
    assert!(plan.resumes);
    assert_eq!(plan.stays.len(), 3);
    remove(&client, &plan).await.unwrap();
    assert!(fake.state().sending && fake.state().mailbox_of(ADDRESS).is_none());
}

/// The person starts to use a Worker that sends while the removal runs.
#[tokio::test]
async fn a_sender_that_is_new_keeps_the_domain() {
    let (fake, _, _) = mailbox().await;
    let adds = |state: &mut State| {
        let shop = FakeWorker::bound_to(json!({ "type": "send_email", "name": "MAIL" }));
        state.workers.insert("shop".into(), shop);
    };
    let done = remove_with(&fake, RemovalStep::Domain, adds).await;
    assert_eq!(done, at(RemovalStep::Domain, Reason::Changed));
    let state = fake.state();
    assert!(state.sending && state.routing && state.dmarc() == [REJECT]);
}

/// Cloudflare gives a list of Workers that is empty. It does not have the mailbox itself, so it is no
/// proof that the domain has no other one.
#[tokio::test]
async fn a_list_of_workers_that_is_not_whole_deletes_nothing_on_the_domain() {
    let (fake, _, _) = mailbox().await;
    let adds = |state: &mut State| {
        let what = format!(
            "GET /client/v4/accounts/{}/workers/workers",
            "0b".repeat(16)
        );
        let nth = state.calls.iter().filter(|c| c.what == what).count();
        let empty = r#"{"success":true,"result":[]}"#;
        state.garbage = Some((Call { what, nth }, empty.into()));
    };
    let done = remove_with(&fake, RemovalStep::Domain, adds).await;
    assert!(matches!(done, Err(ref s) if s.step == RemovalStep::Domain));
    let state = fake.state();
    assert!(state.sending && state.routing && state.dmarc() == [REJECT]);
}

#[tokio::test]
async fn a_file_that_the_person_puts_in_the_bucket_is_not_deleted() {
    let (fake, _, _) = mailbox().await;
    let adds = |state: &mut State| {
        let name = name_of(state, ADDRESS);
        state.files.push((name, "photos/1".into()));
    };
    let done = remove_with(&fake, RemovalStep::Mail, adds).await;
    assert_eq!(done, at(RemovalStep::Bucket, Reason::Changed));
    assert_eq!(fake.state().files.len(), 1);
    assert!(fake.state().mailbox_of(ADDRESS).is_some(), "the marks stay");
}

#[tokio::test]
async fn a_worker_that_something_needs_since_the_plan_stays() {
    let (fake, _, _) = mailbox().await;
    let uses = |state: &mut State| {
        let name = name_of(state, ADDRESS);
        state.workers.get_mut(&name).unwrap().used_by = vec!["shop".into()];
    };
    let done = remove_with(&fake, RemovalStep::Worker, uses).await;
    assert_eq!(done, at(RemovalStep::Worker, Reason::Changed));
    assert!(fake.state().mailbox_of(ADDRESS).is_some());
}

#[tokio::test]
async fn nothing_but_a_removal_goes_on_with_a_mailbox_that_is_removed() {
    let (fake, mailbox, before) = mailbox().await;
    let client = fake.client();
    let found = complete(&client).await;
    mark(&mut fake.state(), "complete:", "removing:");
    let plan = plan(&client).await;
    assert_eq!(plan.blockers, [Blocker::Removing]);
    assert!(client.set_up(&plan, &|_| {}).await.is_err());
    let password = client.new_password(&found).await;
    assert_eq!(password, Err(Reason::Changed));
    let update = client.plan_update(&mailbox).await;
    assert_eq!(update, Ok(PlannedUpdate::Removing));
    assert_eq!(fake.state().changes, Vec::<String>::new());
    let plan = removal(&client, ADDRESS).await;
    assert!(plan.resumes);
    remove(&client, &plan).await.unwrap();
    gone(&fake.state(), &before);
}

/// A set-up of `ADDRESS` that stopped before it changed the domain.
async fn unfinished(fake: &Fake) {
    let stops = |state: &mut State| state.no_write = Permission::ALL.to_vec();
    set_up_with(fake, Step::Sending, stops).await.unwrap_err();
    fake.state().no_write.clear();
}

/// A set-up that still runs sees that a removal has the mailbox, also when it only starts.
#[tokio::test]
async fn a_removal_stops_a_set_up_that_runs() {
    for step in [Step::Storage, Step::Sending] {
        let fake = Fake::start().await;
        unfinished(&fake).await;
        let removes = |state: &mut State| {
            mark(state, "setting-up:", "removing:x");
            state.changes.clear();
        };
        let done = set_up_with(&fake, step, removes).await;
        let reason = Reason::Changed;
        assert_eq!(done, Err(Stopped { step, reason }));
        assert_eq!(fake.state().changes, Vec::<String>::new());
    }
}

/// Another computer or the person deletes the rule in the same moment.
#[tokio::test(flavor = "multi_thread")]
async fn what_goes_by_itself_is_no_error() {
    let (fake, _, before) = mailbox().await;
    let client = fake.client();
    let plan = removal(&client, ADDRESS).await;
    fake.state().calls.clear();
    fake.state().delay = Some(|path| {
        let is_one = path.contains("/routing/rules/");
        Duration::from_millis(if is_one { 200 } else { 0 })
    });
    let goes = async {
        // The look at the rules in the check, and the one before the deletion.
        let looks = |state: &State| {
            let is_list = |c: &&Call| c.what.ends_with("/routing/rules");
            state.calls.iter().filter(is_list).count()
        };
        while looks(&fake.state()) < 2 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        fake.state().rules.retain(|r| r.to.is_none());
    };
    let (done, ()) = tokio::join!(remove(&client, &plan), goes);
    assert_eq!(done, Ok(()));
    gone(&fake.state(), &before);
}

/// The set-up looked just before the removal wrote its mark, and writes its own over it.
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_whose_mark_is_lost_deletes_nothing() {
    let fake = Fake::start().await;
    unfinished(&fake).await;
    fake.state().slow_mark = Some("setting-up");
    let other = fake.client();
    let other = tokio::spawn(async move { set_up(&other).await });
    while !fake.state().under_way_mark {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let client = fake.client();
    let done = remove(&client, &removal(&client, ADDRESS).await).await;
    assert_eq!(done, at(RemovalStep::Mark, Reason::Changed));
    let mailbox = other.await.unwrap().unwrap();
    assert_whole(&fake.state(), &mailbox);
}

#[tokio::test]
async fn a_set_up_that_stopped_anywhere_can_be_removed() {
    for step in Step::ALL {
        let fake = Fake::start().await;
        let before = fake.state().dns.clone();
        let client = fake.client();
        // Without a permission the set-up stops there.
        let stopped = set_up_with(&fake, step, |state| {
            state.no_write = Permission::ALL.to_vec()
        });
        let done = stopped.await;
        fake.state().no_write.clear();
        if step == Step::Check || step == Step::Storage {
            let nothing = client.plan_removal(ADDRESS, None).await;
            assert_eq!(nothing, Ok(PlannedRemoval::NoMailbox), "{step:?} {done:?}");
            continue;
        }
        let plan = removal(&client, ADDRESS).await;
        remove(&client, &plan).await.unwrap();
        gone(&fake.state(), &before);
    }
}

#[tokio::test]
async fn a_name_without_the_mark_is_not_removed() {
    let (fake, _, _) = mailbox().await;
    mark(&mut fake.state(), "hyperbox-mailbox", "mine");
    let planned = fake.client().plan_removal(ADDRESS, None).await;
    assert_eq!(planned, Ok(PlannedRemoval::NotOurs));
    let page = PlannedRemoval::NotOurs.page().unwrap();
    assert!(page.starts_with("https://dash.cloudflare.com/"), "{page}");
}

#[tokio::test]
async fn each_missing_permission_stops_the_removal_with_its_name() {
    for permission in Permission::ALL {
        if permission == Permission::Zone {
            continue;
        }
        let missing = Reason::Permission(permission);
        let (fake, _, before) = mailbox().await;
        let client = fake.client();
        fake.state().no_read = vec![permission];
        let planned = client.plan_removal(ADDRESS, None).await;
        assert_eq!(planned, Err(missing.clone()));
        fake.state().no_read.clear();
        // A token that can only read.
        fake.state().no_write = vec![permission];
        let plan = removal(&client, ADDRESS).await;
        let done = remove(&client, &plan).await.unwrap_err();
        assert_eq!(done.reason, missing);
        // With the right token it goes on.
        fake.state().no_write.clear();
        let plan = removal(&client, ADDRESS).await;
        remove(&client, &plan).await.unwrap();
        gone(&fake.state(), &before);
    }
}

#[tokio::test]
async fn a_plan_of_a_removal_as_json_has_kinds_and_no_ids() {
    let (fake, _, _) = mailbox().await;
    let client = fake.client();
    set_up_other(&client).await;
    let json = json!(removal(&client, ADDRESS).await);
    assert_eq!(json["later_mail"], "bounces");
    assert_eq!(
        json["goes"][3],
        json!({ "part": "discovery", "then": OTHER })
    );
    let why = json!({ "part": "sending", "why": "other_mailboxes", "addresses": [OTHER] });
    assert_eq!(json["stays"][0], why);
    assert!(json["own"].is_null());
    let Planned::Complete(_) = client.plan(ADDRESS).await.unwrap() else {
        panic!("a plan changed the mailbox");
    };
}
