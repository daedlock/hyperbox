//! Whole set-ups.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use hyperbox_cloudflare::{
    Blocker, Permission, Planned, Reason, Record, Step, Stopped, Taken, Warning, What,
    built_version,
};
use hyperbox_core::contract::Error;

use crate::fake::{
    ADDRESS, Cut, DOMAIN, Fake, FakeWorker, How, State, routing_records, sending_records, stranger,
};
use crate::{assert_whole, complete, plan, set_up, set_up_with};

#[tokio::test]
async fn an_empty_account_gets_a_mailbox_that_works() {
    let fake = Fake::start().await;
    let client = fake.client();
    let before = fake.state().dns.clone();
    let plan = plan(&client).await;
    assert!(!plan.resumes && plan.blockers.is_empty());
    assert_eq!(plan.warnings, [Warning::StrictPolicy]);
    assert!(plan.parts[1..].iter().all(|p| !p.exists), "{plan:?}");

    let steps = Mutex::new(Vec::new());
    let mailbox = client
        .set_up(&plan, &|step| steps.lock().unwrap().push(step))
        .await
        .unwrap();
    assert_eq!(*steps.lock().unwrap(), Step::ALL);
    assert_eq!(mailbox.password.len(), 32);
    assert_eq!(mailbox.version, Some(built_version()));
    assert_whole(&fake.state(), &mailbox);

    // The order, and nothing more: the rule comes when all the rest is there.
    let name = fake.state().mailbox().0.clone();
    let id = format!("id-{}", name.replace("hyperbox", "h"));
    assert_eq!(
        fake.state().changes,
        [
            "POST workers/workers".to_owned(),
            "POST r2/buckets".into(),
            format!("POST workers/workers/{id}/versions"),
            format!("POST workers/scripts/{name}/subdomain"),
            // Each mark comes just before its change.
            format!("PATCH workers/workers/{id}"),
            "POST email/sending/subdomains".into(),
            format!("PATCH workers/workers/{id}"),
            "POST email/routing/dns".into(),
            "POST email/routing/rules".into(),
            // The record that leads to the mailbox comes when the mailbox gets its mail.
            format!("PATCH workers/workers/{id}"),
            "POST dns_records".into(),
            format!("PATCH workers/workers/{id}"),
        ]
    );
    // The plan showed each record that is new, and only those.
    let new: Vec<_> = fake.state().dns[before.len()..].to_vec();
    assert_eq!(new.len(), plan.records.len());
    for record in new {
        let shown =
            |r: &&hyperbox_cloudflare::Record| r.kind == record.kind && r.name == record.name;
        assert!(plan.records.iter().any(|r| shown(&r)), "{record:?}");
    }
    // The priority, weight and port, and the host that the app signs in to.
    let service = fake.state().service_records()[0].clone();
    let host = mailbox.session.split('/').nth(2).unwrap();
    assert_eq!((service.kind.as_str(), service.priority), ("SRV", Some(0)));
    assert_eq!(service.content, format!("1 443 {host}"));
    let state = fake.state();
    let tags = &state.mailbox().1.tags;
    assert_eq!(tags.len(), 4, "{tags:?}");
    assert_eq!(
        tags[..2],
        ["hyperbox-mailbox", "hyperbox-address=me@example.com"]
    );
    assert_eq!(
        state.added(),
        Some("dmarc-reject+sending+routing+discovery")
    );
}

#[tokio::test]
async fn names_that_are_public_do_not_show_the_address() {
    let fake = Fake::start().await;
    let mailbox = set_up(&fake.client()).await.unwrap();
    let host = mailbox.session.split('/').nth(2).unwrap().to_owned();
    assert!(!host.contains("me.") && !host.contains("example"), "{host}");
    // Nor does anything that is printed show the password.
    assert!(!format!("{mailbox:?}").contains(&mailbox.password));
}

/// The first one looked, and its last mark is on its way while the second one starts.
#[tokio::test(flavor = "multi_thread")]
async fn a_last_mark_that_is_on_its_way_still_saves_the_password() {
    let fake = Fake::start().await;
    fake.state().slow_mark = Some("complete");
    let first = fake.client();
    let first = tokio::spawn(async move { set_up(&first).await });
    while !fake.state().under_way_mark {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let second = set_up(&fake.client()).await;
    let mailbox = first.await.unwrap().unwrap();
    assert_eq!(second, Err(at(Step::Worker, Reason::Changed)));
    assert_whole(&fake.state(), &mailbox);
}

/// The second one looked, and its first mark is on its way while the first one completes.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_mark_that_goes_over_the_last_one_stops_the_older_set_up() {
    let fake = Arc::new(Fake::start().await);
    let first = fake.client();
    let agreed = plan(&first).await;
    let overtakes = Mutex::new(None);
    let progress = |step| {
        if step == Step::Finish {
            let second_fake = Arc::clone(&fake);
            let second = fake.client();
            *overtakes.lock().unwrap() = Some(tokio::spawn(async move {
                let agreed = plan(&second).await;
                second_fake.state().slow_mark = Some("setting-up");
                second.set_up(&agreed, &|_| {}).await
            }));
            tokio::task::block_in_place(|| {
                while !fake.state().under_way_mark {
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
        }
    };
    let stopped = first.set_up(&agreed, &progress).await;
    assert_eq!(stopped, Err(at(Step::Finish, Reason::Changed)));
    let overtakes = overtakes.lock().unwrap().take().unwrap();
    let mailbox = overtakes.await.unwrap().unwrap();
    assert_whole(&fake.state(), &mailbox);
}

#[tokio::test]
async fn a_complete_mailbox_is_left_as_it_is_and_gets_a_new_password_only_when_asked() {
    let fake = Fake::start().await;
    let old = set_up(&fake.client()).await.unwrap();
    let changes = fake.state().changes.len();

    // Another computer.
    let client = fake.client();
    let found = complete(&client).await;
    assert_eq!(found.session, old.session);
    assert_eq!(fake.state().changes.len(), changes);
    assert_eq!(fake.state().mailbox().1.password, old.password);

    let new = client.new_password(&found).await.unwrap();
    assert_ne!(new.password, old.password);
    assert_whole(&fake.state(), &new);
    assert_eq!(fake.state().changes.len(), changes + 1);

    // A mailbox that is no longer there gets none.
    fake.state().workers.clear();
    assert_eq!(client.new_password(&found).await, Err(Reason::Changed));
    assert_eq!(fake.state().changes.len(), changes + 1);
}

#[tokio::test]
async fn an_old_plan_of_a_mailbox_that_is_complete_now_changes_nothing() {
    let fake = Fake::start().await;
    let slow = fake.client();
    let agreed = plan(&slow).await;
    let mailbox = set_up(&fake.client()).await.unwrap();
    let stopped = slow.set_up(&agreed, &|_| {}).await.unwrap_err();
    assert_eq!(stopped, at(Step::Check, Reason::Changed));
    assert_whole(&fake.state(), &mailbox);
}

fn at(step: Step, reason: Reason) -> Stopped {
    Stopped { step, reason }
}

#[tokio::test]
async fn an_account_without_a_workers_dev_name_gets_the_one_that_the_plan_shows() {
    let fake = Fake::start().await;
    fake.state().workers_dev = None;
    let client = fake.client();
    let plan = plan(&client).await;
    assert!(!plan.parts[0].exists);
    let mailbox = client.set_up(&plan, &|_| {}).await.unwrap();
    assert_whole(&fake.state(), &mailbox);
    let made = fake.state().workers_dev.clone().unwrap();
    let shown = serde_json::to_value(&plan).unwrap()["parts"][0]["name"].clone();
    assert_eq!(shown, made.as_str());
}

#[tokio::test]
async fn a_domain_that_sends_and_receives_already_keeps_its_records() {
    let fake = Fake::start().await;
    {
        let mut state = fake.state();
        state.dns.extend(sending_records());
        state.dns.extend(routing_records());
        (state.sending, state.routing) = (true, true);
    }
    let before = fake.state().dns.clone();
    let client = fake.client();
    let plan = plan(&client).await;
    assert_eq!(kinds(&plan.records), ["SRV"]);
    let mailbox = client.set_up(&plan, &|_| {}).await.unwrap();
    assert_whole(&fake.state(), &mailbox);
    assert_eq!(fake.state().dns[..before.len()], before);
    assert_eq!(fake.state().dns.len(), before.len() + 1);
    // A removal later leaves them too.
    assert_eq!(fake.state().added(), Some("discovery"));
}

fn kinds(records: &[Record]) -> Vec<&str> {
    records.iter().map(|r| r.kind.as_str()).collect()
}

/// The domain has a JMAP service already, or its services are at another DNS service.
#[tokio::test]
async fn a_record_that_leads_to_another_mailbox_stays_and_gets_none_beside_it() {
    for (kind, name, content) in [
        ("SRV", "_jmap._tcp", "5 443 jmap.example.net"),
        ("CNAME", "_jmap._tcp", "jmap.example.net"),
        ("TXT", "_jmap._tcp", "\"nothing here\""),
        ("NS", "_tcp", "ns1.example.net"),
    ] {
        let fake = Fake::start().await;
        fake.state().add(kind, name, content);
        let before = fake.state().dns.clone();
        let client = fake.client();
        let agreed = plan(&client).await;
        assert!(!kinds(&agreed.records).contains(&"SRV"), "{kind}");
        assert!(!agreed.parts.iter().any(|p| p.what == What::Discovery));
        client.set_up(&agreed, &|_| {}).await.unwrap();
        let state = fake.state();
        assert_eq!(state.dns[..before.len()], before);
        assert_eq!(
            state.service_records().len(),
            usize::from(name == "_jmap._tcp")
        );
        assert_eq!(state.added(), Some("dmarc-reject+sending+routing"));
    }
}

#[tokio::test]
async fn a_record_that_the_plan_did_not_show_is_not_added() {
    let service = |s: &mut State| s.add("SRV", "_jmap._tcp", "5 443 jmap.example.net");
    // One came while the set-up ran: it stays, and Hyperbox adds none.
    let came = Fake::start().await;
    let mailbox = set_up_with(&came, Step::Discovery, service).await.unwrap();
    assert_whole(&came.state(), &mailbox);
    assert_eq!(
        came.state().service_records()[0].content,
        "5 443 jmap.example.net"
    );
    assert_eq!(came.state().added(), Some("dmarc-reject+sending+routing"));

    // One went.
    let went = Fake::start().await;
    service(&mut went.state());
    let goes = |s: &mut State| s.dns.retain(|r| r.kind != "SRV");
    let stopped = set_up_with(&went, Step::Discovery, goes).await.unwrap_err();
    assert_eq!(stopped, at(Step::Discovery, Reason::Changed));
    assert!(went.state().service_records().is_empty());
}

/// Turns Email Sending and Email Routing on in the dashboard, and adds the record that leads to the
/// mailbox.
fn by_hand(state: &mut State) {
    state.dns.extend(sending_records());
    state.dns.extend(routing_records());
    (state.sending, state.routing) = (true, true);
    let host = format!("{}.lina.workers.dev", crate::plans::NAME);
    state.add("SRV", "_jmap._tcp", &format!("1 443 {host}"));
}

/// A removal takes away what the marks say: what the person made must have none.
#[tokio::test]
async fn what_the_person_adds_between_two_set_ups_or_during_one_has_no_mark() {
    let between = Fake::start().await;
    between.state().no_write = vec![Permission::Storage];
    let stopped = set_up(&between.client()).await.unwrap_err();
    assert_eq!(stopped.step, Step::Storage);
    by_hand(&mut between.state());
    between.state().no_write.clear();
    let mailbox = set_up(&between.client()).await.unwrap();
    assert_whole(&between.state(), &mailbox);
    assert_eq!(between.state().added(), None);

    let during = Fake::start().await;
    let mailbox = set_up_with(&during, Step::Answer, by_hand).await.unwrap();
    assert_whole(&during.state(), &mailbox);
    assert_eq!(during.state().added(), None);

    // Cloudflare refused, and the person did it without Hyperbox.
    let refused = Fake::start().await;
    refused.state().no_write = vec![Permission::Sending];
    assert_eq!(
        set_up(&refused.client()).await.unwrap_err().step,
        Step::Sending
    );
    assert_eq!(refused.state().added(), None);

    // Email Routing was on, and only its records were gone.
    let repaired = Fake::start().await;
    repaired.state().routing = true;
    let mailbox = set_up(&repaired.client()).await.unwrap();
    assert_whole(&repaired.state(), &mailbox);
    assert_eq!(
        repaired.state().added(),
        Some("dmarc-none+sending+discovery")
    );
}

/// The slower computer must not change the password of a mailbox that the faster one gives to its
/// person.
#[tokio::test(flavor = "multi_thread")]
async fn of_two_set_ups_at_once_only_the_one_with_the_password_that_works_succeeds() {
    let fake = Fake::start().await;
    let (first, second) = (fake.client(), fake.client());
    let first_plan = plan(&first).await;
    let (at_the_end, ends) = tokio::sync::oneshot::channel();
    let at_the_end = Mutex::new(Some(at_the_end));
    let (goes_on, wait) = std::sync::mpsc::channel();
    let wait = Mutex::new(wait);
    let first = tokio::spawn(async move {
        let progress = |step| {
            if step == Step::Finish {
                let at_the_end = at_the_end.lock().unwrap().take().unwrap();
                at_the_end.send(()).unwrap();
                tokio::task::block_in_place(|| wait.lock().unwrap().recv().unwrap());
            }
        };
        first.set_up(&first_plan, &progress).await
    });
    ends.await.unwrap();

    // The second one starts now, and waits after its first change until the first one ended.
    let second_plan = plan(&second).await;
    assert!(second_plan.resumes && second_plan.blockers.is_empty());
    let first = Mutex::new(Some(first));
    let ended = Mutex::new(None);
    let progress = |step| {
        if step == Step::Worker {
            goes_on.send(()).unwrap();
            let first = first.lock().unwrap().take().unwrap();
            let end =
                tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(first));
            *ended.lock().unwrap() = Some(end.unwrap());
        }
    };
    let second = second.set_up(&second_plan, &progress).await.unwrap();
    let first = ended.lock().unwrap().take().unwrap();
    assert_eq!(first, Err(at(Step::Finish, Reason::Changed)));
    assert_whole(&fake.state(), &second);
}

#[tokio::test]
async fn an_unfinished_set_up_goes_on_and_keeps_what_came_in_since() {
    let fake = Fake::start().await;
    // It stops for good while the domain does not send yet.
    fake.state().refusals = usize::MAX;
    let stopped = set_up(&fake.client()).await.unwrap_err();
    assert_eq!(stopped.step, Step::Test);
    let refused = |last: &Option<Error>| matches!(last, Some(Error::Rejected(_)));
    assert!(matches!(&stopped.reason, Reason::NotReady { last } if refused(last)));
    let first = {
        let mut state = fake.state();
        state.refusals = 0;
        let name = state.mailbox().0.clone();
        let worker = state.workers.get_mut(&name).unwrap();
        worker.emails.push(stranger("Hello"));
        worker
            .emails
            .push(stranger("About the Hyperbox set-up test"));
        worker
            .emails
            .push(stranger("Hyperbox set-up test abcdefghijklmnopqrstuvwx"));
        let password = worker.password.clone();
        // An older Hyperbox made it.
        state.make_old();
        password
    };

    let client = fake.client();
    let plan = plan(&client).await;
    assert!(plan.resumes && plan.parts.iter().all(|p| p.exists));
    assert_eq!(plan.records, []);
    let mailbox = client.set_up(&plan, &|_| {}).await.unwrap();
    assert_ne!(mailbox.password, first);
    let state = fake.state();
    let worker = state.mailbox().1;
    // The code was not uploaded again, and what the first try added is still marked.
    assert_eq!(worker.versions, 1);
    assert_eq!(mailbox.version, Some(1));
    assert_eq!(
        state.added(),
        Some("dmarc-reject+sending+routing+discovery")
    );
    let subjects: Vec<&str> = worker.emails.iter().map(|e| e.subject()).collect();
    assert_eq!(subjects, ["Hello", "About the Hyperbox set-up test"]);
}

#[tokio::test]
async fn a_message_that_is_lost_is_sent_again() {
    let fake = Fake::start().await;
    fake.state().lost = 1;
    let mailbox = set_up(&fake.client()).await.unwrap();
    assert_eq!(fake.state().sent, 2);
    assert_whole(&fake.state(), &mailbox);
}

/// Cloudflare tries a delivery again that failed for a time.
#[tokio::test]
async fn a_message_that_comes_late_is_removed_too() {
    let fake = Fake::start().await;
    (fake.state().lost, fake.state().late) = (1, true);
    let mailbox = set_up(&fake.client()).await.unwrap();
    assert_eq!(fake.state().sent, 2);
    assert_whole(&fake.state(), &mailbox);
}

/// The first look for test messages showed a clean mailbox, and the later ones, for the lost
/// message, all fail.
#[tokio::test]
async fn an_error_after_a_clean_look_does_not_stop_the_set_up() {
    let fake = Fake::start().await;
    (fake.state().lost, fake.state().good_looks) = (1, 2);
    let mailbox = set_up(&fake.client()).await.unwrap();
    assert_whole(&fake.state(), &mailbox);
}

/// A token that may not send, and an answer that says so only when another computer has completed
/// the mailbox.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_refusal_does_not_write_over_the_marks_of_another_set_up() {
    let fake = Fake::start().await;
    fake.state().no_write = vec![Permission::Sending];
    fake.state().slow_answer = Some("email/sending/subdomains");
    let first = fake.client();
    let first = tokio::spawn(async move { set_up(&first).await });
    while fake.state().slow_answer.is_some() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    fake.state().no_write.clear();
    let mailbox = set_up(&fake.client()).await.unwrap();
    let refused = Reason::Permission(Permission::Sending);
    assert_eq!(first.await.unwrap(), Err(at(Step::Sending, refused)));
    assert_whole(&fake.state(), &mailbox);
    complete(&fake.client()).await;
    assert_eq!(
        fake.state().added(),
        Some("dmarc-reject+sending+routing+discovery")
    );
}

/// An unfinished Worker with as many tags of the person as fit: the marks do not. No other token
/// changes that.
#[tokio::test]
async fn too_many_tags_are_no_missing_permission() {
    let fake = Fake::start().await;
    fake.state().no_write = vec![Permission::Storage];
    set_up(&fake.client()).await.unwrap_err();
    {
        let mut state = fake.state();
        state.no_write.clear();
        let name = state.mailbox().0.clone();
        let tags = &mut state.workers.get_mut(&name).unwrap().tags;
        tags.extend((0..5).map(|n| format!("team-{n}")));
    }
    let stopped = set_up(&fake.client()).await.unwrap_err();
    assert_eq!(stopped.step, Step::Sending);
    assert!(matches!(stopped.reason, Reason::Failed(Error::Rejected(_))));
    assert!(!fake.state().sending);
}

#[tokio::test]
async fn a_sent_copy_that_changes_its_id_is_removed_too() {
    let fake = Fake::start().await;
    // Without a refusal: the client removes the draft of a refused message.
    fake.state().refusals = 0;
    fake.state().renewed = true;
    let mailbox = set_up(&fake.client()).await.unwrap();
    assert!(!fake.state().renewed);
    assert_whole(&fake.state(), &mailbox);
}

#[tokio::test]
async fn a_bucket_name_that_is_blocked_after_a_deletion_is_waited_for() {
    let fake = Fake::start().await;
    fake.state().bucket_blocked = 3;
    let mailbox = set_up(&fake.client()).await.unwrap();
    assert_whole(&fake.state(), &mailbox);
}

#[tokio::test]
async fn a_worker_that_never_answers_stops_the_set_up_before_the_domain_changes() {
    let fake = Fake::start().await;
    fake.state().pages = usize::MAX;
    let before = fake.state().dns.clone();
    let stopped = set_up(&fake.client()).await.unwrap_err();
    assert_eq!(stopped, at(Step::Answer, Reason::NotReady { last: None }));
    let state = fake.state();
    assert!(!state.sending && !state.routing && state.dns == before);
}

#[tokio::test]
async fn a_token_that_only_reads_stops_at_the_first_change_with_the_permission() {
    for (permission, step) in [
        (Permission::Workers, Step::Storage),
        (Permission::Storage, Step::Storage),
        (Permission::Sending, Step::Sending),
        (Permission::ZoneSettings, Step::Receiving),
        (Permission::RoutingRules, Step::Rule),
        (Permission::Dns, Step::Discovery),
    ] {
        let fake = Fake::start().await;
        fake.state().no_write = vec![permission];
        let stopped = set_up(&fake.client()).await.unwrap_err();
        assert_eq!(stopped, at(step, Reason::Permission(permission)));
        // With a better token it goes on.
        fake.state().no_write.clear();
        let mailbox = set_up(&fake.client()).await.unwrap();
        assert_whole(&fake.state(), &mailbox);
    }
}

#[tokio::test]
async fn with_another_sender_and_no_dmarc_the_policy_is_none() {
    let fake = Fake::start().await;
    fake.state().add("CNAME", "s1._domainkey", "s1.example.net");
    let mailbox = set_up(&fake.client()).await.unwrap();
    assert_whole(&fake.state(), &mailbox);
    assert_eq!(fake.state().dmarc(), ["\"v=DMARC1; p=none;\""]);
    assert_eq!(
        fake.state().added(),
        Some("dmarc-none+sending+routing+discovery")
    );
}

#[tokio::test]
async fn an_existing_dmarc_record_is_never_touched() {
    let fake = Fake::start().await;
    fake.state()
        .add("TXT", "_dmarc", "\"v=DMARC1; p=quarantine\"");
    fake.state().add("CNAME", "s1._domainkey", "s1.example.net");
    let mailbox = set_up(&fake.client()).await.unwrap();
    assert_whole(&fake.state(), &mailbox);
    assert_eq!(fake.state().dmarc(), ["\"v=DMARC1; p=quarantine\""]);
    assert_eq!(fake.state().added(), Some("sending+routing+discovery"));
}

/// Each form of a policy counts as one: beside a second one, none counts.
#[tokio::test]
async fn a_dmarc_policy_in_another_form_gets_no_second_one() {
    for (kind, content) in [
        ("TXT", "\"v = DMARC1; p=quarantine\""),
        ("CNAME", "_dmarc.example.net"),
        ("NS", "ns.example.net"),
    ] {
        let fake = Fake::start().await;
        fake.state().add(kind, "_dmarc", content);
        fake.state().add("CNAME", "s1._domainkey", "s1.example.net");
        let mailbox = set_up(&fake.client()).await.unwrap();
        assert_whole(&fake.state(), &mailbox);
        assert_eq!(fake.state().dmarc(), [content]);
    }
}

/// The mailbox works and the password is in hand: the person must not lose it.
#[tokio::test]
async fn a_lost_answer_to_the_last_mark_does_not_lose_the_password() {
    let whole = Fake::start().await;
    set_up(&whole.client()).await.unwrap();
    let calls = whole.state().calls.clone();
    // After the mark comes one look.
    let [ref before @ .., ref mark, ref look] = calls[..] else {
        panic!("{calls:?}");
    };
    for after in [false, true] {
        let fake = Fake::start().await;
        fake.state().cut = Some(Cut {
            at: mark.clone(),
            after,
            how: How::Close,
            lasting: false,
        });
        let mailbox = set_up(&fake.client()).await.unwrap();
        // A look at the mark, and the mark again when it is not there.
        let more = if after { 3 } else { 4 };
        assert_eq!(fake.state().calls.len(), before.len() + more);
        assert_whole(&fake.state(), &mailbox);
    }
    // Without the look the mark is there all the same.
    let fake = Fake::start().await;
    fake.state().cut = Some(Cut {
        at: look.clone(),
        after: false,
        how: How::Close,
        lasting: true,
    });
    let mailbox = set_up(&fake.client()).await.unwrap();
    assert_whole(&fake.state(), &mailbox);
}

/// A removal of another mailbox read the marks just before "complete", and writes them back with the
/// ones that it hands over. An unfinished mailbox would get another password one day.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_state_that_comes_over_the_last_mark_does_not_stay() {
    let fake = Fake::start().await;
    let client = fake.client();
    let writes_back = async {
        let is_complete = |t: &String| t.starts_with("hyperbox-state=complete:");
        let is_there = |w: &FakeWorker| w.tags.iter().any(is_complete);
        while !fake.state().workers.values().any(is_there) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        for worker in fake.state().workers.values_mut() {
            for tag in &mut worker.tags {
                *tag = tag.replace("=complete:", "=setting-up:");
            }
        }
    };
    let (mailbox, ()) = tokio::join!(set_up(&client), writes_back);
    let mailbox = mailbox.unwrap();
    assert_whole(&fake.state(), &mailbox);
}

/// When Cloudflare adds its policy beside ours, the domain has two, which is an error.
#[tokio::test]
async fn a_second_dmarc_record_stops_the_set_up() {
    let fake = Fake::start().await;
    fake.state().add("CNAME", "s1._domainkey", "s1.example.net");
    fake.state().always_reject = true;
    let stopped = set_up(&fake.client()).await.unwrap_err();
    assert_eq!(stopped, at(Step::Receiving, Reason::Changed));
    assert!(!fake.state().routing);
}

/// Another set-up wrote its word in the marks.
fn overtaken(state: &mut State) {
    let name = state.mailbox().0.clone();
    for tag in &mut state.workers.get_mut(&name).unwrap().tags {
        if tag.starts_with("hyperbox-state=") {
            *tag = "hyperbox-state=setting-up:another".into();
        }
    }
}

/// The person or another program changes the account while the set-up runs.
#[tokio::test]
async fn a_change_that_the_plan_did_not_show_stops_the_set_up() {
    type Change = fn(&mut State);
    let cases: [(&str, Step, Change, Step); 16] = [
        (
            "a mail provider",
            Step::Check,
            |s| s.add("MX", "@", "mx.example.net"),
            Step::Check,
        ),
        (
            "a bucket",
            Step::Storage,
            |s| s.buckets.push(crate::plans::NAME.into()),
            Step::Storage,
        ),
        (
            "a Worker",
            Step::Storage,
            |s| {
                drop(
                    s.workers
                        .insert(crate::plans::NAME.into(), Default::default()),
                )
            },
            Step::Storage,
        ),
        (
            "another computer",
            Step::Storage,
            |s| {
                let marks = ["hyperbox-mailbox", "hyperbox-address=me@example.com"];
                let worker = FakeWorker::tagged(&marks);
                s.workers.insert(crate::plans::NAME.into(), worker);
            },
            Step::Storage,
        ),
        (
            "a set-up on another computer before the password",
            Step::Worker,
            overtaken,
            Step::Worker,
        ),
        (
            "a set-up on another computer before the domain",
            Step::Sending,
            overtaken,
            Step::Sending,
        ),
        (
            "a set-up on another computer before the rule",
            Step::Rule,
            overtaken,
            Step::Rule,
        ),
        (
            "a set-up on another computer before the last record",
            Step::Discovery,
            overtaken,
            Step::Discovery,
        ),
        (
            "mail that people get",
            Step::Sending,
            |s| s.rules.push(crate::plans::forward("you@example.com")),
            Step::Sending,
        ),
        (
            "a mail server",
            Step::Receiving,
            |s| s.add("A", "@", "192.0.2.25"),
            Step::Receiving,
        ),
        (
            "an old rule",
            Step::Receiving,
            |s| s.rules.push(crate::plans::forward("you@example.com")),
            Step::Receiving,
        ),
        (
            "another sender",
            Step::Sending,
            |s| s.add("CNAME", "s1._domainkey", "s1.example.net"),
            Step::Sending,
        ),
        (
            "records in the way",
            Step::Sending,
            |s| s.conflicts.push("mx.foreign"),
            Step::Sending,
        ),
        (
            "a mail provider",
            Step::Receiving,
            |s| s.add("MX", "@", "mx.example.net"),
            Step::Receiving,
        ),
        (
            "an SPF record",
            Step::Receiving,
            |s| s.add("TXT", "@", "\"v=spf1 a -all\""),
            Step::Receiving,
        ),
        (
            "a rule",
            Step::Rule,
            |s| s.rules.push(crate::plans::forward(ADDRESS)),
            Step::Rule,
        ),
    ];
    for (what, when, change, stops) in cases {
        let fake = Fake::start().await;
        let stopped = set_up_with(&fake, when, change).await.unwrap_err();
        assert_eq!(stopped, at(stops, Reason::Changed), "{what} at {when:?}");
        let state = fake.state();
        let has_rule = state.rules.iter().any(|r| r.action.0 == "worker");
        assert_eq!(has_rule, stops == Step::Discovery, "{what}");
        assert!(state.service_records().is_empty(), "{what}");
        if stops == Step::Check {
            assert_eq!(state.changes, Vec::<String>::new());
        }
    }
}

#[tokio::test]
async fn a_plan_with_a_blocker_is_refused_without_a_call() {
    let fake = Fake::start().await;
    fake.state().buckets.push(crate::plans::NAME.into());
    let client = fake.client();
    let blocked = plan(&client).await;
    assert_eq!(
        blocked.blockers,
        [Blocker::NameTaken {
            what: Taken::Bucket,
            name: crate::plans::NAME.into(),
        }]
    );
    let calls = fake.state().calls.len();
    let stopped = client.set_up(&blocked, &|_| {}).await.unwrap_err();
    assert_eq!(stopped.step, Step::Check);
    assert!(matches!(stopped.reason, Reason::Failed(Error::Invalid(_))));
    assert_eq!(fake.state().calls.len(), calls);
}

#[tokio::test]
async fn an_address_that_differs_only_in_case_is_the_same_mailbox() {
    let fake = Fake::start().await;
    set_up(&fake.client()).await.unwrap();
    let upper = format!(" Me@{} ", DOMAIN.to_uppercase());
    let found = fake.client().plan(&upper).await;
    assert!(matches!(found, Ok(Planned::Complete(_))));
}
