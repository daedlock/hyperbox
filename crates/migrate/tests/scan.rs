//! `scan` on fake homes that hold each app's real file layout (tests/fixtures/<app>).

use hyperbox_core::contract::model::{FolderRole, Security};
use hyperbox_migrate::{
    AccountKind, App, FoundAccount, FoundApp, Install, LocalStore, MaildirFlavor, Os, Roots,
    ScanProblem, Server, SignIn, StoreFormat, scan,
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

fn paths(store: &LocalStore) -> Vec<String> {
    store.folders.iter().map(|f| f.path.join("/")).collect()
}

fn role(store: &LocalStore, path: &str) -> Option<FolderRole> {
    store
        .folders
        .iter()
        .find(|f| f.path.join("/") == path)
        .unwrap_or_else(|| panic!("no folder {path}"))
        .role
}

fn account<'a>(app: &'a FoundApp, address: &str) -> &'a FoundAccount {
    app.accounts
        .iter()
        .find(|a| a.address == address)
        .unwrap_or_else(|| panic!("no account {address}: {:#?}", app.accounts))
}

#[test]
fn thunderbird_profile() {
    let apps = scan(&linux("thunderbird"));
    assert_eq!(apps.len(), 3, "{apps:#?}");
    let tb = &apps[0];
    assert_eq!((tb.app, tb.install), (App::Thunderbird, Install::Native));
    assert_eq!(
        tb.profile_name, "default-release",
        "[Install] wins over Default=1"
    );
    assert!(tb.profile.ends_with("abcd1234.default-release"));

    let addresses: Vec<&str> = tb.accounts.iter().map(|a| a.address.as_str()).collect();
    assert_eq!(
        addresses,
        [
            "ana@example.com",
            "bruno@example.org",
            "carla@example.net",
            "dev@example.net"
        ]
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

    // Local Folders and the POP account's maildir store; never the IMAP cache.
    assert_eq!(tb.local.len(), 2);
    let pop_store = &tb.local[0];
    assert_eq!(pop_store.label, "Home POP");
    assert_eq!(
        pop_store.format,
        StoreFormat::Maildir {
            flavor: MaildirFlavor::Thunderbird
        }
    );
    assert_eq!(paths(pop_store), ["Inbox"]);
    let local = &tb.local[1];
    assert_eq!(
        (local.label.as_str(), local.format),
        ("Local Folders", StoreFormat::Mbox)
    );
    assert_eq!(
        paths(local),
        [
            "Archives",
            "Archives/2019",
            "Archives/Ki/ds",
            "Drafts",
            "Inbox",
            "Trash",
            "Unsent Messages"
        ]
    );
    assert_eq!(role(local, "Inbox"), Some(FolderRole::Inbox));
    assert_eq!(role(local, "Drafts"), Some(FolderRole::Drafts));
    assert_eq!(role(local, "Archives"), Some(FolderRole::Archive));
    assert_eq!(role(local, "Archives/2019"), None);
    for store in &tb.local {
        for folder in &store.folders {
            let text = folder.location.to_string_lossy();
            assert!(!text.contains("ImapMail"), "{text}");
            assert!(!text.ends_with(".msf"), "{text}");
        }
    }
    assert!(
        local
            .folders
            .iter()
            .find(|f| f.path == ["Inbox"])
            .unwrap()
            .bytes
            > 0
    );

    assert_eq!(tb.signatures.len(), 2);
    assert_eq!(tb.signatures[0].address, "ana@example.com");
    assert!(tb.signatures[0].is_html);
    assert_eq!(
        tb.signatures[0].body,
        "<p>Ana Lima<br>\n<i>Example \"Co\"</i></p>"
    );
    assert_eq!(tb.signatures[1].address, "bruno@example.org");
    assert!(!tb.signatures[1].is_html);
    assert_eq!(tb.signatures[1].body, "Bruno Costa\n-- \nsent from home");

    let old = &apps[1];
    assert_eq!(old.profile_name, "old");
    assert_eq!(
        old.accounts[0].display_name.as_deref(),
        Some("Ana L\u{e9}a \u{1f600}")
    );
    assert!(old.accounts[0].needs_check(), "no socketType and no port");

    let bb = &apps[2];
    assert_eq!((bb.app, bb.install), (App::Betterbird, Install::Flatpak));
    assert_eq!(bb.accounts[0].kind, AccountKind::Microsoft);
    assert_eq!(bb.accounts[0].sign_in, SignIn::OAuth);
    assert!(bb.local.is_empty());
}

#[test]
fn thunderbird_running() {
    // No process list: the lock link is all Hyperbox knows.
    assert!(scan(&linux("thunderbird"))[0].running);
    let proc_dir = tempfile::tempdir().unwrap();
    let mut roots = linux("thunderbird");
    roots.proc_dir = Some(proc_dir.path().to_path_buf());
    assert!(!scan(&roots)[0].running, "the lock's process is gone");
    std::fs::create_dir(proc_dir.path().join("424242")).unwrap();
    assert!(scan(&roots)[0].running, "the lock's process runs");
    std::fs::remove_dir(proc_dir.path().join("424242")).unwrap();
    // A Flatpak copy has another process id: its name tells.
    std::fs::create_dir(proc_dir.path().join("77")).unwrap();
    std::fs::write(proc_dir.path().join("77/comm"), "thunderbird\n").unwrap();
    assert!(scan(&roots)[0].running);
    assert!(!scan(&roots)[1].running, "the old profile has no lock");
    assert!(!scan(&roots)[2].running, "Betterbird has no lock");
}

/// A copy of a fixture home, links too, to change in a test.
fn copy_home(name: &str) -> tempfile::TempDir {
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            let kind = entry.file_type().unwrap();
            if kind.is_symlink() {
                let link = std::fs::read_link(entry.path()).unwrap();
                std::os::unix::fs::symlink(link, target).unwrap();
            } else if kind.is_dir() {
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

/// Another process that holds a POSIX lock on a file, as a running Thunderbird holds
/// `.parentlock`. The lock goes when the value is dropped.
struct LockHolder {
    child: std::process::Child,
    out: std::io::BufReader<std::process::ChildStdout>,
}

impl LockHolder {
    fn hold(path: &Path) -> LockHolder {
        use std::io::BufRead;
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "lock_holder", "--nocapture", "--test-threads=1"])
            .env("HYPERBOX_TEST_HOLD_LOCK", path)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        // The test runner writes "test lock_holder ... " before the holder's own words.
        while out.read_line(&mut line).unwrap() > 0 {
            if line.trim_end().ends_with("hyperbox-lock-held") {
                return LockHolder { child, out };
            }
            line.clear();
        }
        let _ = child.wait();
        panic!("the lock holder did not start");
    }
}

impl Drop for LockHolder {
    fn drop(&mut self) {
        use std::io::Read;
        drop(self.child.stdin.take());
        let _ = self.out.read_to_end(&mut Vec::new());
        let _ = self.child.wait();
    }
}

/// Not a check: the process that [`LockHolder`] starts. Without its variable it does nothing.
#[test]
fn lock_holder() {
    use std::io::Read;
    let Some(path) = std::env::var_os("HYPERBOX_TEST_HOLD_LOCK") else {
        return;
    };
    let file = std::fs::File::options()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    rustix::fs::fcntl_lock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive).unwrap();
    println!("hyperbox-lock-held");
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
}

#[test]
fn the_profile_lock_tells_whether_thunderbird_runs() {
    let home = copy_home("thunderbird");
    let profile = home.path().join(".thunderbird/abcd1234.default-release");
    let parentlock = profile.join(".parentlock");
    std::fs::write(&parentlock, "").unwrap();
    // No process list, as on macOS: the old way trusted the `lock` link alone.
    let roots = Roots::under(home.path(), Os::Linux);
    // A `lock` link that a crash left: the lock itself is free.
    assert!(!scan(&roots)[0].running, "a free lock is not a running app");
    let holder = LockHolder::hold(&parentlock);
    assert!(scan(&roots)[0].running, "the lock is held");
    std::fs::remove_file(profile.join("lock")).unwrap();
    assert!(scan(&roots)[0].running, "the held lock alone tells");
    drop(holder);
    assert!(!scan(&roots)[0].running, "the app ended");
}

#[test]
fn a_sandboxed_copy_is_not_found_by_its_lock_process_id() {
    let home = copy_home("thunderbird");
    let profile = home
        .path()
        .join(".var/app/eu.betterbird.Betterbird/.thunderbird/bb.default");
    // The id counts in the sandbox's process space: on the host, 2 is another process.
    std::os::unix::fs::symlink("127.0.1.1:+2", profile.join("lock")).unwrap();
    let proc_dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(proc_dir.path().join("2")).unwrap();
    std::fs::write(proc_dir.path().join("2/comm"), "kthreadd\n").unwrap();
    let mut roots = Roots::under(home.path(), Os::Linux);
    roots.proc_dir = Some(proc_dir.path().to_path_buf());
    let betterbird = |roots: &Roots| {
        scan(roots)
            .into_iter()
            .find(|a| a.app == App::Betterbird)
            .unwrap()
    };
    assert!(!betterbird(&roots).running);
    std::fs::create_dir(proc_dir.path().join("90")).unwrap();
    std::fs::write(proc_dir.path().join("90/comm"), "betterbird\n").unwrap();
    assert!(betterbird(&roots).running);
}

#[test]
fn geary_accounts() {
    let apps = scan(&linux("geary"));
    assert_eq!(apps.len(), 2, "{apps:#?}");
    let geary = &apps[0];
    assert_eq!((geary.app, geary.install), (App::Geary, Install::Native));
    assert!(geary.local.is_empty(), "geary.db is a server copy");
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
    assert_eq!(geary.signatures.len(), 1);
    assert_eq!(
        geary.signatures[0].body,
        "<div>Jane Doe<br>Example Inc.</div>"
    );
    assert!(geary.signatures[0].is_html);

    let flatpak = &apps[1];
    assert_eq!(flatpak.install, Install::Flatpak);
    assert_eq!(flatpak.accounts[0].kind, AccountKind::Microsoft);
}

#[test]
fn kmail_accounts_and_local_mail() {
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
    assert_eq!(kmail.local.len(), 1);
    let local = &kmail.local[0];
    assert_eq!(local.label, "Local Folders");
    assert_eq!(
        local.format,
        StoreFormat::Maildir {
            flavor: MaildirFlavor::Kde
        }
    );
    assert_eq!(paths(local), ["inbox", "inbox/lists", "sent-mail", "trash"]);
    assert_eq!(role(local, "sent-mail"), Some(FolderRole::Sent));
    assert_eq!(
        kmail.signatures.len(),
        1,
        "a command signature is never taken"
    );
    assert_eq!(kmail.signatures[0].body, "Alice\n--\nExample Corp");
    assert!(!kmail.signatures[0].is_html);
}

#[test]
fn evolution_accounts_and_local_mail() {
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
    assert_eq!(
        evolution.signatures.len(),
        1,
        "a script signature is never taken"
    );
    assert_eq!(evolution.signatures[0].body, "<b>Alex</b> Example");
    assert!(evolution.signatures[0].is_html);
    let local = &evolution.local[0];
    assert_eq!(local.label, "On This Computer");
    assert_eq!(paths(local), ["Inbox", "Inbox/Sub", "Projects/a.b", "Sent"]);
    assert_eq!(role(local, "Sent"), Some(FolderRole::Sent));
    assert_eq!(role(local, "Inbox/Sub"), None);
    for folder in &local.folders {
        assert!(!folder.location.to_string_lossy().contains(".cache"));
    }
}

#[test]
fn claws_accounts_and_mh_folders() {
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
    assert_eq!(
        claws.signatures.len(),
        1,
        "a command signature is never taken"
    );
    assert_eq!(claws.signatures[0].body, "Ada\nExample Ltd");
    let mailbox = &claws.local[0];
    assert_eq!(
        (mailbox.label.as_str(), mailbox.format),
        ("Mailbox", StoreFormat::Mh)
    );
    assert_eq!(paths(mailbox), ["inbox", "inbox/lists", "sent", "draft"]);
    assert_eq!(role(mailbox, "sent"), Some(FolderRole::Sent));
    assert_eq!(role(mailbox, "draft"), Some(FolderRole::Drafts));
}

#[test]
fn apple_mail_local_mailboxes() {
    let apps = scan(&Roots::under(&fixture("applemail"), Os::MacOs));
    assert_eq!(apps.len(), 1, "{apps:#?}");
    let mail = &apps[0];
    assert_eq!(mail.app, App::AppleMail);
    assert!(mail.profile.ends_with("V10"), "the newest store");
    let labels: Vec<&str> = mail.local.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(labels, ["On My Mac", "anna@pop.example.com"]);
    assert_eq!(paths(&mail.local[0]), ["Projects", "Projects/Sub"]);
    assert_eq!(paths(&mail.local[1]), ["INBOX"]);
    assert_eq!(role(&mail.local[1], "INBOX"), Some(FolderRole::Inbox));
    // The Linux apps are not looked for on a Mac, and Apple Mail not on Linux.
    assert!(scan(&Roots::under(&fixture("applemail"), Os::Linux)).is_empty());
    assert!(scan(&Roots::under(&fixture("kmail"), Os::MacOs)).is_empty());
}

#[test]
fn apple_mail_without_full_disk_access() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let mail = home.path().join("Library/Mail");
    std::fs::create_dir_all(mail.join("V10/Mailboxes")).unwrap();
    std::fs::set_permissions(&mail, std::fs::Permissions::from_mode(0o000)).unwrap();
    let readable = std::fs::read_dir(&mail).is_ok();
    let apps = scan(&Roots::under(home.path(), Os::MacOs));
    std::fs::set_permissions(&mail, std::fs::Permissions::from_mode(0o755)).unwrap();
    if readable {
        // Running as root: permissions do not stop it, so there is nothing to see.
        return;
    }
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0].problems, [ScanProblem::NeedsAccess { path: mail }]);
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
