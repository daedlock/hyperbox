//! `scan` on the files that the real Evolution wrote (tests/fixtures/real/evolution/native).
//!
//! Evolution 3.56.2 and evolution-data-server 3.56.2 (Debian trixie) wrote these files. Each
//! account was made in Evolution's own Mail Configuration Assistant against a test mail
//! server, with the servers typed in, and one was changed after that in its Account Editor.
//! The files are the app's own bytes; only the local store's `Path=` line, which named the
//! test machine's home, was removed. The expected values are what Evolution shows for each
//! account.

use hyperbox_core::contract::model::Security;
use hyperbox_migrate::{
    AccountKind, Check, FoundAccount, FoundApp, Install, Platform, Roots, Server, SignIn, scan,
};
use std::path::{Path, PathBuf};

fn home() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/real/evolution/native")
}

fn evolution(home: &Path) -> FoundApp {
    let mut apps = scan(&Roots::under(home, Platform::Linux));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    apps.remove(0)
}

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

fn addresses(app: &FoundApp) -> Vec<&str> {
    app.accounts.iter().map(|a| a.address.as_str()).collect()
}

#[test]
fn evolution_3_56() {
    let home = home();
    let found = evolution(&home);
    assert_eq!(
        (found.app.id, found.install),
        ("evolution", Install::Native)
    );
    assert_eq!(found.profile, home.join(".config/evolution"));
    assert_eq!(found.profile_name, "");
    assert!(found.problems.is_empty(), "{:?}", found.problems);

    let tls = Some(Security::Tls);
    let starttls = Some(Security::StartTls);
    // The order of Evolution's mail view: by account name, in the language's order. The local
    // store, the search folders and the news feeds are not accounts.
    let expected = [
        // The wizard made a Google collection above the account. Its own `Method=none`
        // (the editor shows "Password") is not how it signs in: the collection's
        // `Method=Google` is, and Evolution opened the Google sign-in.
        FoundAccount {
            sign_in: SignIn::OAuth,
            ..account(
                "carol@example.com",
                "Carol Example",
                "carol@example.com",
                AccountKind::Google,
            )
        },
        // outlook.office365.com with a password: a Microsoft account for Hyperbox.
        account(
            "dave@example.net",
            "Dave Example",
            "dave@example.net",
            AccountKind::Microsoft,
        ),
        // POP on mail.example.net:995: shown, but Hyperbox cannot add it.
        account(
            "erin@example.org",
            "Erin Example",
            "erin@example.org",
            AccountKind::Pop,
        ),
        // "No encryption" on both servers.
        account(
            "frank@example.com",
            "Frank Example",
            "frank@example.com",
            imap(
                server("plain.example.org", 143, None, "frank@example.com"),
                server("plain.example.org", 25, None, "frank@example.com"),
            ),
        ),
        // imap.gmail.com, changed to Password and PLAIN in the Account Editor: no collection.
        account(
            "gina@example.net",
            "Gina Example",
            "Gmail (password)",
            AccountKind::Google,
        ),
        account(
            "bob@example.org",
            "Bob Example",
            "Personal",
            imap(
                server("mail.example.net", 143, starttls, "bob@example.org"),
                server("mail.example.net", 587, starttls, "bob@example.org"),
            ),
        ),
        // The alias from the Identity page's Aliases list.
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
    ];
    assert_eq!(found.accounts, expected);

    let checks: Vec<Option<Check>> = found.accounts.iter().map(FoundAccount::check).collect();
    assert_eq!(
        checks,
        [None, None, None, Some(Check::Security), None, None, None]
    );
}

/// A copy of the real home in a temporary folder, to change one file of it.
fn copy_of_home() -> tempfile::TempDir {
    let copy = tempfile::tempdir().unwrap();
    let from = home().join(".config/evolution");
    let to = copy.path().join(".config/evolution");
    std::fs::create_dir_all(to.join("mail")).unwrap();
    std::fs::create_dir_all(to.join("sources")).unwrap();
    for entry in std::fs::read_dir(from.join("sources")).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), to.join("sources").join(entry.file_name())).unwrap();
    }
    copy
}

fn source(home: &Path, uid: &str) -> PathBuf {
    home.join(".config/evolution/sources")
        .join(format!("{uid}.source"))
}

/// The first `Enabled=true` of a source (its `[Data Source]` group) set to false, as the
/// Accounts window's check box writes it.
fn turn_off(home: &Path, uid: &str) {
    let path = source(home, uid);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("Enabled=true"));
    std::fs::write(&path, text.replacen("Enabled=true", "Enabled=false", 1)).unwrap();
}

#[test]
fn an_account_that_is_off_is_not_listed() {
    let copy = copy_of_home();
    // frank's mail account.
    turn_off(copy.path(), "fbc1b5af56d71b46069dd06abc9447fb4ef73761");
    // carol's Google collection: the mail account below it is off with it.
    turn_off(copy.path(), "7fe1669dbfbb4e652d958c8b19ccfec4802626ec");
    assert_eq!(
        addresses(&evolution(copy.path())),
        [
            "dave@example.net",
            "erin@example.org",
            "gina@example.net",
            "bob@example.org",
            "alice@example.net"
        ]
    );
}

#[test]
fn a_collection_with_mail_off_hides_its_account() {
    let copy = copy_of_home();
    let path = source(copy.path(), "7fe1669dbfbb4e652d958c8b19ccfec4802626ec");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("MailEnabled=true", "MailEnabled=false")).unwrap();
    assert!(!addresses(&evolution(copy.path())).contains(&"carol@example.com"));
}

#[test]
fn a_removed_account_is_not_listed() {
    let copy = copy_of_home();
    // The mail account's file is gone; its identity and transport files stay.
    std::fs::remove_file(source(
        copy.path(),
        "f3d9b2848da7a8a7ea3427797eff25141589801f",
    ))
    .unwrap();
    assert!(!addresses(&evolution(copy.path())).contains(&"dave@example.net"));
    assert_eq!(evolution(copy.path()).accounts.len(), 6);
}
