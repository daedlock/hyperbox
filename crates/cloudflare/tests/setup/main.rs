//! The set-up, the update and the removal against a fake Cloudflare account that keeps state (`fake.rs`).

mod cuts;
mod fake;
mod plans;
mod reads;
mod removals;
mod runs;
mod sign_in;
mod updates;

use std::sync::{Mutex, MutexGuard};

use fake::{ADDRESS, DOMAIN, Fake, State};
use hyperbox_cloudflare::{Cloudflare, Complete, Mailbox, Plan, Planned, Step, Stopped};

/// The plan of a set-up; a mailbox that is complete fails the test.
async fn plan(cloudflare: &Cloudflare) -> Plan {
    match cloudflare.plan(ADDRESS).await.unwrap() {
        Planned::SetUp(plan) => *plan,
        Planned::Complete(_) => panic!("the mailbox is complete"),
    }
}

async fn complete(cloudflare: &Cloudflare) -> Complete {
    match cloudflare.plan(ADDRESS).await.unwrap() {
        Planned::Complete(complete) => complete,
        Planned::SetUp(plan) => panic!("not complete: {plan:?}"),
    }
}

/// Plans and sets up, as the app does after the person agreed.
async fn set_up(cloudflare: &Cloudflare) -> Result<Mailbox, Stopped> {
    let plan = plan(cloudflare).await;
    cloudflare.set_up(&plan, &|_| {}).await
}

/// A second mailbox of the domain.
const OTHER: &str = "you@example.com";

async fn set_up_other(cloudflare: &Cloudflare) -> Mailbox {
    let Planned::SetUp(plan) = cloudflare.plan(OTHER).await.unwrap() else {
        panic!("the mailbox is complete");
    };
    cloudflare.set_up(&plan, &|_| {}).await.unwrap()
}

/// The set-up with a change of the account just as `at` starts.
async fn set_up_with(
    fake: &Fake,
    at: Step,
    change: impl FnOnce(&mut State) + Send,
) -> Result<Mailbox, Stopped> {
    let client = fake.client();
    let plan = plan(&client).await;
    let change = Mutex::new(Some(change));
    let progress = |step| {
        if step == at
            && let Some(change) = change.lock().unwrap().take()
        {
            change(&mut fake.state());
        }
    };
    client.set_up(&plan, &progress).await
}

/// One mailbox that is complete and works with `mailbox`, each record once, nobody else's things
/// touched, and no trace of the test.
fn assert_whole(state: &MutexGuard<'_, State>, mailbox: &Mailbox) {
    let (name, worker) = state.mailbox();
    assert_eq!(worker.versions, 1);
    assert_eq!(worker.password, mailbox.password);
    assert_eq!(worker.address, ADDRESS);
    assert_eq!(&worker.bucket, name);
    assert!(worker.open);
    let is_complete = |t: &String| t.starts_with("hyperbox-state=complete:");
    assert!(worker.tags.iter().any(is_complete), "{:?}", worker.tags);
    let subjects: Vec<&str> = worker.emails.iter().map(|e| e.subject()).collect();
    assert!(
        subjects.iter().all(|s| !s.contains("Hyperbox")),
        "{subjects:?}"
    );
    assert_eq!(state.buckets, ["photos", name]);
    let workers_dev = state.workers_dev.as_ref().unwrap();
    assert_eq!(
        mailbox.session,
        format!("https://{name}.{workers_dev}.workers.dev/.well-known/jmap")
    );

    let mut dns = state.dns.clone();
    dns.sort();
    let before = dns.len();
    dns.dedup();
    assert_eq!(dns.len(), before, "a record is there twice: {dns:?}");
    assert_eq!(state.dmarc().len(), 1);
    assert_eq!(state.service_records().len(), 1);
    let rules: Vec<_> = state.rules.iter().filter(|r| r.to.is_some()).collect();
    assert_eq!(rules.len(), 1, "{rules:?}");
    assert_eq!(rules[0].to.as_deref(), Some(ADDRESS));
    assert_eq!(rules[0].action, ("worker".into(), vec![name.clone()]));

    assert!(state.workers["shop"].tags.is_empty());
    assert!(state.has("A", &format!("www.{DOMAIN}")));
    assert_eq!(state.wrong, Vec::<String>::new());
}
