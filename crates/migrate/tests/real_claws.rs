//! `scan` on the files that the real Claws Mail wrote (tests/fixtures/real/claws).
//!
//! Claws Mail 4.3.1 (Debian trixie) wrote these files. Each account was made through the
//! app's own setup screens against a test mail server: Work in the first-run wizard, the
//! others in Configuration > Edit accounts > New. `home` is `accountrc` after the second exit
//! (`config_version=5`); `first-run` is the same file after the first exit
//! (`config_version=-1`), which Claws writes before it migrates. The files are the app's own
//! bytes, except that the `signature_path` values (a path in the test user's home) are empty.
//! The expected values are what Claws Mail shows for each account.

use hyperbox_core::contract::model::Security;
use hyperbox_migrate::{
    AccountKind, App, Check, FoundAccount, Install, Os, Roots, Server, SignIn, scan,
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

fn account(
    address: &str,
    display_name: &str,
    label: &str,
    kind: AccountKind,
    sign_in: SignIn,
) -> FoundAccount {
    FoundAccount {
        address: address.into(),
        display_name: Some(display_name.into()),
        label: label.into(),
        kind,
        sign_in,
        other_addresses: vec![],
    }
}

fn expected() -> Vec<FoundAccount> {
    let tls = Some(Security::Tls);
    let starttls = Some(Security::StartTls);
    vec![
        // The wizard writes `smtp_user_id`; Edit accounts > New leaves it empty, and Claws
        // then sends with the receiving user.
        account(
            "alice@example.net",
            "Alice Example",
            "Work",
            imap(
                server("mail.example.net", 993, tls, "alice@example.net"),
                server("mail.example.net", 465, tls, "alice@example.net"),
            ),
            SignIn::Password,
        ),
        // STARTTLS on both; the SMTP port 587 was set by hand (`set_smtpport=1`), the IMAP
        // port 143 is the default for STARTTLS.
        account(
            "bob@example.org",
            "Bob Example",
            "Account2",
            imap(
                server("mail.example.net", 143, starttls, "bob@example.org"),
                server("mail.example.net", 587, starttls, "bob@example.org"),
            ),
            SignIn::Password,
        ),
        // IMAP on Gmail's host with a password: Hyperbox signs in with Google.
        account(
            "carol@example.com",
            "Carol Example",
            "Gmail",
            AccountKind::Google,
            SignIn::Password,
        ),
        // POP3 (`protocol=0`), although the file also holds the unused IMAP values.
        account(
            "erin@example.org",
            "Erin Example",
            "Erin POP",
            AccountKind::Pop,
            SignIn::Password,
        ),
        // "Don't use TLS" on both servers. For SMTP Claws uses STARTTLS only when the server
        // offers it, so the person must check the security.
        account(
            "frank@example.com",
            "Frank Example",
            "Frank plain",
            imap(
                server("plain.example.org", 143, None, "frank@example.com"),
                server("plain.example.org", 25, None, "frank@example.com"),
            ),
            SignIn::Password,
        ),
        // The IMAP port 993 was typed by hand (`set_imapport=1`).
        account(
            "gina@example.net",
            "Gina Example",
            "Gina",
            imap(
                server("mail.example.net", 993, tls, "gina@example.net"),
                server("mail.example.net", 465, tls, "gina@example.net"),
            ),
            SignIn::Password,
        ),
        // OAuth2 with the provider "Google/Gmail" (`oauth2_auth_provider=1`), never
        // authorized: the settings are enough.
        account(
            "henry@example.org",
            "Henry Example",
            "Gmail OAuth",
            AccountKind::Google,
            SignIn::OAuth,
        ),
    ]
}

#[test]
fn claws_mail_4_3_1() {
    for name in ["home", "first-run"] {
        let home = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/real/claws")
            .join(name);
        let apps = scan(&Roots::under(&home, Os::Linux));
        assert_eq!(apps.len(), 1, "{name}: {apps:#?}");
        let claws = &apps[0];
        assert_eq!(
            (claws.app, claws.install),
            (App::ClawsMail, Install::Native)
        );
        assert_eq!(claws.profile, home.join(".claws-mail"));
        assert_eq!(claws.profile_name, "");
        assert!(claws.problems.is_empty(), "{name}: {:?}", claws.problems);
        assert_eq!(claws.accounts, expected(), "{name}");

        let checks: Vec<Option<Check>> = claws.accounts.iter().map(|a| a.check()).collect();
        assert_eq!(
            checks,
            [None, None, None, None, Some(Check::Security), None, None],
            "{name}"
        );
    }
}
