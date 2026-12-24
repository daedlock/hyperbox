//! Whole updates, and what is no update.

use std::sync::Mutex;
use std::time::Duration;

use hyperbox_cloudflare::{
    Cloudflare, Installed, Mailbox, Permission, PlannedUpdate, Reason, Stopped, UpdatePlan,
    UpdateStep, Updated, built_version, calendar_home, installed_version_routed,
};
use hyperbox_core::contract::Error;
use serde_json::json;

use crate::fake::{ADDRESS, Broken, Call, Fake, FakeWorker, State};
use crate::{complete, plan, set_up};

const OTHER_VERSION: &str = "0d0d0d0d-0d0d-4d0d-8d0d-0d0d0d0d0d0d";

/// A mailbox of version 1, with a binding that the person added.
async fn old_mailbox() -> (Fake, Mailbox) {
    let fake = Fake::start().await;
    let mailbox = set_up(&fake.client()).await.unwrap();
    {
        let mut state = fake.state();
        state.make_old();
        let mine = json!({ "type": "kv_namespace", "name": "MINE", "namespace_id": "1" });
        worker(&mut state).history[0].bindings.push(mine);
        state.changes.clear();
    }
    (fake, mailbox)
}

fn worker(state: &mut State) -> &mut FakeWorker {
    let name = state.mailbox().0.clone();
    state.workers.get_mut(&name).unwrap()
}

async fn planned(client: &Cloudflare, mailbox: &Mailbox) -> PlannedUpdate {
    client.plan_update(mailbox).await.unwrap()
}

async fn update_plan(client: &Cloudflare, mailbox: &Mailbox) -> UpdatePlan {
    match planned(client, mailbox).await {
        PlannedUpdate::Update(plan) => *plan,
        other => panic!("no update: {other:?}"),
    }
}

async fn update(client: &Cloudflare, mailbox: &Mailbox) -> Result<Updated, Stopped<UpdateStep>> {
    let plan = update_plan(client, mailbox).await;
    client.update(&plan, &mailbox.password, &|_| {}).await
}

fn at<T>(step: UpdateStep, reason: Reason) -> Result<T, Stopped<UpdateStep>> {
    Err(Stopped { step, reason })
}

#[tokio::test]
async fn an_update_changes_the_code_and_nothing_else() {
    let (fake, mailbox) = old_mailbox().await;
    let client = fake.client();
    let before = {
        let state = fake.state();
        let tags = state.mailbox().1.tags.clone();
        (tags, state.dns.clone(), state.rules.clone())
    };
    let plan = update_plan(&client, &mailbox).await;
    assert_eq!((plan.now, plan.then), (Some(1), built_version()));
    assert_eq!(plan.session, mailbox.session);
    assert_eq!(fake.state().changes, Vec::<String>::new());

    let steps = Mutex::new(Vec::new());
    let hear = |step| steps.lock().unwrap().push(step);
    let done = client.update(&plan, &mailbox.password, &hear).await;
    let version = built_version();
    assert_eq!(done, Ok(Updated::Done { version }));
    let expected = [UpdateStep::Check, UpdateStep::Upload, UpdateStep::Answer];
    assert_eq!(*steps.lock().unwrap(), expected);
    {
        let state = fake.state();
        let (name, worker) = state.mailbox();
        let id = format!("id-{}", name.replace("hyperbox", "h"));
        assert_eq!(
            state.changes,
            [
                format!("POST workers/workers/{id}/versions"),
                format!("POST workers/scripts/{name}/deployments"),
            ]
        );
        assert_eq!(worker.version().code, version);
        assert_eq!(worker.password, mailbox.password);
        // The same bindings, also the one of the person.
        let sorted = |at: usize| {
            let mut all = worker.history[at].bindings.clone();
            all.sort_by_key(|b| b["name"].to_string());
            all
        };
        assert_eq!(sorted(1), sorted(0));
        assert_eq!(sorted(0).len(), 6);
        let after = (worker.tags.clone(), state.dns.clone(), state.rules.clone());
        assert_eq!(after, before);
    }
    let now = planned(&client, &mailbox).await;
    assert_eq!(now, PlannedUpdate::UpToDate { version });
}

#[tokio::test]
async fn a_version_that_does_not_work_goes_back_to_the_one_before() {
    for broken in [Broken::Silent, Broken::NoStore] {
        let (fake, mailbox) = old_mailbox().await;
        let client = fake.client();
        fake.state().broken = Some((2, broken));
        let plan = update_plan(&client, &mailbox).await;
        let steps = Mutex::new(Vec::new());
        let hear = |step| steps.lock().unwrap().push(step);
        let done = client.update(&plan, &mailbox.password, &hear).await;
        assert_eq!(done, Ok(Updated::WentBack));
        assert_eq!(steps.lock().unwrap().last(), Some(&UpdateStep::Back));
        assert_eq!(fake.state().mailbox().1.used, 0);
        // When the reason is gone, the same update works.
        fake.state().broken = None;
        let done = update(&client, &mailbox).await;
        assert!(matches!(done, Ok(Updated::Done { .. })), "{done:?}");
    }
}

/// Cloudflare changes the code of a Worker in one place after the other.
#[tokio::test]
async fn an_update_is_done_only_when_no_old_code_answers() {
    let (fake, mailbox) = old_mailbox().await;
    let client = fake.client();
    fake.state().old_answers = 9;
    let done = update(&client, &mailbox).await;
    assert!(matches!(done, Ok(Updated::Done { .. })), "{done:?}");
    assert_eq!(fake.state().old_answers, 0);
}

/// The person asks for a new password after an update that went back, and after one that was uploaded
/// by hand and is not in use.
#[tokio::test]
async fn a_new_password_after_an_update_that_went_back_keeps_the_version_that_works() {
    let (fake, mailbox) = old_mailbox().await;
    let client = fake.client();
    fake.state().broken = Some((2, Broken::NoStore));
    let done = update(&client, &mailbox).await;
    assert_eq!(done, Ok(Updated::WentBack));
    let found = complete(&client).await;
    let renewed = client.new_password(&found).await.unwrap();
    assert_ne!(renewed.password, mailbox.password);
    {
        let state = fake.state();
        let version = state.mailbox().1.version();
        assert_eq!(version.code, 1);
        assert!(version.bindings.iter().any(|b| b["name"] == "MINE"));
    }
    // The mailbox works with it, and a later version comes as before.
    fake.state().broken = None;
    let done = update(&client, &renewed).await;
    assert!(matches!(done, Ok(Updated::Done { .. })), "{done:?}");
}

/// The store does not open, and nothing says that a better version ran before.
#[tokio::test]
async fn newer_code_can_repair_a_mailbox_without_a_way_back() {
    let (fake, mailbox) = old_mailbox().await;
    let client = fake.client();
    let broken = Some((1, Broken::NoStore));
    fake.state().broken = broken;
    let plan = update_plan(&client, &mailbox).await;
    assert_eq!(plan.now, None);
    let repairs = |step| {
        if step == UpdateStep::Upload {
            fake.state().broken = None;
        }
    };
    let done = client.update(&plan, &mailbox.password, &repairs).await;
    assert!(matches!(done, Ok(Updated::Done { .. })), "{done:?}");
    // The same code again repairs nothing.
    fake.state().broken = broken;
    worker(&mut fake.state()).history[1].annotations = json!(null);
    let now = planned(&client, &mailbox).await;
    assert_eq!(now, PlannedUpdate::NotAnswering);
}

/// This computer has an old password, or cannot reach the mailbox. That is no reason to put the version
/// before in the place of one that works.
#[tokio::test]
async fn a_mailbox_that_works_for_others_does_not_go_back() {
    let (fake, mailbox) = old_mailbox().await;
    let client = fake.client();
    let done = update(&client, &mailbox).await;
    assert!(matches!(done, Ok(Updated::Done { .. })), "{done:?}");
    fake.state().changes.clear();
    let old = Mailbox {
        password: "an-old-password".into(),
        ..mailbox.clone()
    };
    assert_eq!(planned(&client, &old).await, PlannedUpdate::NotAnswering);
    fake.state().broken = Some((1, Broken::Blocked));
    let now = planned(&client, &mailbox).await;
    assert_eq!(now, PlannedUpdate::NotAnswering);
    assert!(fake.state().changes.is_empty());
    // A Worker that fails is a reason.
    fake.state().broken = Some((2, Broken::Silent));
    assert_eq!(update_plan(&client, &mailbox).await.now, None);
}

/// Nobody answers at all, also not the version before.
#[tokio::test]
async fn an_update_that_cannot_prove_the_way_back_says_so() {
    let (fake, mailbox) = old_mailbox().await;
    let client = fake.client();
    let plan = update_plan(&client, &mailbox).await;
    let breaks = |step| {
        if step == UpdateStep::Answer {
            fake.state().broken = Some((1, Broken::Silent));
        }
    };
    let done = client.update(&plan, &mailbox.password, &breaks).await;
    assert_eq!(done, at(UpdateStep::Back, Reason::NotReady { last: None }));
    assert_eq!(fake.state().mailbox().1.used, 0);
}

#[tokio::test]
async fn only_a_complete_mailbox_that_answers_is_updated() {
    let fake = Fake::start().await;
    let client = fake.client();
    let nobody = Mailbox {
        address: ADDRESS.into(),
        session: "https://example.com/.well-known/jmap".into(),
        password: "a-password".into(),
        version: None,
    };
    assert_eq!(planned(&client, &nobody).await, PlannedUpdate::NoMailbox);

    let mailbox = set_up(&client).await.unwrap();
    fake.state().make_old();
    let wrong = Mailbox {
        password: nobody.password,
        ..mailbox.clone()
    };
    assert_eq!(planned(&client, &wrong).await, PlannedUpdate::NotAnswering);

    let tags = fake.state().mailbox().1.tags.clone();
    for (from, to, expected) in [
        ("hyperbox-mailbox", "mine", PlannedUpdate::NotOurs),
        ("complete:", "setting-up:", PlannedUpdate::Unfinished),
        ("complete:", "removing:", PlannedUpdate::Removing),
    ] {
        worker(&mut fake.state()).tags = tags.iter().map(|t| t.replace(from, to)).collect();
        assert_eq!(planned(&client, &mailbox).await, expected);
    }
    let page = PlannedUpdate::NotOurs.page().unwrap();
    assert!(page.starts_with("https://dash.cloudflare.com/"), "{page}");
    assert_eq!(PlannedUpdate::TwoVersions.page(), Some(page));
    assert_eq!(PlannedUpdate::NotAnswering.page(), None);
    worker(&mut fake.state()).tags = tags;
    worker(&mut fake.state()).shares = true;
    let shares = planned(&client, &mailbox).await;
    assert_eq!(shares, PlannedUpdate::TwoVersions);
    worker(&mut fake.state()).shares = false;

    // A newer Hyperbox was here. Its version stays, also when it does not work.
    worker(&mut fake.state()).history[0].code = 99;
    let newer = PlannedUpdate::UpToDate { version: 99 };
    assert_eq!(planned(&client, &mailbox).await, newer);
    fake.state().broken = Some((99, Broken::NoStore));
    assert_eq!(planned(&client, &mailbox).await, newer);
}

#[tokio::test]
async fn an_old_plan_of_an_update_changes_nothing() {
    let (fake, mailbox) = old_mailbox().await;
    let client = fake.client();
    let plan = update_plan(&client, &mailbox).await;
    update(&client, &mailbox).await.unwrap();
    fake.state().changes.clear();
    let done = client.update(&plan, &mailbox.password, &|_| {}).await;
    assert_eq!(done, at(UpdateStep::Check, Reason::Changed));

    // Between the look and the upload a removal began, or another version came.
    let removes = |worker: &mut FakeWorker| {
        for tag in &mut worker.tags {
            *tag = tag.replace("complete:", "removing:");
        }
    };
    let deploys = |worker: &mut FakeWorker| {
        let mut other = worker.history[0].clone();
        other.id = OTHER_VERSION.into();
        worker.history.push(other);
        worker.used = 1;
    };
    for change in [&removes as &(dyn Fn(&mut FakeWorker) + Sync), &deploys] {
        let (fake, mailbox) = old_mailbox().await;
        let client = fake.client();
        let plan = update_plan(&client, &mailbox).await;
        let hear = |step| {
            if step == UpdateStep::Upload {
                change(worker(&mut fake.state()));
            }
        };
        let done = client.update(&plan, &mailbox.password, &hear).await;
        assert_eq!(done, at(UpdateStep::Upload, Reason::Changed));
        assert_eq!(fake.state().changes, Vec::<String>::new());
    }
}

/// The new version does not work, and somebody put another one in use since.
#[tokio::test]
async fn an_update_does_not_go_back_over_a_version_that_is_not_its_own() {
    let (fake, mailbox) = old_mailbox().await;
    let client = fake.client();
    let plan = update_plan(&client, &mailbox).await;
    let deploys = |step| {
        if step == UpdateStep::Answer {
            let mut state = fake.state();
            state.broken = Some((2, Broken::Silent));
            let worker = worker(&mut state);
            let mut other = worker.history[1].clone();
            other.id = OTHER_VERSION.into();
            worker.history.push(other);
            worker.used = 2;
        }
    };
    let done = client.update(&plan, &mailbox.password, &deploys).await;
    assert_eq!(done, at(UpdateStep::Back, Reason::Changed));
    assert_eq!(fake.state().mailbox().1.version().id, OTHER_VERSION);
}

/// Both upload the same code, or one sees that the other did.
#[tokio::test(flavor = "multi_thread")]
async fn two_updates_at_once_end_with_one_mailbox_that_works() {
    let (fake, mailbox) = old_mailbox().await;
    let clients = (fake.client(), fake.client());
    let (one, two) = tokio::join!(update(&clients.0, &mailbox), update(&clients.1, &mailbox));
    let is_done = |r: &Result<Updated, _>| matches!(r, Ok(Updated::Done { .. }));
    assert!(is_done(&one) || is_done(&two), "{one:?} {two:?}");
    for end in [one, two] {
        let changed = matches!(&end, Err(s) if s.reason == Reason::Changed);
        assert!(is_done(&end) || changed, "{end:?}");
    }
    let now = planned(&clients.0, &mailbox).await;
    assert!(matches!(now, PlannedUpdate::UpToDate { .. }), "{now:?}");
}

/// Another computer gives the mailbox a new password while the new code is on its way. Without care
/// the update would bring the old one back, and the person would have one that opens nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_password_during_an_update_stays() {
    let (fake, mailbox) = old_mailbox().await;
    let client = fake.client();
    let plan = update_plan(&client, &mailbox).await;
    let other = fake.client();
    let found = complete(&other).await;
    // The looks before the upload are over when it is on its way.
    fake.state().delay = Some(|path| {
        let is_upload = path.ends_with("/versions");
        Duration::from_millis(if is_upload { 300 } else { 0 })
    });
    let changes = async {
        let is_last_look = |c: &Call| c.what.ends_with("/versions/latest");
        while !fake.state().calls.iter().any(is_last_look) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        other.new_password(&found).await.unwrap()
    };
    let (done, renewed) = tokio::join!(client.update(&plan, &mailbox.password, &|_| {}), changes);
    assert_ne!(renewed.password, mailbox.password);
    assert_eq!(done, at(UpdateStep::Upload, Reason::Changed));
    assert_eq!(fake.state().mailbox().1.password, renewed.password);
    let done = update(&client, &renewed).await;
    assert!(matches!(done, Ok(Updated::Done { .. })), "{done:?}");
    assert_eq!(fake.state().mailbox().1.password, renewed.password);
}

/// The new password comes between the last look and the change of the version. Cloudflare then refuses
/// the version with the old one.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_password_in_the_last_moment_before_an_update_stays() {
    let (fake, mailbox) = old_mailbox().await;
    let client = fake.client();
    let plan = update_plan(&client, &mailbox).await;
    fake.state().calls.clear();
    fake.state().delay = Some(|path| {
        let is_one = path.ends_with("/deployments");
        Duration::from_millis(if is_one { 200 } else { 0 })
    });
    let changes = async {
        // The looks of the check, before the upload and after it.
        let looks = |state: &State| {
            let is_look = |c: &&Call| c.what.ends_with("/deployments");
            state.calls.iter().filter(is_look).count()
        };
        while looks(&fake.state()) < 3 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let mut state = fake.state();
        let worker = worker(&mut state);
        let mut renewed = worker.history[0].clone();
        renewed.id = OTHER_VERSION.into();
        for binding in &mut renewed.bindings {
            if binding["name"] == "MAILBOX_PASSWORD" {
                binding["text"] = json!("the-new-password");
            }
        }
        worker.history.push(renewed);
        (worker.used, worker.password) = (2, "the-new-password".into());
    };
    let (done, ()) = tokio::join!(client.update(&plan, &mailbox.password, &|_| {}), changes);
    assert_eq!(done, at(UpdateStep::Upload, Reason::Changed));
    assert_eq!(fake.state().mailbox().1.version().id, OTHER_VERSION);
}

/// The person uploaded a version by hand and did not put it in use.
#[tokio::test]
async fn an_update_copies_the_version_that_is_in_use() {
    let (fake, mailbox) = old_mailbox().await;
    {
        let mut state = fake.state();
        let worker = worker(&mut state);
        let mut mine = worker.history[0].clone();
        mine.id = OTHER_VERSION.into();
        mine.bindings.retain(|b| b["name"] != "MINE");
        worker.history.push(mine);
    }
    let done = update(&fake.client(), &mailbox).await;
    assert!(matches!(done, Ok(Updated::Done { .. })), "{done:?}");
    let state = fake.state();
    let bindings = &state.mailbox().1.version().bindings;
    assert!(bindings.iter().any(|b| b["name"] == "MINE"));
}

#[tokio::test]
async fn an_update_names_the_permission_that_is_missing() {
    let (fake, mailbox) = old_mailbox().await;
    let client = fake.client();
    fake.state().no_write = vec![Permission::Workers];
    let done = update(&client, &mailbox).await;
    let missing = Reason::Permission(Permission::Workers);
    assert_eq!(done, at(UpdateStep::Upload, missing.clone()));
    fake.state().no_read = vec![Permission::Workers];
    assert_eq!(client.plan_update(&mailbox).await, Err(missing));
    // The token of another account does not open the domain.
    let elsewhere = Mailbox {
        address: "me@example.org".into(),
        ..mailbox
    };
    let other = client.plan_update(&elsewhere).await;
    assert!(matches!(other, Err(Reason::Failed(Error::NotFound(_)))));
}

#[tokio::test]
async fn the_version_of_a_mailbox_is_known_without_a_token() {
    let (fake, mailbox) = old_mailbox().await;
    fake.state().calls.clear();
    let ask = |session: String, password: String| {
        let origin = fake.origin.clone();
        async move { installed_version_routed(&origin, &session, ADDRESS, &password).await }
    };
    let (session, password) = (mailbox.session.clone(), mailbox.password.clone());
    let installed = |version, works| Some(Installed { version, works });
    assert_eq!(
        ask(session.clone(), password.clone()).await,
        installed(1, true)
    );
    assert_eq!(ask(session.clone(), "another".into()).await, None);
    assert_eq!(fake.state().calls.len(), 2);
    // Another server gets no request, and so no password.
    let other = "https://example.net/.well-known/jmap".to_owned();
    assert_eq!(ask(other, password.clone()).await, None);
    assert_eq!(fake.state().calls.len(), 2);
    // An update was interrupted, and its version cannot open the mail.
    update(&fake.client(), &mailbox).await.unwrap();
    let new = built_version();
    let now = ask(session.clone(), password.clone()).await;
    assert_eq!(now, installed(new, true));
    fake.state().broken = Some((new, Broken::NoStore));
    assert_eq!(ask(session, password).await, installed(new, false));
    assert_eq!(fake.state().wrong, Vec::<String>::new());
}

#[tokio::test]
async fn only_a_mailbox_of_version_3_has_a_calendar() {
    let (_fake, mailbox) = old_mailbox().await;
    let host = mailbox.session.strip_suffix("/.well-known/jmap").unwrap();
    let home = Some(format!("{host}/dav/calendars/"));
    for (version, expected) in [(1, None), (2, None), (3, home.clone()), (4, home)] {
        assert_eq!(calendar_home(&mailbox.session, version), expected);
    }
    // Another server of the person, whatever it says.
    let other = "https://jmap.example.net/.well-known/jmap";
    assert_eq!(calendar_home(other, 3), None);
}

/// A mailbox whose set-up is not complete goes on with the set-up, not with an update.
#[tokio::test]
async fn an_unfinished_set_up_is_still_a_set_up() {
    let (fake, _) = old_mailbox().await;
    for tag in &mut worker(&mut fake.state()).tags {
        *tag = tag.replace("complete:", "setting-up:");
    }
    assert!(plan(&fake.client()).await.resumes);
}
