use hyperbox_conformance::gmail::FakeToken;
use hyperbox_conformance::graph::{FakeCalendar, FakeGraph, TOKEN};
use hyperbox_graph::{Blocked, Error, MeetingProvider};

use crate::{MAIN, SHARED, client, client_with};

#[tokio::test]
async fn every_page_of_calendars_with_server_colors_and_rights() {
    let fake = FakeGraph::start().await;
    {
        let mut state = fake.state();
        state.calendar_page = 1;
        state
            .calendars
            .push(FakeCalendar::new("cal-third", "Birthdays"));
    }
    let calendars = client(&fake).calendars().await.unwrap();

    let ids: Vec<_> = calendars.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, [MAIN, SHARED, "cal-third"]);
    let main = &calendars[0];
    assert_eq!(main.color.as_deref(), Some("#3a87ad"));
    assert!(main.can_edit && main.is_default);
    assert_eq!(main.meeting_providers, [MeetingProvider::TeamsForBusiness]);
    assert_eq!(main.owner.as_ref().unwrap().address, "lina@example.com");
    let shared = &calendars[1];
    assert_eq!(shared.color, None, "an empty hexColor is no color");
    assert!(!shared.can_edit && !shared.is_default);
    assert!(shared.meeting_providers.is_empty());
}

#[tokio::test]
async fn a_tenant_without_consent_is_blocked() {
    let fake = FakeGraph::start().await;
    fake.state().consent_missing = true;

    let err = client(&fake).calendars().await.unwrap_err();

    assert_eq!(
        err,
        Error::Blocked {
            reason: Blocked::AdminConsent,
            help: None,
        }
    );
}

#[tokio::test]
async fn a_refused_token_is_refreshed_once() {
    let fake = FakeGraph::start().await;
    let token = FakeToken::rotating(&["stale-token", TOKEN]);

    let calendars = client_with(&fake, token.clone()).calendars().await.unwrap();

    assert_eq!(calendars.len(), 2);
    assert_eq!(token.invalidated(), ["stale-token"]);
}

#[tokio::test]
async fn a_token_refused_twice_is_auth_without_the_token_in_the_text() {
    let fake = FakeGraph::start().await;
    let token = FakeToken::new("stale-token");

    let err = client_with(&fake, token).calendars().await.unwrap_err();

    let Error::Auth(text) = &err else {
        panic!("{err:?}");
    };
    assert!(!text.contains("stale-token"), "{text}");
}
