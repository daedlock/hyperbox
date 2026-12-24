//! The token: what it opens, and that it goes nowhere else.

use hyperbox_cloudflare::{Permission, Token};
use hyperbox_core::contract::Error;

use crate::fake::{Fake, SECRET_TEXT, TOKEN};

#[tokio::test]
async fn sign_in_lists_every_domain_and_the_missing_permissions() {
    let fake = Fake::start().await;
    fake.state().more_zones = 120;
    fake.state().no_read = vec![Permission::Storage, Permission::RoutingRules];
    let signed_in = fake.client().sign_in().await.unwrap();
    assert_eq!(signed_in.domains.len(), 121);
    assert!(signed_in.domains[0].active && !signed_in.domains[120].active);
    assert_eq!(
        signed_in.missing,
        [Permission::Storage, Permission::RoutingRules]
    );
    assert_eq!(fake.state().changes, Vec::<String>::new());

    // R2 that is off is no question of the token.
    fake.state().no_read.clear();
    fake.state().r2_on = false;
    assert_eq!(fake.client().sign_in().await.unwrap().missing, []);
}

#[tokio::test]
async fn a_token_that_is_not_known_is_auth_and_one_without_domains_says_why() {
    let fake = Fake::start().await;
    // A token that is not there any more, and a part of one.
    for token in ["cfut_another-token-of-a-person", "cfut_ano"] {
        let unknown = fake.client_with(token).sign_in().await;
        assert!(matches!(unknown, Err(Error::Auth(_))), "{unknown:?}");
    }
    fake.state().no_read = vec![Permission::Zone];
    let signed_in = fake.client().sign_in().await.unwrap();
    assert_eq!(signed_in.domains, []);
    assert_eq!(signed_in.missing, [Permission::Zone]);
}

#[tokio::test]
async fn no_error_shows_the_token_or_the_text_of_cloudflare() {
    let fake = Fake::start().await;
    let token = "cfut_secret-token-of-a-person";
    let refused = fake.client_with(token).plan("me@example.com").await;
    let text = format!("{refused:?}");
    assert!(text.contains("403"), "{text}");
    for secret in ["cfut_secret", SECRET_TEXT, "http", "zones"] {
        assert!(!text.contains(secret), "{text}");
    }
    // Nor does one without an answer.
    let address = fake.origin.clone();
    drop(fake);
    let client = hyperbox_cloudflare::Cloudflare::routed(Token::new(TOKEN).unwrap(), &address);
    let offline = client.unwrap().sign_in().await.unwrap_err();
    assert!(matches!(offline, Error::Offline(_)), "{offline:?}");
    assert!(!format!("{offline:?}").contains("client/v4"), "{offline:?}");
}
