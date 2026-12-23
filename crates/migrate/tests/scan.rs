//! `scan` on fake homes that hold each app's real file layout (tests/fixtures/<app>).
//!
//! Unix only: The scan reads Linux and macOS homes only (docs/adr/0027); its fixtures use Unix links and modes.
#![cfg(unix)]

use hyperbox_core::contract::model::Security;
use hyperbox_migrate::{
    AccountKind, Check, FoundAccount, FoundApp, Install, Platform, Roots, ScanProblem, Server,
    SignIn, scan,
};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn linux(name: &str) -> Roots {
    Roots::under(&fixture(name), Platform::Linux)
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
    assert_eq!((tb.app.id, tb.install), ("thunderbird", Install::Native));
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
    assert_eq!(plain.check(), Some(Check::Security), "why: the encryption");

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
    assert_eq!(
        old.accounts[0].check(),
        Some(Check::Missing),
        "no SMTP server: a value is missing"
    );

    let flatpak = &apps[2];
    // The old Flatpak ID. On a disk that ignores case (a Mac's) its folder is the new ID's too,
    // and the scan names the first location with that folder.
    let folded = fixture("thunderbird")
        .join(".var/app/org.mozilla.thunderbird")
        .is_dir();
    let id = if folded {
        "org.mozilla.thunderbird"
    } else {
        "org.mozilla.Thunderbird"
    };
    assert_eq!(
        (flatpak.app.id, flatpak.install),
        ("thunderbird", Install::Flatpak(id))
    );
    let club = account(flatpak, "femi@example.org");
    assert_eq!(club.label, "Club");
    assert_eq!(club.sign_in, SignIn::Password);
    assert_eq!(
        club.kind,
        AccountKind::Imap {
            imap: server("imap.example.org", 143, Some(Security::StartTls), "femi.o"),
            smtp: Some(server(
                "mail.example.org",
                587,
                Some(Security::StartTls),
                "femi"
            )),
        },
        "realhostname and realuserName win over hostname and userName"
    );
    assert!(!club.needs_check());
    assert_eq!(flatpak.profile_name, "", "a lone profile has no name");

    let bb = &apps[3];
    assert_eq!(
        (bb.app.id, bb.install),
        ("betterbird", Install::Flatpak("eu.betterbird.Betterbird"))
    );
    assert_eq!(bb.accounts[0].kind, AccountKind::Microsoft);
    assert_eq!(bb.accounts[0].sign_in, SignIn::OAuth);
}

/// Copies a folder and all it holds.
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

/// A copy of a fixture home, to change in a test.
fn copy_home(name: &str) -> tempfile::TempDir {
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
    let apps = scan(&Roots::under(home.path(), Platform::Linux));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    assert!(apps[0].accounts.is_empty());
    assert_eq!(
        apps[0].problems,
        [ScanProblem::Unreadable { path: accountrc }]
    );
}

#[test]
fn a_config_file_that_is_a_fifo_does_not_block_the_scan() {
    let home = copy_home("claws");
    let accountrc = home.path().join(".claws-mail/accountrc");
    std::fs::remove_file(&accountrc).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(&accountrc)
        .status()
        .unwrap();
    assert!(made.success());
    let roots = Roots::under(home.path(), Platform::Linux);
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || send.send(scan(&roots)).unwrap());
    let apps = receive
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the scan waited on the FIFO");
    assert_eq!(apps.len(), 1, "{apps:#?}");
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
    assert_eq!((geary.app.id, geary.install), ("geary", Install::Native));
    let addresses: Vec<&str> = geary.accounts.iter().map(|a| a.address.as_str()).collect();
    assert_eq!(
        addresses,
        // Geary's order: by `ordinal`, then the folders with none.
        [
            "jane@office.example.net",
            "jane@example.com",
            "jane.d@example.org",
            "jane@goa.example.net"
        ]
    );
    let work = account(geary, "jane@example.com");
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
    assert_eq!(
        account(geary, "jane.d@example.org").kind,
        AccountKind::Google
    );
    assert_eq!(
        account(geary, "jane@goa.example.net").kind,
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

    assert_eq!(
        (
            account(geary, "jane@office.example.net").kind.clone(),
            account(geary, "jane@office.example.net").sign_in
        ),
        (AccountKind::Microsoft, SignIn::OAuth),
        "GOA's Microsoft 365 provider is ms_graph"
    );

    let flatpak = &apps[1];
    assert_eq!(flatpak.install, Install::Flatpak("org.gnome.Geary"));
    assert_eq!(flatpak.accounts[0].kind, AccountKind::Microsoft);
}

#[test]
fn kmail_accounts() {
    let apps = scan(&linux("kmail"));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    let kmail = &apps[0];
    assert_eq!(kmail.app.id, "kmail");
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
        account(claws, "ada.apop@example.org").kind,
        AccountKind::Pop,
        "APOP (use_apop_auth on protocol 0) is POP"
    );
    // A file of Claws before 3.14 (no config_version) numbers the protocols as Sylpheed does.
    assert!(matches!(
        account(claws, "old.imap@example.com").kind,
        AccountKind::Imap { .. }
    ));
    assert_eq!(
        account(claws, "old.apop@example.org").kind,
        AccountKind::Pop
    );
    assert_eq!(claws.accounts.len(), 6);
    assert_eq!(
        account(claws, "ada.g@example.net").kind,
        AccountKind::Google
    );
    assert_eq!(account(claws, "ada.g@example.net").sign_in, SignIn::OAuth);
}

#[test]
fn the_linux_apps_are_not_looked_for_on_a_mac() {
    for name in ["geary", "kmail", "evolution"] {
        assert!(scan(&Roots::under(&fixture(name), Platform::MacOs)).is_empty());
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
    let apps = scan(&Roots::under(home.path(), Platform::MacOs));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    assert_eq!(apps[0].app.id, "thunderbird");
    assert_eq!(apps[0].accounts.len(), 4);
}

#[test]
fn the_other_mozilla_installs() {
    // One profile in each base: its name is not shown.
    let profile = fixture("thunderbird").join(".var/app/org.mozilla.Thunderbird/.thunderbird");
    for (os, base, app, install) in [
        (
            Platform::Linux,
            ".mozilla/seamonkey",
            "seamonkey",
            Install::Native,
        ),
        (
            Platform::Linux,
            "snap/thunderbird/common/.thunderbird",
            "thunderbird",
            Install::Snap("thunderbird"),
        ),
        (
            Platform::MacOs,
            "Library/Application Support/SeaMonkey",
            "seamonkey",
            Install::Native,
        ),
    ] {
        let home = tempfile::tempdir().unwrap();
        copy(&profile, &home.path().join(base));
        let apps = scan(&Roots::under(home.path(), os));
        assert_eq!(apps.len(), 1, "{base}: {apps:#?}");
        assert_eq!((apps[0].app.id, apps[0].install), (app, install), "{base}");
        assert_eq!(
            apps[0].profile_name, "",
            "{base}: a lone profile has no name"
        );
        assert_eq!(apps[0].accounts[0].address, "femi@example.org", "{base}");
    }
}

#[test]
fn kmail_sign_in_numbers() {
    // The numbers are MailTransport's (`mailtransport.kcfg`): 3 is DIGEST-MD5 (a password), 4
    // is GSSAPI (Kerberos), 9 is XOAUTH2.
    let config = fixture("kmail").join(".config");
    for (auth, sign_in) in [
        (3, SignIn::Password),
        (4, SignIn::Other),
        (9, SignIn::OAuth),
    ] {
        let home = tempfile::tempdir().unwrap();
        let to = home.path().join(".var/app/org.kde.kontact/config");
        copy(&config, &to);
        let rc = to.join("akonadi_imap_resource_0rc");
        let text = std::fs::read_to_string(&rc).unwrap();
        std::fs::write(
            &rc,
            text.replace("Authentication=1", &format!("Authentication={auth}")),
        )
        .unwrap();
        let apps = scan(&Roots::under(home.path(), Platform::Linux));
        assert_eq!(apps.len(), 1, "{auth}: {apps:#?}");
        assert_eq!(
            (apps[0].app.id, apps[0].install),
            ("kmail", Install::Flatpak("org.kde.kontact"))
        );
        assert_eq!(
            account(&apps[0], "alice@example.com").sign_in,
            sign_in,
            "{auth}"
        );
    }
}

#[test]
fn an_empty_home_has_nothing() {
    let home = tempfile::tempdir().unwrap();
    for platform in [Platform::Linux, Platform::MacOs] {
        assert!(scan(&Roots::under(home.path(), platform)).is_empty());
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

/// The read limits of the scan (docs/adr/0027): a config file, and a small one.
const MAX_CONFIG: u64 = 8 * 1024 * 1024;
const MAX_SMALL: u64 = 1024 * 1024;

/// Makes a file this long. The new bytes are zeros and take no disk space.
fn grow(path: &Path, len: u64) {
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(len)
        .unwrap();
}

#[test]
fn a_config_file_over_its_limit_is_a_problem() {
    let home = copy_home("claws");
    let roots = Roots::under(home.path(), Platform::Linux);
    let accountrc = home.path().join(".claws-mail/accountrc");
    grow(&accountrc, MAX_CONFIG);
    assert_eq!(
        scan(&roots)[0].accounts.len(),
        6,
        "a file at its limit reads"
    );
    grow(&accountrc, MAX_CONFIG + 1);
    let apps = scan(&roots);
    assert_eq!(apps.len(), 1, "{apps:#?}");
    assert!(apps[0].accounts.is_empty());
    assert_eq!(
        apps[0].problems,
        [ScanProblem::Unreadable { path: accountrc }]
    );
}

#[test]
fn a_small_config_file_over_its_limit_is_a_problem() {
    let home = copy_home("evolution");
    let roots = Roots::under(home.path(), Platform::Linux);
    let source = home.path().join(".config/evolution/sources/acct-1.source");
    grow(&source, MAX_SMALL);
    let apps = scan(&roots);
    assert!(apps[0].problems.is_empty(), "a file at its limit reads");
    account(&apps[0], "alex@example.com");
    grow(&source, MAX_SMALL + 1);
    let apps = scan(&roots);
    assert_eq!(apps.len(), 1, "{apps:#?}");
    assert!(
        !apps[0]
            .accounts
            .iter()
            .any(|a| a.address == "alex@example.com"),
        "{apps:#?}"
    );
    assert_eq!(apps[0].problems, [ScanProblem::Unreadable { path: source }]);
}

#[test]
fn a_config_file_in_a_link_loop_is_a_problem() {
    let home = copy_home("claws");
    let accountrc = home.path().join(".claws-mail/accountrc");
    let other = home.path().join(".claws-mail/other");
    std::fs::remove_file(&accountrc).unwrap();
    std::os::unix::fs::symlink(&other, &accountrc).unwrap();
    std::os::unix::fs::symlink(&accountrc, &other).unwrap();
    let apps = scan(&Roots::under(home.path(), Platform::Linux));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    assert!(apps[0].accounts.is_empty());
    assert_eq!(
        apps[0].problems,
        [ScanProblem::Unreadable { path: accountrc }]
    );
}

#[test]
fn a_profile_folder_in_a_link_loop_gives_no_account() {
    let home = tempfile::tempdir().unwrap();
    let base = home.path().join(".thunderbird");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(
        base.join("profiles.ini"),
        "[Profile0]\nName=loop\nIsRelative=1\nPath=loop\nDefault=1\n",
    )
    .unwrap();
    let profile = base.join("loop");
    std::os::unix::fs::symlink(&profile, &profile).unwrap();
    let roots = Roots::under(home.path(), Platform::Linux);
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || send.send(scan(&roots)).unwrap());
    let apps = receive
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the scan did not end, or it panicked");
    assert!(apps.iter().all(|a| a.accounts.is_empty()), "{apps:#?}");
    // The folder once: not each file in it (`user.js` is not there at all), and not once more
    // for the profile, though Thunderbird and Betterbird both read the folder.
    let problems: Vec<&ScanProblem> = apps.iter().flat_map(|a| &a.problems).collect();
    assert_eq!(
        problems,
        [&ScanProblem::Unreadable { path: profile }],
        "{apps:#?}"
    );
    assert_eq!(apps.len(), 1, "{apps:#?}");
}

/// A profile folder without permission, as another user's: one problem, the folder.
#[test]
fn a_profile_folder_that_does_not_open_is_one_problem() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let base = home.path().join(".thunderbird");
    let profile = base.join("x.default");
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(
        base.join("profiles.ini"),
        "[Profile0]\nName=default\nIsRelative=1\nPath=x.default\nDefault=1\n",
    )
    .unwrap();
    std::fs::write(profile.join("prefs.js"), "").unwrap();
    std::fs::set_permissions(&profile, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(profile.join("prefs.js")).is_ok() {
        // Running as root: permissions do not stop it, so there is nothing to see.
        return;
    }
    let apps = scan(&Roots::under(home.path(), Platform::Linux));
    std::fs::set_permissions(&profile, std::fs::Permissions::from_mode(0o755)).unwrap();
    let problems: Vec<&ScanProblem> = apps.iter().flat_map(|a| &a.problems).collect();
    assert_eq!(
        problems,
        [&ScanProblem::Unreadable { path: profile }],
        "{apps:#?}"
    );
    assert_eq!(apps.len(), 1, "{apps:#?}");
}

#[test]
fn kmail_accounts_in_a_full_config_folder() {
    // `~/.config` holds the files of every app. The folder's order is the disk's, so other
    // files are made before and after KMail's.
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join(".config");
    let others = |from: usize| {
        for i in from..from + 2048 {
            std::fs::write(config.join(format!("app{i}rc")), "[General]\n").unwrap();
        }
    };
    std::fs::create_dir_all(&config).unwrap();
    others(0);
    copy(&fixture("kmail").join(".config"), &config);
    others(2048);
    let apps = scan(&Roots::under(home.path(), Platform::Linux));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    account(&apps[0], "alice@example.com");
    assert_eq!(apps[0].accounts.len(), 2, "{apps:#?}");
}

#[test]
fn a_prefs_file_with_long_lists_scans_fast() {
    // An account written many times in the account list, with a long identity list, and many
    // accounts with a long SMTP server list: each list must be read once, not per account.
    let home = tempfile::tempdir().unwrap();
    let base = home.path().join(".thunderbird");
    std::fs::create_dir_all(base.join("p")).unwrap();
    std::fs::write(base.join("profiles.ini"), "[Profile0]\nPath=p\n").unwrap();
    let many =
        |item: &dyn Fn(usize) -> String, n: usize| (0..n).map(item).collect::<Vec<_>>().join(",");
    let mut prefs = String::new();
    let mut pref = |key: &str, value: &str| {
        prefs.push_str(&format!("user_pref(\"{key}\", \"{value}\");\n"));
    };
    let accounts = format!(
        "{},{}",
        many(&|_| "a".into(), 200_000),
        many(&|k| format!("b{k}"), 20_000)
    );
    pref("mail.accountmanager.accounts", &accounts);
    pref("mail.account.a.server", "s");
    pref("mail.account.a.identities", &many(&|_| "i".into(), 200_000));
    for k in 0..20_000 {
        pref(&format!("mail.account.b{k}.server"), "s");
        pref(&format!("mail.account.b{k}.identities"), "i");
    }
    pref("mail.server.s.type", "imap");
    pref("mail.server.s.hostname", "imap.example.com");
    pref("mail.identity.i.useremail", "x@example.com");
    pref("mail.smtpservers", &many(&|k| format!("t{k}"), 200_000));
    std::fs::write(base.join("p/prefs.js"), prefs).unwrap();
    let roots = Roots::under(home.path(), Platform::Linux);
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || send.send(scan(&roots)).unwrap());
    // It takes well under a second. The limit is high so that a loaded machine does not fail it.
    let apps = receive
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the scan was too slow");
    assert_eq!(apps.len(), 1, "{apps:#?}");
    assert_eq!(
        apps[0].accounts.len(),
        64,
        "at most 64 accounts of a profile"
    );
    assert_eq!(apps[0].accounts[0].address, "x@example.com");
}

#[test]
fn a_name_that_is_the_address_is_no_name() {
    // Evolution and other apps often hold the address as the person's name. Hyperbox must never
    // send with the address as the sender name, for any app: the scan drops it.
    for name in ["alex@example.com", "  ALEX@Example.COM ", "", "   "] {
        let home = copy_home("evolution");
        let source = home.path().join(".config/evolution/sources/id-1.source");
        let text = std::fs::read_to_string(&source).unwrap();
        std::fs::write(
            &source,
            text.replace("Name=Alex Example", &format!("Name={name}")),
        )
        .unwrap();
        let apps = scan(&Roots::under(home.path(), Platform::Linux));
        assert_eq!(
            account(&apps[0], "alex@example.com").display_name,
            None,
            "{name:?}"
        );
    }
    let home = copy_home("thunderbird");
    let prefs = home
        .path()
        .join(".thunderbird/abcd1234.default-release/prefs.js");
    let text = std::fs::read_to_string(&prefs).unwrap();
    std::fs::write(
        &prefs,
        text.replace(
            "\"mail.identity.id1.fullName\", \"Ana Lima\"",
            "\"mail.identity.id1.fullName\", \" Ana@Example.com\"",
        ),
    )
    .unwrap();
    let apps = scan(&Roots::under(home.path(), Platform::Linux));
    assert_eq!(account(&apps[0], "ana@example.com").display_name, None);
    // A real name keeps its case and its inner spaces, and loses the spaces around it.
    let home = copy_home("evolution");
    let source = home.path().join(".config/evolution/sources/id-1.source");
    let text = std::fs::read_to_string(&source).unwrap();
    std::fs::write(
        &source,
        text.replace("Name=Alex Example", "Name=  Alex  E. "),
    )
    .unwrap();
    let apps = scan(&Roots::under(home.path(), Platform::Linux));
    assert_eq!(
        account(&apps[0], "alex@example.com")
            .display_name
            .as_deref(),
        Some("Alex  E.")
    );
}

#[test]
fn betterbird_and_claws_on_a_mac() {
    // The folders the Mac apps write: Betterbird shares Thunderbird's (betterbird.eu/support),
    // Claws Mail from Homebrew or MacPorts keeps its Linux folder (`get_rc_dir` in utils.c).
    let home = tempfile::tempdir().unwrap();
    let profile = home.path().join("Library/Thunderbird/bb.default");
    copy(
        &fixture("thunderbird").join(".var/app/org.mozilla.Thunderbird/.thunderbird"),
        &home.path().join("Library/Thunderbird"),
    );
    let ini = home.path().join("Library/Thunderbird/profiles.ini");
    let text = std::fs::read_to_string(&ini).unwrap();
    let dir = text
        .lines()
        .find_map(|l| l.strip_prefix("Path="))
        .unwrap()
        .to_owned();
    std::fs::rename(home.path().join("Library/Thunderbird").join(&dir), &profile).unwrap();
    std::fs::write(
        &ini,
        text.replace(&format!("Path={dir}"), "Path=bb.default"),
    )
    .unwrap();
    std::fs::write(
        profile.join("compatibility.ini"),
        "[Compatibility]\nLastAppDir=/Applications/Betterbird.app/Contents/MacOS\n",
    )
    .unwrap();
    copy(&fixture("claws"), home.path());
    let apps = scan(&Roots::under(home.path(), Platform::MacOs));
    let found: Vec<(&str, Install, &Path)> = apps
        .iter()
        .map(|a| (a.app.id, a.install, a.profile.as_path()))
        .collect();
    assert_eq!(
        found,
        [
            ("betterbird", Install::Native, profile.as_path()),
            (
                "claws",
                Install::Native,
                home.path().join(".claws-mail").as_path()
            ),
        ],
        "{apps:#?}"
    );
}

#[test]
fn the_xdg_folders_follow_xdg_config_home() {
    // `$XDG_CONFIG_HOME` is not `~/.config`: the XDG apps and Geary's GNOME Online Accounts are
    // there, and the same files in `~/.config` are not read.
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("cfg");
    for app in ["geary", "evolution", "kmail"] {
        copy(&fixture(app).join(".config"), &config);
        copy(&fixture(app).join(".config"), &home.path().join(".config"));
    }
    // GNOME Online Accounts only where `$XDG_CONFIG_HOME` is: Geary reads it there.
    std::fs::remove_dir_all(home.path().join(".config/goa-1.0")).unwrap();
    copy(
        &fixture("thunderbird").join(".thunderbird"),
        &config.join("thunderbird"),
    );
    let roots = Roots {
        config_home: config.clone(),
        ..Roots::under(home.path(), Platform::Linux)
    };
    let apps = scan(&roots);
    let ids: Vec<&str> = apps.iter().map(|a| a.app.id).collect();
    assert_eq!(
        ids,
        ["thunderbird", "thunderbird", "geary", "kmail", "evolution"],
        "{apps:#?}"
    );
    assert!(
        apps.iter().all(|a| a.profile.starts_with(&config)),
        "{apps:#?}"
    );
    let geary = &apps[2];
    assert!(
        geary
            .accounts
            .iter()
            .any(|a| a.address == "jane@goa.example.net"),
        "the GOA account: {geary:#?}"
    );
}

#[test]
fn a_profile_reached_through_a_link_is_read_once() {
    // The Snap's own folder, and `~/.thunderbird` as a link to it.
    let home = tempfile::tempdir().unwrap();
    let snap = home.path().join("snap/thunderbird/common/.thunderbird");
    copy(&fixture("thunderbird").join(".thunderbird"), &snap);
    std::os::unix::fs::symlink(&snap, home.path().join(".thunderbird")).unwrap();
    let apps = scan(&Roots::under(home.path(), Platform::Linux));
    let found: Vec<(&str, Install)> = apps.iter().map(|a| (a.app.id, a.install)).collect();
    assert_eq!(
        found,
        [
            ("thunderbird", Install::Native),
            ("thunderbird", Install::Native)
        ],
        "each profile once, by the first location: {apps:#?}"
    );
}

#[test]
fn a_kmail_account_with_no_identity_key_is_its_login_s() {
    // KConfig leaves `UseDefaultIdentity=true` out of the file. The login has an identity of its
    // own, which is not the default one.
    let home = copy_home("kmail");
    let rc = home.path().join(".config/akonadi_imap_resource_0rc");
    let text = std::fs::read_to_string(&rc).unwrap();
    let text = text
        .replace("UserName=alice@example.com", "UserName=script@example.com")
        .replace("UseDefaultIdentity=false\n", "")
        .replace("AccountIdentity=1234567\n", "");
    std::fs::write(&rc, text).unwrap();
    let apps = scan(&Roots::under(home.path(), Platform::Linux));
    let imap: Vec<&str> = (apps[0].accounts.iter())
        .filter(|a| matches!(&a.kind, AccountKind::Imap { imap, .. } if imap.host == "imap.example.com"))
        .map(|a| a.address.as_str())
        .collect();
    assert_eq!(imap, ["script@example.com"], "{apps:#?}");
}

#[test]
fn an_address_that_is_not_an_address_is_not_offered() {
    // Claws Mail saves any address that is not empty.
    let home = copy_home("claws");
    let accountrc = home.path().join(".claws-mail/accountrc");
    let text = std::fs::read_to_string(&accountrc).unwrap();
    let addresses: Vec<String> = text
        .lines()
        .filter_map(|l| l.strip_prefix("address="))
        .map(String::from)
        .collect();
    assert!(addresses.len() >= 4, "{addresses:?}");
    let broken = ["bob", "bob@", "@example.org", "bob smith@example.org"];
    let mut text = text;
    for (old, new) in addresses.iter().zip(broken) {
        text = text.replacen(&format!("address={old}\n"), &format!("address={new}\n"), 1);
    }
    std::fs::write(&accountrc, text).unwrap();
    let apps = scan(&Roots::under(home.path(), Platform::Linux));
    let found: Vec<&str> = apps
        .iter()
        .flat_map(|a| &a.accounts)
        .map(|a| a.address.as_str())
        .collect();
    assert_eq!(found, &addresses[broken.len()..], "{apps:#?}");
}
