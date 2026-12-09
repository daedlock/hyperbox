//! `scan` on the config files that the real apps wrote (tests/fixtures/real/<app>/native):
//! Thunderbird 153.8.0esr (Debian), Betterbird 153.9.0esr-bb15 and SeaMonkey 2.53.24 (the
//! Linux builds). Each account came from the app's own setup screens, against a test mail
//! server. The expected values are what each app shows in its account settings. The files are
//! the app's own, with only the absolute folder paths taken out (the scan does not read them).

use hyperbox_core::contract::model::Security;
use hyperbox_migrate::{
    AccountKind, Check, FoundAccount, FoundApp, Install, Platform, Roots, Server, SignIn, scan,
};
use std::path::{Path, PathBuf};

fn home(app: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/real")
        .join(app)
        .join("native")
}

fn scan_home(app: &str) -> Vec<FoundApp> {
    scan(&Roots::under(&home(app), Platform::Linux))
}

fn server(host: &str, port: u16, security: Option<Security>, user: &str) -> Server {
    Server {
        host: host.into(),
        port,
        security,
        user: user.into(),
    }
}

fn tls(host: &str, port: u16, user: &str) -> Server {
    server(host, port, Some(Security::Tls), user)
}

fn starttls(host: &str, port: u16, user: &str) -> Server {
    server(host, port, Some(Security::StartTls), user)
}

fn imap(imap: Server, smtp: Server) -> AccountKind {
    AccountKind::Imap {
        imap,
        smtp: Some(smtp),
    }
}

/// An account with a password sign-in, as every real account here has.
fn account(address: &str, name: &str, label: &str, kind: AccountKind) -> FoundAccount {
    FoundAccount {
        address: address.into(),
        display_name: Some(name.into()),
        label: label.into(),
        kind,
        sign_in: SignIn::Password,
        other_addresses: Vec::new(),
    }
}

fn assert_accounts(found: &FoundApp, expected: &[FoundAccount]) {
    let addresses =
        |list: &[FoundAccount]| -> Vec<String> { list.iter().map(|a| a.address.clone()).collect() };
    assert_eq!(
        addresses(&found.accounts),
        addresses(expected),
        "the accounts, in the app's order"
    );
    for (found, expected) in found.accounts.iter().zip(expected) {
        assert_eq!(found, expected);
    }
    assert!(found.problems.is_empty(), "{:?}", found.problems);
}

#[test]
fn thunderbird() {
    let apps = scan_home("thunderbird");
    let profiles: Vec<(&str, &str, Install)> = apps
        .iter()
        .map(|a| (a.profile_name.as_str(), a.app.id, a.install))
        .collect();
    // The empty `Default=1` profile from the first start has no prefs.js and is not shown;
    // the `[Install…]` profile comes first.
    assert_eq!(
        profiles,
        [
            ("default-default", "thunderbird", Install::Native),
            ("second", "thunderbird", Install::Native),
        ]
    );
    let base = home("thunderbird").join(".thunderbird");
    assert_eq!(apps[0].profile, base.join("w1v1kb45.default-default"));
    assert_eq!(apps[1].profile, base.join("wl0xaiip.second"));

    let mut alice = account(
        "alice@example.net",
        "Alice Example",
        "Work",
        imap(
            tls("mail.example.net", 993, "alice@example.net"),
            tls("mail.example.net", 465, "alice@example.net"),
        ),
    );
    alice.other_addresses = vec!["alice.home@example.net".into()];
    let frank = account(
        "frank@example.com",
        "Frank Example",
        "frank@example.com",
        imap(
            server("plain.example.org", 143, None, "frank@example.com"),
            server("plain.example.org", 25, None, "frank@example.com"),
        ),
    );
    assert_accounts(
        &apps[0],
        &[
            alice,
            // No port line: 143 is the IMAP default.
            account(
                "bob@example.org",
                "Bob Example",
                "bob@example.org",
                imap(
                    starttls("mail.example.net", 143, "bob@example.org"),
                    starttls("mail.example.net", 587, "bob@example.org"),
                ),
            ),
            account(
                "carol@example.com",
                "Carol Example",
                "carol@example.com",
                AccountKind::Google,
            ),
            account(
                "dave@example.net",
                "Dave Example",
                "dave@example.net",
                AccountKind::Microsoft,
            ),
            account(
                "erin@example.org",
                "Erin Example",
                "erin@example.org",
                AccountKind::Pop,
            ),
            frank,
        ],
    );
    let frank = &apps[0].accounts[5];
    assert_eq!(frank.check(), Some(Check::Security), "no encryption");
    assert_eq!(apps[0].accounts[0].check(), None);
    assert_eq!(apps[0].accounts[1].check(), None);

    assert_accounts(
        &apps[1],
        &[account(
            "gina@example.net",
            "Gina Example",
            "gina@example.net",
            imap(
                tls("mail.example.net", 993, "gina@example.net"),
                tls("mail.example.net", 465, "gina@example.net"),
            ),
        )],
    );
}

#[test]
fn betterbird() {
    let apps = scan_home("betterbird");
    assert_eq!(apps.len(), 1, "{apps:#?}");
    let bb = &apps[0];
    // Betterbird 153 writes `~/.config/thunderbird`, Thunderbird's folder: the profile's
    // compatibility.ini tells it apart.
    assert_eq!((bb.app.id, bb.install), ("betterbird", Install::Native));
    assert_eq!(
        bb.profile,
        home("betterbird").join(".config/thunderbird/yhl9u7m1.default-default")
    );
    assert_eq!(
        bb.profile_name, "",
        "the empty first-start profile is not shown"
    );
    assert_accounts(
        bb,
        &[
            account(
                "alice@example.net",
                "Alice Example",
                "Work",
                imap(
                    tls("mail.example.net", 993, "alice@example.net"),
                    tls("mail.example.net", 465, "alice@example.net"),
                ),
            ),
            // Local Folders comes before erin in the account keys, but last in the list.
            account(
                "erin@example.org",
                "Erin Example",
                "erin@example.org",
                AccountKind::Pop,
            ),
            account(
                "dave@example.net",
                "Dave Example",
                "dave@example.net",
                AccountKind::Microsoft,
            ),
        ],
    );
}

#[test]
fn seamonkey() {
    let apps = scan_home("seamonkey");
    assert_eq!(apps.len(), 1, "{apps:#?}");
    let sm = &apps[0];
    assert_eq!((sm.app.id, sm.install), ("seamonkey", Install::Native));
    assert_eq!(
        sm.profile,
        home("seamonkey").join(".mozilla/seamonkey/7yblegpi.default")
    );
    assert_eq!(sm.profile_name, "");
    let henry_smtp = tls("mail.example.net", 465, "henry@example.org");
    assert_accounts(
        sm,
        &[
            account(
                "henry@example.org",
                "Henry Example",
                "henry@example.org",
                imap(
                    tls("mail.example.net", 993, "henry@example.org"),
                    henry_smtp.clone(),
                ),
            ),
            // SeaMonkey's wizard gave bob no outgoing server: he sends through the default
            // one, with henry's login, as SeaMonkey shows ("Use Default Server").
            account(
                "bob@example.org",
                "Bob Example",
                "bob@example.org",
                imap(
                    starttls("mail.example.net", 143, "bob@example.org"),
                    henry_smtp,
                ),
            ),
        ],
    );
}
