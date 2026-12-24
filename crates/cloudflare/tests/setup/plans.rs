//! What a plan shows, and that making one changes nothing.

use hyperbox_cloudflare::{Blocker, Permission, Planned, Record, Taken, Warning};
use hyperbox_core::contract::Error;

use crate::fake::{ADDRESS, Fake, FakeRule, FakeWorker, State, routing_records};
use crate::plan;

/// The name of the Worker and the bucket of `ADDRESS`.
pub const NAME: &str = "hyperbox-mail-0cab1a4cabd8";

pub fn forward(to: &str) -> FakeRule {
    FakeRule {
        name: "mine".into(),
        enabled: true,
        to: Some(to.into()),
        action: ("forward".into(), vec!["lina@example.net".into()]),
    }
}

async fn blockers(change: impl FnOnce(&mut State)) -> Vec<Blocker> {
    let fake = Fake::start().await;
    change(&mut fake.state());
    let plan = plan(&fake.client()).await;
    let state = fake.state();
    assert_eq!(state.changes, Vec::<String>::new());
    assert_eq!(state.wrong, Vec::<String>::new());
    plan.blockers
}

fn ours() -> FakeWorker {
    FakeWorker::tagged(&["hyperbox-mailbox", "hyperbox-address=me@example.com"])
}

#[tokio::test]
async fn each_obstacle_is_a_blocker() {
    let other = vec!["mx.example.net".to_owned()];
    let policy = |mode: &str| {
        Some(format!(
            "version: STSv1\nmode: {mode}\nmx: mx.example.net\n"
        ))
    };
    assert_eq!(blockers(|_| {}).await, []);
    assert_eq!(
        blockers(|s| s.zone_status = "pending").await,
        [Blocker::DomainNotActive]
    );
    assert_eq!(
        blockers(|s| s.zone_type = "partial").await,
        [Blocker::DomainNotActive]
    );
    assert_eq!(blockers(|s| s.r2_on = false).await, [Blocker::R2Off]);
    assert_eq!(
        blockers(|s| s.recipient_mode = "verified_only").await,
        [Blocker::VerifiedOnly]
    );
    assert_eq!(
        blockers(|s| s.add("MX", "@", "MX.example.net.")).await,
        [Blocker::OtherProvider {
            hosts: other.clone()
        }]
    );
    assert_eq!(
        blockers(|s| s.conflicts = vec!["dkim.conflict", "odd code <b>"]).await,
        [Blocker::SendingRecords {
            codes: vec!["dkim.conflict".into(), "unknown".into()]
        }]
    );
    assert_eq!(
        blockers(|s| s.rules.push(forward("Me@Example.com"))).await,
        [Blocker::AddressInUse]
    );
    // A rule for another address, and the catch-all, are nobody's obstacle.
    assert_eq!(
        blockers(|s| s.rules.push(forward("you@example.com"))).await,
        []
    );

    assert_eq!(
        blockers(|s| {
            s.add("TXT", "_mta-sts", "\"v=STSv1; id=1\"");
            s.sts_policy = policy("enforce");
        })
        .await,
        [Blocker::MtaSts { readable: true }]
    );
    // The record without a policy, or with a page that is none.
    for page in [None, Some("<html>Not found</html>".to_owned())] {
        let unreadable = blockers(|s| {
            s.add("TXT", "_mta-sts", "\"v=STSv1; id=1\"");
            s.sts_policy = page;
        });
        assert_eq!(unreadable.await, [Blocker::MtaSts { readable: false }]);
    }
    assert_eq!(
        blockers(|s| {
            s.add("TXT", "_mta-sts", "\"v=STSv1; id=1\"");
            s.sts_policy = policy("testing");
        })
        .await,
        []
    );
    assert_eq!(
        blockers(|s| s.add("CNAME", "_mta-sts", "_mta-sts.mx.cloudflare.net")).await,
        []
    );
}

/// A policy can name each server of Cloudflare, as Cloudflare's guide says.
#[tokio::test]
async fn an_mta_sts_policy_with_each_server_of_cloudflare_is_no_blocker() {
    let policy = |routes: &[u8]| {
        let line = |n: &u8| format!("mx: route{n}.mx.cloudflare.net\n");
        let lines: String = routes.iter().map(line).collect();
        Some(format!("version: STSv1\nmode: enforce\n{lines}"))
    };
    for (routes, expected) in [
        (&[1, 2, 3][..], vec![]),
        (&[1, 2], vec![Blocker::MtaSts { readable: true }]),
    ] {
        let found = blockers(|s| {
            s.add("TXT", "_mta-sts", "\"v=STSv1; id=1\"");
            s.sts_policy = policy(routes);
        });
        assert_eq!(found.await, expected);
    }
}

/// The mail that goes another way after the set-up, and the senders that a policy can stop.
#[tokio::test]
async fn each_change_for_other_mail_is_a_warning() {
    async fn warnings(change: impl FnOnce(&mut State)) -> (Vec<Warning>, String) {
        let fake = Fake::start().await;
        change(&mut fake.state());
        let plan = plan(&fake.client()).await;
        assert_eq!(plan.blockers, []);
        let policy = plan.records.iter().find(|r| r.name.starts_with("_dmarc."));
        (plan.warnings, policy.unwrap().content.clone())
    }
    let on = |s: &mut State| {
        s.routing = true;
        s.dns.extend(routing_records());
    };
    let catch_all = |to: &str| FakeRule {
        to: None,
        action: (to.into(), Vec::new()),
        ..forward("")
    };
    let (none, reject) = ("v=DMARC1; p=none;", "v=DMARC1; p=reject;");
    let is = |warnings: &[Warning], policy: &str| (warnings.to_vec(), policy.to_owned());
    let old = |to: &[&str]| Warning::OldRules {
        addresses: to.iter().map(|a| a.to_string()).collect(),
    };

    assert_eq!(warnings(|_| {}).await, is(&[Warning::StrictPolicy], reject));
    // A person who gets mail here can answer from a service that has no DNS record.
    assert_eq!(warnings(on).await, is(&[Warning::InUse], none));
    let delegated = warnings(|s| s.add("NS", "news", "ns1.example.net")).await;
    let signs = vec!["NS news.example.com".into()];
    assert_eq!(delegated, is(&[Warning::OtherSenders { signs }], none));

    let server = warnings(|s| s.add("A", "@", "192.0.2.25")).await;
    let hosts = vec!["192.0.2.25".into()];
    let gets_mail = Warning::MailAtAddress { hosts };
    assert_eq!(server, is(&[Warning::StrictPolicy, gets_mail], reject));
    let proxied = |s: &mut State| {
        s.proxied = true;
        s.add("A", "@", "192.0.2.25");
    };
    assert_eq!(
        warnings(proxied).await,
        is(&[Warning::StrictPolicy], reject)
    );

    let rules = |s: &mut State| {
        s.rules = vec![catch_all("forward"), forward("you@example.com")];
    };
    let again = old(&["*@example.com", "you@example.com"]);
    assert_eq!(warnings(rules).await, is(&[Warning::InUse, again], none));

    let (delivered, dropped) = (catch_all("forward"), catch_all("drop"));
    let with = |rule: FakeRule| {
        move |s: &mut State| {
            on(s);
            s.rules = vec![rule];
        }
    };
    assert_eq!(
        warnings(with(delivered)).await,
        is(&[Warning::InUse, Warning::CatchAll], none)
    );
    assert_eq!(warnings(with(dropped)).await, is(&[Warning::InUse], none));
}

#[tokio::test]
async fn an_spf_record_without_cloudflare_is_a_blocker_and_a_merged_one_is_not() {
    let own = "v=spf1 include:_spf.example.net ~all";
    assert_eq!(
        blockers(|s| s.add("TXT", "@", &format!("\"{own}\""))).await,
        [Blocker::RootSpf {
            records: vec![own.into()]
        }]
    );
    let merged = "\"v=spf1 include:_spf.mx.cloudflare.net include:_spf.example.net ~all\"";
    let fake = Fake::start().await;
    fake.state().add("TXT", "@", merged);
    let plan = plan(&fake.client()).await;
    assert_eq!(plan.blockers, []);
    // Cloudflare adds no second one, so the plan does not show one.
    let root_spf = |r: &&Record| r.name == "example.com" && r.content.starts_with("v=spf1");
    assert_eq!(plan.records.iter().find(root_spf), None);
    // The merged record names another sender.
    assert!(
        matches!(&plan.warnings[..], [Warning::OtherSenders { signs }] if signs == &["TXT example.com"])
    );

    // Two records are an error, also when one of them is Cloudflare's.
    let two = blockers(|s| {
        s.add("TXT", "@", merged);
        s.add("TXT", "@", "\"v=spf1 -all\"");
    });
    assert!(matches!(&two.await[..], [Blocker::RootSpf { records }] if records.len() == 2));
}

#[tokio::test]
async fn a_name_that_is_not_marked_as_ours_is_never_taken_over() {
    let taken = |what| Blocker::NameTaken {
        what,
        name: NAME.into(),
    };
    assert_eq!(
        blockers(|s| drop(s.workers.insert(NAME.into(), FakeWorker::default()))).await,
        [taken(Taken::Worker)]
    );
    assert_eq!(
        blockers(|s| s.buckets.push(NAME.into())).await,
        [taken(Taken::Bucket)]
    );
    // The marks of another address are no marks for this one.
    let other = FakeWorker::tagged(&["hyperbox-mailbox", "hyperbox-address=you@example.com"]);
    assert_eq!(
        blockers(|s| drop(s.workers.insert(NAME.into(), other))).await,
        [taken(Taken::Worker)]
    );
    let to_worker = |to: &str| FakeRule {
        name: NAME.into(),
        enabled: true,
        to: Some(to.into()),
        action: ("worker".into(), vec![NAME.into()]),
    };
    assert_eq!(
        blockers(|s| s.rules.push(to_worker(ADDRESS))).await,
        [Blocker::AddressInUse]
    );
    assert_eq!(
        blockers(|s| s.rules.push(to_worker("you@example.com"))).await,
        [taken(Taken::Rule)]
    );
    // With our mark, the same things are the start of our own set-up.
    let all = |s: &mut State| {
        s.workers.insert(NAME.into(), ours());
        s.buckets.push(NAME.into());
        s.rules.push(to_worker(ADDRESS));
    };
    assert_eq!(blockers(all).await, []);
    // Switched off, the rule is the choice of the person.
    let off = FakeRule {
        enabled: false,
        ..to_worker(ADDRESS)
    };
    let switched_off = |s: &mut State| {
        s.workers.insert(NAME.into(), ours());
        s.rules.push(off);
    };
    assert_eq!(blockers(switched_off).await, [Blocker::AddressInUse]);
}

#[tokio::test]
async fn every_missing_permission_is_shown_at_once() {
    for permission in Permission::ALL {
        if permission == Permission::Zone {
            continue;
        }
        let found = blockers(|s| s.no_read = vec![permission]).await;
        assert_eq!(found, [Blocker::Permission { permission }]);
    }
    let all = blockers(|s| {
        s.no_read = Permission::ALL.to_vec();
        s.no_read.retain(|p| *p != Permission::Zone);
    });
    assert_eq!(all.await.len(), Permission::ALL.len() - 1);
}

#[tokio::test]
async fn a_blocker_goes_away_when_the_person_changed_it() {
    let fake = Fake::start().await;
    fake.state().add("MX", "@", "mx.example.net");
    let client = fake.client();
    assert_eq!(plan(&client).await.blockers.len(), 1);
    fake.state().dns.retain(|r| r.kind != "MX");
    assert_eq!(plan(&client).await.blockers, []);
}

#[tokio::test]
async fn a_plan_shows_each_record_and_who_else_sends() {
    let fake = Fake::start().await;
    let shown = |plan: &hyperbox_cloudflare::Plan| -> Vec<String> {
        let line = |r: &Record| format!("{} {} {}", r.kind, r.name, r.content);
        plan.records.iter().map(line).collect()
    };
    let new = plan(&fake.client()).await;
    let lines = shown(&new);
    assert_eq!(lines.len(), 12, "{lines:?}");
    assert!(lines.contains(&"TXT _dmarc.example.com v=DMARC1; p=reject;".to_owned()));
    assert!(lines.contains(&"MX example.com route1.mx.cloudflare.net".to_owned()));
    assert_eq!(
        new.records
            .iter()
            .find(|r| r.kind == "MX")
            .unwrap()
            .priority,
        Some(30)
    );
    // The last one, as it is made last.
    let service = new.records.last().unwrap();
    let leads_to = format!("SRV _jmap._tcp.example.com 1 443 {NAME}.lina.workers.dev");
    assert_eq!((lines.last(), service.priority), (Some(&leads_to), Some(0)));

    fake.state().add("MX", "send", "feedback.example.net");
    let beside = plan(&fake.client()).await;
    let lines = shown(&beside);
    assert_eq!(lines.len(), 12, "{lines:?}");
    assert!(lines.contains(&"TXT _dmarc.example.com v=DMARC1; p=none;".to_owned()));
    assert!(!lines.iter().any(|l| l.contains("p=reject")));
    assert_eq!(
        beside.warnings,
        [Warning::OtherSenders {
            signs: vec!["MX send.example.com".into()]
        }]
    );

    // Cloudflare's older form of the list is the same list.
    fake.state().old_form = true;
    assert_eq!(plan(&fake.client()).await, beside);
}

/// Email Routing can be on without its records, for example after somebody removed them.
#[tokio::test]
async fn routing_that_is_on_without_mail_servers_is_turned_on_again() {
    let fake = Fake::start().await;
    {
        let mut state = fake.state();
        state.routing = true;
        state.dns.extend(routing_records());
        state.dns.retain(|r| r.kind != "MX");
    }
    let plan = plan(&fake.client()).await;
    let root: Vec<&Record> = plan
        .records
        .iter()
        .filter(|r| r.name == "example.com")
        .collect();
    assert_eq!(root.len(), 3);
    assert!(root.iter().all(|r| r.kind == "MX"));
}

#[tokio::test]
async fn an_address_must_be_plain_and_on_a_domain_of_the_token() {
    let fake = Fake::start().await;
    let client = fake.client();
    for bad in ["me", "me+x@example.com", "a&b@example.com"] {
        assert!(matches!(client.plan(bad).await, Err(Error::Invalid(_))));
    }
    assert_eq!(fake.state().calls, []);
    let other = client.plan("me@example.org").await;
    assert!(matches!(other, Err(Error::NotFound(_))));
}

#[tokio::test]
async fn a_plan_as_json_has_kinds_and_no_ids() {
    let fake = Fake::start().await;
    fake.state().add("MX", "@", "mx.example.net");
    let Planned::SetUp(plan) = fake.client().plan(ADDRESS).await.unwrap() else {
        panic!("complete");
    };
    let json = serde_json::to_value(&plan).unwrap();
    assert_eq!(json["blockers"][0]["blocker"], "other_provider");
    assert_eq!(json["parts"][1]["part"], "bucket");
    assert_eq!(json["parts"][1]["exists"], false);
    assert_eq!(json["parts"][6]["part"], "discovery");
    assert_eq!(json["account"], "Lina");
    assert!(!json.to_string().contains("0a0a") && !json.to_string().contains("0b0b"));
    assert_eq!(
        plan.blockers[0].page(),
        "https://dash.cloudflare.com/?to=/:account/:zone/dns/records"
    );
}
