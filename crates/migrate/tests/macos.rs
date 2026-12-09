//! The files that Thunderbird 161 and Betterbird 153 wrote on macOS 27, each from its own
//! account setup, in `tests/fixtures/macos/shared`: both apps keep their profiles in
//! `~/Library/Thunderbird`, with one `[Install…]` section each in one `profiles.ini`
//! (Betterbird's first), and Thunderbird's first start leaves an empty `default` profile that has
//! `Default=1`. No password was saved.

use std::path::Path;

use hyperbox_core::contract::model::Security;
use hyperbox_migrate::{AccountKind, Check, FoundAccount, Install, Platform, Roots, SignIn, scan};

fn servers(account: &FoundAccount) -> [(String, u16, Option<Security>, String); 2] {
    let AccountKind::Imap {
        imap,
        smtp: Some(smtp),
    } = &account.kind
    else {
        panic!("{}: not IMAP with SMTP: {account:#?}", account.address);
    };
    [imap, smtp].map(|s| (s.host.clone(), s.port, s.security, s.user.clone()))
}

#[test]
fn thunderbird_and_betterbird_share_library_thunderbird() {
    let home = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/macos/shared");
    let apps = scan(&Roots::under(&home, Platform::MacOs));
    let found: Vec<(&str, Install, String, Vec<&str>)> = apps
        .iter()
        .map(|a| {
            (
                a.app.id,
                a.install,
                a.profile
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                a.accounts.iter().map(|x| x.address.as_str()).collect(),
            )
        })
        .collect();
    let thunderbird = [
        "alice@mail.test.example",
        "bob@mail.test.example",
        "carol@example.com",
        "dave@example.org",
        "erin@example.net",
        "frank@example.net",
    ];
    let betterbird = ["grace@mail.test.example", "alice@mail.test.example"];
    assert_eq!(
        found,
        [
            (
                "thunderbird",
                Install::Native,
                "lr1v1k91.default-release".into(),
                thunderbird.to_vec()
            ),
            (
                "betterbird",
                Install::Native,
                "we7a2tqv.default-default".into(),
                betterbird.to_vec()
            ),
        ]
    );
    assert!(apps.iter().all(|a| a.problems.is_empty()), "{apps:#?}");

    let tb = &apps[0].accounts;
    let alice = &tb[0];
    assert_eq!(
        (
            alice.display_name.as_deref(),
            alice.label.as_str(),
            alice.sign_in
        ),
        (Some("Alice Tester"), "Alice test server", SignIn::Password)
    );
    assert_eq!(alice.other_addresses, ["alice.work@mail.test.example"]);
    let user = "alice@mail.test.example".to_owned();
    assert_eq!(
        servers(alice),
        [
            ("localhost".into(), 993, Some(Security::Tls), user.clone()),
            ("localhost".into(), 465, Some(Security::Tls), user),
        ]
    );
    let bob = &tb[1];
    assert_eq!(bob.label, "bob@mail.test.example");
    let user = "bob@mail.test.example".to_owned();
    assert_eq!(
        servers(bob),
        [
            (
                "localhost".into(),
                143,
                Some(Security::StartTls),
                user.clone()
            ),
            ("localhost".into(), 587, Some(Security::StartTls), user),
        ]
    );
    // Gmail and Outlook from Thunderbird's own provider list, with OAuth2.
    assert_eq!(
        (&tb[2].kind, tb[2].sign_in),
        (&AccountKind::Google, SignIn::OAuth)
    );
    assert_eq!(
        (&tb[3].kind, tb[3].sign_in),
        (&AccountKind::Microsoft, SignIn::OAuth)
    );
    assert_eq!(tb[4].kind, AccountKind::Pop);
    // No encryption, and an SMTP server with no login.
    assert_eq!(tb[5].check(), Some(Check::Security));
    assert_eq!(
        servers(&tb[5]),
        [
            ("mail.example.net".into(), 143, None, "frank".into()),
            ("mail.example.net".into(), 25, None, String::new()),
        ]
    );
    assert!(tb.iter().all(|a| a.check() != Some(Check::Missing)));

    let bb = &apps[1].accounts;
    assert_eq!(bb[0].label, "Grace in Betterbird");
    assert_eq!(bb[1].label, "alice@mail.test.example");
}
