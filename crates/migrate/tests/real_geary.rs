//! `scan` on the files that the real Geary wrote (tests/fixtures/real/geary/native).
//!
//! Geary 46.0 and GNOME Online Accounts 3.54.5 (Debian trixie) wrote these files. Each account
//! was made through the apps' own setup screens against a test mail server: alice, bob and
//! frank in Geary's account wizard, henry in GNOME Settings > Online Accounts (the IMAP and
//! SMTP provider). The files are the apps' own bytes. The expected values are what Geary
//! shows for each account.

use hyperbox_core::contract::model::Security;
use hyperbox_migrate::{
    AccountKind, Check, FoundAccount, Install, Platform, Roots, Server, SignIn, scan,
};
use std::path::Path;

fn server(host: &str, port: u16, security: Option<Security>, user: &str) -> Server {
    Server {
        host: host.into(),
        port,
        security,
        user: user.into(),
    }
}

fn imap(imap: Server, smtp: Server) -> AccountKind {
    AccountKind::Imap {
        imap,
        smtp: Some(smtp),
    }
}

#[test]
fn geary_46_with_goa() {
    let home = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/real/geary/native");
    let apps = scan(&Roots::under(&home, Platform::Linux));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    let geary = &apps[0];
    assert_eq!((geary.app.id, geary.install), ("geary", Install::Native));
    assert_eq!(geary.profile, home.join(".config/geary"));
    assert_eq!(geary.profile_name, "");
    assert!(geary.problems.is_empty(), "{:?}", geary.problems);

    let tls = Some(Security::Tls);
    let starttls = Some(Security::StartTls);
    let expected = [
        // Account name and both sender names were set on Geary's Edit Account page.
        FoundAccount {
            address: "alice@example.net".into(),
            display_name: Some("Alice Example".into()),
            label: "Work".into(),
            kind: imap(
                server("mail.example.net", 993, tls, "alice@example.net"),
                server("mail.example.net", 465, tls, "alice@example.net"),
            ),
            sign_in: SignIn::Password,
            other_addresses: vec!["alice.home@example.net".into()],
        },
        // Geary's wizard asks for no sender name ("Name not set") and leaves `label=`
        // empty; Geary then shows the address as the account name. `status=unavailable`
        // is on a working account and does not hide it.
        FoundAccount {
            address: "bob@example.org".into(),
            display_name: None,
            label: "bob@example.org".into(),
            kind: imap(
                server("mail.example.net", 143, starttls, "bob@example.org"),
                server("mail.example.net", 587, starttls, "bob@example.org"),
            ),
            sign_in: SignIn::Password,
            other_addresses: vec![],
        },
        // Both servers with no encryption ("None" in Geary).
        FoundAccount {
            address: "frank@example.com".into(),
            display_name: None,
            label: "frank@example.com".into(),
            kind: imap(
                server("plain.example.org", 143, None, "frank@example.com"),
                server("plain.example.org", 25, None, "frank@example.com"),
            ),
            sign_in: SignIn::Password,
            other_addresses: vec![],
        },
        // A GOA account: geary.ini has no servers, and GOA writes no port, only
        // "SSL on a dedicated port" (`ImapUseSsl`, `SmtpUseSsl`).
        FoundAccount {
            address: "henry@example.org".into(),
            display_name: Some("Henry Example".into()),
            label: "henry@example.org".into(),
            kind: imap(
                server("mail.example.net", 993, tls, "henry@example.org"),
                server("mail.example.net", 465, tls, "henry@example.org"),
            ),
            sign_in: SignIn::Password,
            other_addresses: vec![],
        },
    ];
    assert_eq!(
        geary.accounts, expected,
        "in the order of Geary's account list"
    );

    let checks: Vec<Option<Check>> = geary.accounts.iter().map(FoundAccount::check).collect();
    assert_eq!(checks, [None, None, Some(Check::Security), None]);
}
