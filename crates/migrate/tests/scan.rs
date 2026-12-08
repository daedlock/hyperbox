//! `scan` on fake homes that hold each app's real file layout (tests/fixtures/<app>).

use hyperbox_core::contract::model::Security;
use hyperbox_migrate::{
    AccountKind, App, FoundAccount, FoundApp, Install, Os, Roots, ScanProblem, Server, SignIn, scan,
};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn linux(name: &str) -> Roots {
    Roots::under(&fixture(name), Os::Linux)
}

fn server(host: &str, port: u16, security: Option<Security>, user: &str) -> Server {
    Server {
        host: host.into(),
        port,
        security,
        user: user.into(),
    }
}

fn account<'a>(app: &'a FoundApp, address: &str) -> &'a FoundAccount {
    app.accounts
        .iter()
        .find(|a| a.address == address)
        .unwrap_or_else(|| panic!("no account {address}: {:#?}", app.accounts))
}

#[test]
fn thunderbird_profiles() {
    let apps = scan(&linux("thunderbird"));
    assert_eq!(apps.len(), 4, "{apps:#?}");
    let tb = &apps[0];
    assert_eq!((tb.app, tb.install), (App::Thunderbird, Install::Native));
    assert_eq!(
        tb.profile_name, "default-release",
        "[Install] wins over Default=1"
    );
    assert!(tb.profile.ends_with("abcd1234.default-release"));
    assert!(tb.problems.is_empty());

    let addresses: Vec<&str> = tb.accounts.iter().map(|a| a.address.as_str()).collect();
    assert_eq!(
        addresses,
        [
            "ana@example.com",
            "bruno@example.org",
            "carla@example.net",
            "dev@example.net"
        ],
        "Local Folders and the news server are not accounts"
    );
    let work = account(tb, "ana@example.com");
    assert_eq!(work.label, "Work mail", "user.js wins over prefs.js");
    assert_eq!(work.display_name.as_deref(), Some("Ana Lima"));
    assert_eq!(work.other_addresses, ["info@example.com"]);
    assert_eq!(work.sign_in, SignIn::Password);
    assert_eq!(
        work.kind,
        AccountKind::Imap {
            imap: server(
                "imap.example.com",
                993,
                Some(Security::Tls),
                "ana@example.com"
            ),
            smtp: Some(server(
                "smtp.example.com",
                587,
                Some(Security::StartTls),
                "ana@example.com"
            )),
        }
    );
    assert!(!work.needs_check());
    let pop = account(tb, "bruno@example.org");
    assert_eq!(
        (pop.kind.clone(), pop.label.as_str()),
        (AccountKind::Pop, "Home POP")
    );
    assert!(!pop.needs_check());
    let gmail = account(tb, "carla@example.net");
    assert_eq!(
        (gmail.kind.clone(), gmail.sign_in),
        (AccountKind::Google, SignIn::OAuth)
    );
    let plain = account(tb, "dev@example.net");
    assert!(
        plain.needs_check(),
        "a server with no encryption must be checked"
    );
    assert!(matches!(&plain.kind, AccountKind::Imap { imap, .. } if imap.security.is_none()));

    let old = &apps[1];
    assert_eq!(
        old.profile_name, "old",
        "the second profile of the same app"
    );
    assert_eq!(
        old.accounts[0].display_name.as_deref(),
        Some("Ana L\u{e9}a \u{1f600}")
    );
    assert!(old.accounts[0].needs_check(), "no socketType and no port");

    let flatpak = &apps[2];
    assert_eq!(
        (flatpak.app, flatpak.install),
        (App::Thunderbird, Install::Flatpak)
    );
    let club = account(flatpak, "femi@example.org");
    assert_eq!(club.label, "Club");
    assert_eq!(club.sign_in, SignIn::Password);
    assert_eq!(
        club.kind,
        AccountKind::Imap {
            imap: server("mail.example.org", 143, Some(Security::StartTls), "femi"),
            smtp: Some(server(
                "mail.example.org",
                587,
                Some(Security::StartTls),
                "femi"
            )),
        }
    );
    assert!(!club.needs_check());

    let bb = &apps[3];
    assert_eq!((bb.app, bb.install), (App::Betterbird, Install::Flatpak));
    assert_eq!(bb.accounts[0].kind, AccountKind::Microsoft);
    assert_eq!(bb.accounts[0].sign_in, SignIn::OAuth);
}

/// A copy of a fixture home, to change in a test.
fn copy_home(name: &str) -> tempfile::TempDir {
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
    }
    let home = tempfile::tempdir().unwrap();
    copy(&fixture(name), home.path());
    home
}

#[test]
fn a_config_file_that_does_not_read_is_a_problem() {
    use std::os::unix::fs::PermissionsExt;
    let home = copy_home("claws");
    let accountrc = home.path().join(".claws-mail/accountrc");
    std::fs::set_permissions(&accountrc, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&accountrc).is_ok() {
        // Running as root: permissions do not stop it, so there is nothing to see.
        return;
    }
    let apps = scan(&Roots::under(home.path(), Os::Linux));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    assert!(apps[0].accounts.is_empty());
    assert_eq!(
        apps[0].problems,
        [ScanProblem::Unreadable { path: accountrc }]
    );
}

#[test]
fn passwords_are_never_read() {
    // The fixtures hold password files and keys; nothing of them is in what a scan gives.
    for name in ["thunderbird", "claws"] {
        let text = format!("{:?}", scan(&linux(name)));
        assert!(!text.contains("never-read"), "{name}: {text}");
    }
}

#[test]
fn geary_accounts() {
    let apps = scan(&linux("geary"));
    assert_eq!(apps.len(), 2, "{apps:#?}");
    let geary = &apps[0];
    assert_eq!((geary.app, geary.install), (App::Geary, Install::Native));
    let addresses: Vec<&str> = geary.accounts.iter().map(|a| a.address.as_str()).collect();
    assert_eq!(
        addresses,
        [
            "jane@example.com",
            "jane.d@example.org",
            "jane@goa.example.net"
        ]
    );
    let work = &geary.accounts[0];
    assert_eq!(work.label, "Work");
    assert_eq!(work.display_name.as_deref(), Some("Jane Doe"));
    assert_eq!(work.other_addresses, ["jd@example.com"]);
    assert_eq!(
        work.kind,
        AccountKind::Imap {
            imap: server(
                "imap.example.com",
                993,
                Some(Security::Tls),
                "jane@example.com"
            ),
            smtp: Some(server(
                "smtp.example.com",
                587,
                Some(Security::StartTls),
                "jane@example.com"
            )),
        },
        "use-incoming takes the IMAP login"
    );
    assert_eq!(geary.accounts[1].kind, AccountKind::Google);
    assert_eq!(
        geary.accounts[2].kind,
        AccountKind::Imap {
            imap: server("imap.goa.example.net", 1993, Some(Security::Tls), "jane"),
            smtp: Some(server(
                "smtp.goa.example.net",
                587,
                Some(Security::StartTls),
                "jane"
            )),
        }
    );

    let flatpak = &apps[1];
    assert_eq!(flatpak.install, Install::Flatpak);
    assert_eq!(flatpak.accounts[0].kind, AccountKind::Microsoft);
}

#[test]
fn kmail_accounts() {
    let apps = scan(&linux("kmail"));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    let kmail = &apps[0];
    assert_eq!(kmail.app, App::KMail);
    let work = (kmail.accounts.iter())
        .find(|a| a.kind != AccountKind::Pop)
        .unwrap();
    assert_eq!(work.address, "alice@example.com");
    assert_eq!(work.label, "Work IMAP");
    assert_eq!(work.other_addresses, ["alice.e@example.com"]);
    assert_eq!(
        work.kind,
        AccountKind::Imap {
            imap: server(
                "imap.example.com",
                993,
                Some(Security::Tls),
                "alice@example.com"
            ),
            smtp: Some(server(
                "smtp.example.com",
                587,
                Some(Security::StartTls),
                "alice@example.com"
            )),
        }
    );
    assert!(kmail.accounts.iter().any(|a| a.kind == AccountKind::Pop));
    assert_eq!(kmail.accounts.len(), 2);
}

#[test]
fn evolution_accounts() {
    let apps = scan(&linux("evolution"));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    let evolution = &apps[0];
    let work = account(evolution, "alex@example.com");
    assert_eq!(work.label, "Work");
    assert_eq!(
        work.other_addresses,
        ["alex.e@example.com", "other@example.com"]
    );
    assert_eq!(
        work.kind,
        AccountKind::Imap {
            imap: server(
                "imap.example.com",
                993,
                Some(Security::Tls),
                "alex@example.com"
            ),
            smtp: Some(server(
                "smtp.example.com",
                587,
                Some(Security::StartTls),
                "alex@example.com"
            )),
        }
    );
    let google = account(evolution, "alex@example.org");
    assert_eq!(
        (google.kind.clone(), google.sign_in),
        (AccountKind::Google, SignIn::OAuth)
    );
    assert_eq!(
        evolution.accounts.len(),
        2,
        "the local store is not an account"
    );
}

#[test]
fn claws_accounts() {
    let apps = scan(&linux("claws"));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    let claws = &apps[0];
    let work = account(claws, "ada@example.com");
    assert_eq!(work.label, "Work");
    assert_eq!(
        work.kind,
        AccountKind::Imap {
            imap: server(
                "imap.example.com",
                993,
                Some(Security::Tls),
                "ada@example.com"
            ),
            smtp: Some(server(
                "smtp.example.com",
                587,
                Some(Security::StartTls),
                "ada@example.com"
            )),
        }
    );
    assert_eq!(account(claws, "ada@example.org").kind, AccountKind::Pop);
    assert_eq!(
        account(claws, "ada.g@example.net").kind,
        AccountKind::Google
    );
    assert_eq!(account(claws, "ada.g@example.net").sign_in, SignIn::OAuth);
}

#[test]
fn the_linux_apps_are_not_looked_for_on_a_mac() {
    for name in ["geary", "kmail", "evolution"] {
        assert!(scan(&Roots::under(&fixture(name), Os::MacOs)).is_empty());
    }
}

#[test]
fn thunderbird_on_a_mac() {
    let home = tempfile::tempdir().unwrap();
    let base = home.path().join("Library/Thunderbird");
    let from = fixture("thunderbird").join(".thunderbird");
    std::fs::create_dir_all(base.join("abcd1234.default-release")).unwrap();
    std::fs::copy(from.join("profiles.ini"), base.join("profiles.ini")).unwrap();
    std::fs::copy(
        from.join("abcd1234.default-release/prefs.js"),
        base.join("abcd1234.default-release/prefs.js"),
    )
    .unwrap();
    let apps = scan(&Roots::under(home.path(), Os::MacOs));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    assert_eq!(apps[0].app, App::Thunderbird);
    assert_eq!(apps[0].accounts.len(), 4);
}

#[test]
fn an_empty_home_has_nothing() {
    let home = tempfile::tempdir().unwrap();
    for os in [Os::Linux, Os::MacOs] {
        assert!(scan(&Roots::under(home.path(), os)).is_empty());
    }
}

#[test]
fn the_scan_is_fast() {
    let start = std::time::Instant::now();
    for name in ["thunderbird", "geary", "kmail", "evolution", "claws"] {
        scan(&linux(name));
    }
    // These scans take milliseconds. The limit is high so that a loaded machine (several
    // builds at once) does not fail it; only a scan that reads mail is that slow.
    assert!(start.elapsed() < std::time::Duration::from_secs(10));
}
