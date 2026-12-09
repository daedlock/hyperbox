//! `scan` on the files that the real KMail wrote (tests/fixtures/real/kmail).
//!
//! KMail 6.3.3 (KDE Gear 24.12.3, Akonadi, Debian trixie) wrote these files. Each account was
//! made through the app's own Account Assistant against a test mail server, and then changed
//! in KMail's own account and identity dialogs (the name "Work", the alias of alice). `native`
//! holds the files after these changes; `wizard` is the same home with the POP3 resource file
//! as the assistant first wrote it (`useTLS=true`, before the change to SSL/TLS). The files are
//! the app's own bytes, except that the `VCardFile` values (a path in the test user's home)
//! are empty. The Akonadi files of the other resources (contacts, calendar, local folders) stay,
//! because the scan must skip them. The expected values are what KMail shows for each account.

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

fn account(address: &str, display_name: &str, label: &str, kind: AccountKind) -> FoundAccount {
    FoundAccount {
        address: address.into(),
        display_name: Some(display_name.into()),
        label: label.into(),
        kind,
        sign_in: SignIn::Password,
        other_addresses: vec![],
    }
}

/// The accounts in the order of their resource files: the IMAP resources, then POP3.
fn expected() -> Vec<FoundAccount> {
    let tls = Some(Security::Tls);
    let starttls = Some(Security::StartTls);
    vec![
        // The resource file has no `ImapPort` and no `Safety`, and the transport has no
        // `encryption`: KConfig does not write the defaults, 993 and SSL/TLS. KMail shows
        // SSL/TLS on both servers.
        FoundAccount {
            other_addresses: vec!["alice.home@example.net".into()],
            ..account(
                "alice@example.net",
                "Alice Example",
                "Work",
                imap(
                    server("mail.example.net", 993, tls, "alice@example.net"),
                    server("mail.example.net", 465, tls, "alice@example.net"),
                ),
            )
        },
        // `encryption=TLS` is STARTTLS, and the transport has no `port`: 587 is the default.
        account(
            "bob@example.org",
            "Bob Example",
            "IMAP (bob@example.org)",
            imap(
                server("mail.example.net", 143, starttls, "bob@example.org"),
                server("mail.example.net", 587, starttls, "bob@example.org"),
            ),
        ),
        // A plain IMAP resource on Gmail's host with a password: Hyperbox signs in with
        // Google. Its identity has an empty `Email Aliases=` line.
        account(
            "carol@example.com",
            "Carol Example",
            "IMAP (carol@example.com)",
            AccountKind::Google,
        ),
        // `Safety=None` and `encryption=None`: the person must check the security.
        account(
            "frank@example.com",
            "Frank Example",
            "IMAP (frank@example.com)",
            imap(
                server("plain.example.org", 143, None, "frank@example.com"),
                server("plain.example.org", 25, None, "frank@example.com"),
            ),
        ),
        // The POP3 resource names no identity: the identity with the login's address is the
        // account's, not the default identity (alice). The label is the agent's name, which
        // the account list shows, not `name=POP3 Account` of the POP3 dialog.
        account(
            "erin@example.org",
            "Erin Example",
            "POP3 (erin@example.org)",
            AccountKind::Pop,
        ),
    ]
}

#[test]
fn kmail_6_3_3() {
    for name in ["native", "wizard"] {
        let home = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/real/kmail")
            .join(name);
        let apps = scan(&Roots::under(&home, Platform::Linux));
        assert_eq!(apps.len(), 1, "{name}: {apps:#?}");
        let kmail = &apps[0];
        assert_eq!((kmail.app.id, kmail.install), ("kmail", Install::Native));
        assert_eq!(kmail.profile, home.join(".config"));
        assert_eq!(kmail.profile_name, "");
        assert!(kmail.problems.is_empty(), "{name}: {:?}", kmail.problems);
        assert_eq!(kmail.accounts, expected(), "{name}");

        let checks: Vec<Option<Check>> = kmail.accounts.iter().map(|a| a.check()).collect();
        assert_eq!(
            checks,
            [None, None, None, Some(Check::Security), None],
            "{name}"
        );
    }
}
