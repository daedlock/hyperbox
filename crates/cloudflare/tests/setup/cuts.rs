//! The set-up, the update and the removal are cut at every request, before and after the request took
//! effect, and go on from there with nothing but the token (and the password of the mailbox, for an
//! update).
//!
//! Hyperbox makes some reads at the same time, and then the number of a request says nothing. So a
//! whole set-up gives the list of its calls, each named by what it asks for, and each check hits
//! one of them and proves that it did.

use std::time::Duration;

use hyperbox_cloudflare::{
    Cloudflare, Mailbox, Planned, PlannedRemoval, PlannedUpdate, UpdateStep, Updated, built_version,
};
use tokio::task::JoinSet;

use crate::fake::{ADDRESS, Broken, Call, Cut, Entry, Fake, How, State};
use crate::{OTHER, assert_whole, set_up, set_up_other};

/// Plans and sets up until there is a mailbox with a password in hand: what a person does who
/// tries again. Each try is on another computer.
async fn until_there(fake: &Fake) -> Mailbox {
    for _ in 0..3 {
        let client = fake.client();
        match client.plan(ADDRESS).await {
            Ok(Planned::SetUp(plan)) => {
                assert_eq!(plan.blockers, [], "our own work is in the way");
                if let Ok(mailbox) = client.set_up(&plan, &|_| {}).await {
                    return mailbox;
                }
            }
            // The last mark took effect and the set-up could not know: nobody has the password.
            Ok(Planned::Complete(found)) => {
                if let Ok(mailbox) = client.new_password(&found).await {
                    return mailbox;
                }
            }
            Err(_) => {}
        }
        fake.state().cut = None;
    }
    panic!("no mailbox after three tries");
}

/// An account where the set-up has the most to do.
async fn account() -> Fake {
    let fake = Fake::start().await;
    {
        let mut state = fake.state();
        state.workers_dev = None;
        state.bucket_blocked = 1;
        state.add("CNAME", "s1._domainkey", "s1.example.net");
    }
    fake
}

/// The requests of a whole set-up with its plan. `delay` says how long a request
/// with a path is under way.
async fn calls(delay: Option<fn(&str) -> Duration>) -> Vec<Call> {
    let fake = account().await;
    fake.state().delay = delay;
    set_up(&fake.client()).await.unwrap();
    let calls = fake.state().calls.clone();
    assert!(calls.len() > 50, "{calls:?}");
    calls
}

/// Without this, a check could wait for a request that never comes, and another request would never
/// be cut.
#[tokio::test(flavor = "multi_thread")]
async fn the_calls_are_the_same_in_each_order() {
    let long_paths_first = |path: &str| Duration::from_millis(100 - path.len().min(100) as u64);
    let long_paths_last = |path: &str| Duration::from_millis(path.len() as u64);
    let (one, other) = tokio::join!(calls(Some(long_paths_first)), calls(Some(long_paths_last)));
    assert_ne!(one, other);
    let sorted = |mut calls: Vec<Call>| {
        calls.sort();
        calls
    };
    assert_eq!(sorted(one), sorted(other));
}

/// Runs one check for each request, at the same time.
async fn at_every_request<F>(check: impl Fn(Call) -> F)
where
    F: Future<Output = ()> + Send + 'static,
{
    let mut checks = JoinSet::new();
    for at in calls(None).await {
        checks.spawn(check(at));
        if checks.len() > 40 {
            checks.join_next().await.unwrap().unwrap();
        }
    }
    while let Some(done) = checks.join_next().await {
        done.unwrap();
    }
}

async fn cut_and_go_on(cut: Cut) {
    let fake = account().await;
    fake.state().cut = Some(cut.clone());
    let mailbox = until_there(&fake).await;
    let state = fake.state();
    println!("{cut:?}: {} requests", state.calls.len());
    assert!(state.calls.contains(&cut.at), "{cut:?} did not happen");
    assert_whole(&state, &mailbox);
    assert_eq!(state.dmarc(), ["\"v=DMARC1; p=none;\""]);
    assert_eq!(state.added(), Some("dmarc-none+sending+routing+discovery"));
    let (name, dev) = (state.mailbox().0, state.workers_dev.as_ref().unwrap());
    let service = format!("1 443 {name}.{dev}.workers.dev");
    assert_eq!(state.service_records()[0].content, service);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_connection_at_every_request() {
    for after in [false, true] {
        at_every_request(move |at| {
            cut_and_go_on(Cut {
                at,
                after,
                how: How::Close,
                lasting: false,
            })
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_error_at_every_request() {
    for after in [false, true] {
        at_every_request(move |at| {
            cut_and_go_on(Cut {
                at,
                after,
                how: How::Error,
                lasting: false,
            })
        })
        .await;
    }
}

/// The computer goes offline at every request, and stays so until the next try.
#[tokio::test(flavor = "multi_thread")]
async fn no_network_from_every_request_on() {
    at_every_request(|at| {
        cut_and_go_on(Cut {
            at,
            after: true,
            how: How::Close,
            lasting: true,
        })
    })
    .await;
}

/// The app is closed at every request: the future is dropped while the request is under way.
#[tokio::test(flavor = "multi_thread")]
async fn a_set_up_that_is_dropped_at_every_request() {
    at_every_request(|at| async move {
        let fake = account().await;
        let client: Cloudflare = fake.client();
        let reached = async {
            while !fake.state().calls.contains(&at) {
                tokio::task::yield_now().await;
            }
        };
        tokio::select! {
            _ = set_up(&client) => {}
            () = reached => {}
        }
        let mailbox = until_there(&fake).await;
        assert_whole(&fake.state(), &mailbox);
    })
    .await;
}

/// Answers that no server should give: no panic, no change that the plan did not show, and the
/// next try works.
#[tokio::test(flavor = "multi_thread")]
async fn a_strange_answer_at_every_request() {
    const ANSWERS: [&str; 8] = [
        "",
        "null",
        "[]",
        r#"{"success":true}"#,
        r#"{"success":true,"result":[null,1,"x",{}],"result_info":{"total_pages":-1}}"#,
        r#"{"success":true,"result":{"id":"../x","subdomain":"a/b","buckets":[{}],"record":[{}]}}"#,
        r#"{"success":true,"result":[{"id":"..","name":"example.com","status":"active","account":{"id":"/"}}]}"#,
        r#"{"success":true,"result":[],"result_info":{"total_pages":9999999999}}"#,
    ];
    let check = |answer: &'static str| {
        at_every_request(move |at| async move {
            let fake = account().await;
            fake.state().garbage = Some((at.clone(), answer.to_owned()));
            let mailbox = until_there(&fake).await;
            assert!(fake.state().calls.contains(&at), "{at:?} did not happen");
            assert_whole(&fake.state(), &mailbox);
        })
    };
    for two in ANSWERS.chunks(2) {
        tokio::join!(check(two[0]), check(two[1]));
    }
}

/// How a request of an update or a removal ends badly.
#[derive(Debug, Clone, Copy)]
enum End {
    /// It does not come.
    Lost,
    /// It took effect, and nobody hears of it.
    NoAnswer,
    /// As `NoAnswer`, and the network is gone from then on.
    Offline,
    /// The person closes the app.
    Closed,
    /// The answer is this text.
    Strange(&'static str),
}

const ENDS: [End; 8] = [
    End::Lost,
    End::NoAnswer,
    End::Offline,
    End::Closed,
    End::Strange(""),
    End::Strange(r#"{"success":true,"result":null}"#),
    End::Strange(r#"{"success":true,"result":[]}"#),
    End::Strange(
        r#"{"success":true,"result":[{"id":"../x"}],"result_info":{"is_truncated":true}}"#,
    ),
];

/// Runs `check` for each request with each end, many at the same time. With some hundreds, macOS has no
/// buffers left for their connections.
async fn with_each_end<F>(calls: Vec<Call>, check: impl Fn(Call, End) -> F)
where
    F: Future<Output = ()> + Send + 'static,
{
    let mut checks = JoinSet::new();
    for at in calls {
        for end in ENDS {
            checks.spawn(check(at.clone(), end));
            if checks.len() > 60 {
                checks.join_next().await.unwrap().unwrap();
            }
        }
    }
    while let Some(done) = checks.join_next().await {
        done.unwrap();
    }
}

/// Runs `work`, whose request `at` ends in this way.
async fn end_badly(fake: &Fake, at: &Call, end: End, work: impl Future) {
    {
        let mut state = fake.state();
        state.calls.clear();
        let cut = |after, lasting| Cut {
            at: at.clone(),
            after,
            how: How::Close,
            lasting,
        };
        match end {
            End::Lost => state.cut = Some(cut(false, false)),
            End::NoAnswer => state.cut = Some(cut(true, false)),
            End::Offline => state.cut = Some(cut(true, true)),
            End::Closed => {}
            End::Strange(text) => state.garbage = Some((at.clone(), text.into())),
        }
    }
    let closed = async {
        while !matches!(end, End::Closed) || !fake.state().calls.contains(at) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    tokio::select! {
        _ = work => {}
        () = closed => {}
    }
    let mut state = fake.state();
    assert!(state.calls.contains(at), "{at:?} did not happen");
    (state.cut, state.garbage) = (None, None);
}

/// An account with a mailbox of version 1. New code never works when it is `broken`.
async fn old_mailbox(broken: Option<Broken>) -> (State, Mailbox) {
    let fake = Fake::start().await;
    let mailbox = set_up(&fake.client()).await.unwrap();
    let mut state = fake.state().clone();
    state.make_old();
    state.broken = broken.map(|how| (2, how));
    (state, mailbox)
}

/// Plans and updates, as a person who tries. `None` when there is nothing to do or it stopped.
async fn try_update(client: &Cloudflare, mailbox: &Mailbox) -> Option<Updated> {
    match client.plan_update(mailbox).await {
        Ok(PlannedUpdate::Update(plan)) => {
            let done = client.update(&plan, &mailbox.password, &|_: UpdateStep| {});
            done.await.ok()
        }
        _ => None,
    }
}

async fn calls_of_an_update(account: &State, mailbox: &Mailbox) -> Vec<Call> {
    let fake = Fake::start_from(account.clone()).await;
    fake.state().calls.clear();
    try_update(&fake.client(), mailbox).await.unwrap();
    let mut calls = fake.state().calls.clone();
    // How often the new version is asked is a question of time. Each more is as the one before.
    calls.retain(|call| call.nth < 4);
    calls
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_that_ends_at_any_request_goes_on() {
    let (account, mailbox) = old_mailbox(None).await;
    let calls = calls_of_an_update(&account, &mailbox).await;
    with_each_end(calls, |at, end| {
        let (account, mailbox) = (account.clone(), mailbox.clone());
        async move {
            let fake = Fake::start_from(account).await;
            let tags = fake.state().mailbox().1.tags.clone();
            let client = fake.client();
            end_badly(&fake, &at, end, try_update(&client, &mailbox)).await;
            // It is there already, or the next one brings it.
            try_update(&fake.client(), &mailbox).await;
            let now = fake.client().plan_update(&mailbox).await;
            let up_to_date =
                matches!(now, Ok(PlannedUpdate::UpToDate { version }) if version == built_version());
            assert!(up_to_date, "{at:?} {end:?}: {now:?}");
            let state = fake.state();
            let (_, worker) = state.mailbox();
            assert_eq!((&worker.password, &worker.tags), (&mailbox.password, &tags));
            assert_eq!(state.wrong, Vec::<String>::new());
        }
    })
    .await;
}

/// The new version never works. Whatever the first update did, the next one ends on the old version.
async fn finds_the_way_back(broken: Broken) {
    let (account, mailbox) = old_mailbox(Some(broken)).await;
    let calls = calls_of_an_update(&account, &mailbox).await;
    with_each_end(calls, |at, end| {
        let (account, mailbox) = (account.clone(), mailbox.clone());
        async move {
            let fake = Fake::start_from(account).await;
            let old = fake.state().mailbox().1.version().id.clone();
            let client = fake.client();
            end_badly(&fake, &at, end, try_update(&client, &mailbox)).await;
            let done = try_update(&fake.client(), &mailbox).await;
            assert_eq!(done, Some(Updated::WentBack), "{at:?} {end:?}");
            let state = fake.state();
            assert_eq!(state.mailbox().1.version().id, old, "{at:?} {end:?}");
            assert_eq!(state.mailbox().1.password, mailbox.password);
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_that_ends_at_any_request_still_finds_the_way_back() {
    tokio::join!(
        finds_the_way_back(Broken::Silent),
        finds_the_way_back(Broken::NoStore)
    );
}

/// An account with one or two mailboxes and their mail, and the records before them.
async fn mailboxes(two: bool) -> (State, Vec<Entry>) {
    let fake = Fake::start().await;
    let before = fake.state().dns.clone();
    set_up(&fake.client()).await.unwrap();
    if two {
        set_up_other(&fake.client()).await;
    }
    let mut state = fake.state().clone();
    for bucket in state.buckets.iter().filter(|b| *b != "photos") {
        state.mail.insert(bucket.clone(), 12_000);
    }
    state.late_message = true;
    (state, before)
}

/// True when there is no mailbox of `address` any more.
async fn try_removal(client: &Cloudflare, address: &str) -> bool {
    match client.plan_removal(address, None).await {
        Ok(PlannedRemoval::Removal(plan)) => {
            assert_eq!(plan.blockers, []);
            client.remove(&plan, false, &|_, _| {}).await.is_ok()
        }
        Ok(PlannedRemoval::NoMailbox) => true,
        _ => false,
    }
}

async fn removal_that_ends_badly(two: bool, address: &'static str) {
    let (account, before) = mailboxes(two).await;
    let fake = Fake::start_from(account.clone()).await;
    fake.state().calls.clear();
    assert!(try_removal(&fake.client(), address).await);
    let calls = fake.state().calls.clone();
    assert!(calls.len() > 40, "{calls:?}");
    with_each_end(calls, |at, end| {
        let (account, before) = (account.clone(), before.clone());
        async move {
            let fake = Fake::start_from(account).await;
            let what = format!("{at:?} {end:?}");
            let client = fake.client();
            end_badly(&fake, &at, end, try_removal(&client, address)).await;
            assert!(try_removal(&fake.client(), address).await, "{what}");
            if two {
                let other = if address == OTHER { ADDRESS } else { OTHER };
                {
                    let state = fake.state();
                    assert!(state.mailbox_of(address).is_none(), "{what}");
                    let (name, worker) = state.mailbox_of(other).unwrap();
                    assert!(state.sending && state.routing, "{what}");
                    assert_eq!(state.dmarc().len(), 1, "{what}");
                    assert_eq!(state.mail[name], 12_000, "{what}");
                    assert_eq!(&worker.bucket, name);
                    let service = &state.service_records()[0].content;
                    assert!(service.contains(name.as_str()), "{what}: {service}");
                }
                // The last one still knows what Hyperbox added.
                assert!(try_removal(&fake.client(), other).await, "{what}");
            }
            let state = fake.state();
            assert_eq!(state.dns, before, "{what}");
            assert!(!state.sending && !state.routing, "{what}");
            assert_eq!(state.buckets, ["photos"], "{what}");
            assert_eq!(state.workers.keys().collect::<Vec<_>>(), ["shop"], "{what}");
            assert_eq!(state.rules.len(), 1, "{what}");
            assert_eq!(state.wrong, Vec::<String>::new());
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removal_that_ends_at_any_request_goes_on() {
    removal_that_ends_badly(false, ADDRESS).await;
}

/// The first mailbox has the marks and the record, so its removal moves both.
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_that_ends_at_any_request_leaves_the_other_mailbox_whole() {
    removal_that_ends_badly(true, ADDRESS).await;
}
