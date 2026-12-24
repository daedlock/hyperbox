//! The reads of a sign-in and of a plan run at the same time. The result must not show it.

use std::time::{Duration, Instant};

use hyperbox_cloudflare::{Permission, Planned};
use hyperbox_core::contract::Error;

use crate::fake::{ADDRESS, Call, Cut, Fake, How, State};
use crate::{complete, plan, set_up};

/// What Hyperbox can ask of Cloudflare at once (`api.rs`).
const BURST: usize = 40;

/// Two paths of different length, so each of the two comes first once.
const ORDERS: [fn(&str) -> Duration; 2] = [
    |path| Duration::from_millis(path.len() as u64),
    |path| Duration::from_millis(100 - path.len().min(100) as u64),
];

/// Each answer takes as long as the network of a far place. Both stages then take the time of two
/// answers: the domain first, for its id, and then all the rest.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_and_a_plan_take_as_long_as_two_reads() {
    const ANSWER: Duration = Duration::from_millis(400);
    let slow = || async {
        let fake = Fake::start().await;
        fake.state().delay = Some(|_| ANSWER);
        fake
    };
    let sign_in = async {
        let fake = slow().await;
        let start = Instant::now();
        fake.client().sign_in().await.unwrap();
        (start.elapsed(), fake)
    };
    let planned = async {
        let fake = slow().await;
        let start = Instant::now();
        plan(&fake.client()).await;
        (start.elapsed(), fake)
    };
    let (sign_in, planned) = tokio::join!(sign_in, planned);
    for ((took, fake), at_once) in [(sign_in, 7), (planned, 10)] {
        let state = fake.state();
        assert_eq!(state.most_at_once, at_once);
        assert_eq!(state.calls.len(), 1 + at_once);
        assert!(took >= 2 * ANSWER && took < 4 * ANSWER, "{took:?}");
    }
}

/// Else a person with many domains waits for the limiter: after the burst it gives two a second.
#[tokio::test]
async fn an_account_with_a_thousand_domains_stays_within_the_burst() {
    let fake = Fake::start().await;
    fake.state().more_zones = 999;
    let client = fake.client();
    assert_eq!(client.sign_in().await.unwrap().domains.len(), 1000);
    plan(&client).await;
    let calls = fake.state().calls.len();
    assert!(calls <= BURST, "{calls}");
}

fn first(what: &str) -> Call {
    Call {
        what: what.into(),
        nth: 0,
    }
}

/// The bucket's read ends with HTTP 500, and the one of the rules with a text that is no answer.
fn two_errors(state: &mut State, answers: fn(&str) -> Duration) {
    let (account, zone) = ("0b".repeat(16), "0a".repeat(16));
    state.calls.clear();
    state.delay = Some(answers);
    state.cut = Some(Cut {
        at: first(&format!("GET /client/v4/accounts/{account}/r2/buckets")),
        after: false,
        how: How::Error,
        lasting: false,
    });
    let rules = format!("GET /client/v4/zones/{zone}/email/routing/rules");
    state.garbage = Some((first(&rules), "odd".into()));
}

#[tokio::test]
async fn the_answer_and_the_error_are_the_same_in_each_order() {
    let mut plans = Vec::new();
    for answers in ORDERS {
        let fake = Fake::start().await;
        fake.state().delay = Some(answers);
        plans.push(plan(&fake.client()).await);

        // The error is the one of the bucket, whichever answer came first.
        fake.state().no_read = vec![Permission::Workers, Permission::Dns];
        let of_the_bucket = |err: Error| format!("{err:?}").contains("500");
        two_errors(&mut fake.state(), answers);
        assert!(of_the_bucket(fake.client().sign_in().await.unwrap_err()));
        two_errors(&mut fake.state(), answers);
        assert!(of_the_bucket(
            fake.client().plan(ADDRESS).await.unwrap_err()
        ));

        // Every read refused: the permissions come in their own order.
        let mut all = Permission::ALL.to_vec();
        all.retain(|p| *p != Permission::Zone);
        {
            let mut state = fake.state();
            (state.cut, state.garbage) = (None, None);
            state.no_read = all.clone();
        }
        assert_eq!(fake.client().sign_in().await.unwrap().missing, all);
    }
    assert_eq!(plans[0], plans[1]);
}

/// The marks say that the mailbox is there: the other reads do not matter.
#[tokio::test]
async fn a_complete_mailbox_is_found_also_when_the_other_reads_fail() {
    let fake = Fake::start().await;
    let mailbox = set_up(&fake.client()).await.unwrap();
    for answers in ORDERS {
        two_errors(&mut fake.state(), answers);
        let found = complete(&fake.client()).await;
        assert_eq!(found.session, mailbox.session);
    }
    fake.state().no_read = vec![Permission::Workers];
    let hidden = fake.client().plan(ADDRESS).await;
    assert!(matches!(hidden, Ok(Planned::SetUp(_))), "{hidden:?}");
}
