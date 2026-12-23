//! What every client of `CLIENTS` must do, with no test code of its own (docs/adr/0027). Each
//! client brings the files its real app wrote, in a home folder at their real place:
//! `tests/fixtures/real/<id>/native/` (a Linux location; `macos/` for an app only on macOS,
//! `windows/` for an app only on Windows: its registry keys are `reg export` files in the home's
//! `Registry` folder), and
//! `expected.txt`, the accounts the scan must find there. Then, for every client:
//! - the scan of the fixture finds exactly the expected accounts, from this client only;
//! - the same files at each of the client's locations, on its platform, give the same accounts
//!   with that location's install (the first location wins when two are one folder), and on
//!   another platform none, unless the client looks in the same folder there;
//! - each config file cut short, cut at random, with random bytes, empty, a folder, a FIFO, a link
//!   that loops, too large or with no permission never panics or hangs the scan, and gives no
//!   account that is not expected;
//! - a profile whose files are all empty, all unreadable, all too large or all looping links, a
//!   folder that is a looping link, and no folder at all give no account.
//!
//! Every other home that a real app wrote (`tests/fixtures/real/<id>/<install>/`: `flatpak…`,
//! `snap…`, `tarball…`, `macos…`, `windows…`, `windows-store…`) finds its own `expected.txt`, in
//! a location of that install.
//!
//! `HYPERBOX_BLESS=<id>/<install>` writes that home's `expected.txt` from the scan
//! (`HYPERBOX_BLESS=<id>`: each home of the client; `all`: every home), and the other homes are
//! still checked. Compare a written file with what the app shows before you commit it. The support matrix in docs/adr/0027 is made from `CLIENTS`: a
//! failing `the_support_matrix_is_in_the_adr` prints the table to paste.
//!
//! Unix only: the fixtures use Unix links and modes. Windows homes are read here with the
//! Windows folders and registry exports.
#![cfg(unix)]

use hyperbox_migrate::{
    CLIENTS, FoundAccount, FoundApp, Install, Location, MailClient, Platform, Registry, Roots,
    ScanProblem, scan,
};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

/// A scan that takes longer is a hang: a scan takes milliseconds, and this limit leaves room for
/// a loaded machine.
const HANG: Duration = Duration::from_secs(20);

/// The read limit of a config file (docs/adr/0027).
const MAX_CONFIG: u64 = 8 * 1024 * 1024;

fn manifest() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// A client's fixture home and the platform it is for.
fn fixture(client: &dyn MailClient) -> (PathBuf, Platform) {
    let base = manifest().join("tests/fixtures/real").join(client.app().id);
    let linux = base.join("native");
    let windows = base.join("windows");
    if linux.is_dir() {
        (linux, Platform::Linux)
    } else if !base.join("macos").is_dir() && windows.is_dir() {
        (windows, Platform::Windows)
    } else {
        (base.join("macos"), Platform::MacOs)
    }
}

/// The system of a real home, by its name: `macos…`, `windows…`, else Linux.
fn platform_of(name: &str) -> Platform {
    if name.starts_with("macos") {
        Platform::MacOs
    } else if name.starts_with("windows") {
        Platform::Windows
    } else {
        Platform::Linux
    }
}

/// The client's location that holds the fixture's files, and its folder there.
fn fixture_location(client: &dyn MailClient) -> (Location, PathBuf) {
    let (home, platform) = fixture(client);
    let roots = Roots::under(&home, platform);
    client
        .locations()
        .iter()
        .filter(|l| l.platform == platform)
        .map(|l| (*l, l.dir(&roots)))
        .find(|(_, dir)| dir.is_dir())
        .unwrap_or_else(|| {
            panic!(
                "{}: no location of the client in {}",
                client.app().id,
                home.display()
            )
        })
}

/// What the scan found, with each profile's folder relative to its location's folder, so the
/// same files give the same text at every location.
#[derive(Debug, PartialEq)]
#[allow(dead_code)] // Read through Debug, the text of `expected.txt`.
struct Seen {
    app: &'static str,
    profile: PathBuf,
    profile_name: String,
    accounts: Vec<FoundAccount>,
    problems: Vec<ScanProblem>,
}

fn seen(apps: &[FoundApp], roots: &Roots) -> String {
    let list: Vec<Seen> = apps
        .iter()
        .map(|a| Seen {
            app: a.app.id,
            profile: a
                .profile
                .strip_prefix(location_of(a, roots).1)
                .unwrap()
                .to_path_buf(),
            profile_name: a.profile_name.clone(),
            accounts: a.accounts.clone(),
            problems: a.problems.clone(),
        })
        .collect();
    format!("{list:#?}\n")
}

/// The client of a found app.
fn client_of(app: &FoundApp) -> &'static dyn MailClient {
    *CLIENTS.iter().find(|c| c.app() == app.app).unwrap()
}

/// The location of the found app's client whose folder holds the profile, and that folder: of
/// the locations with that folder, the one of the found install.
fn location_of(app: &FoundApp, roots: &Roots) -> (Location, PathBuf) {
    let client = client_of(app);
    client
        .locations()
        .iter()
        .filter(|l| l.platform == roots.platform)
        .map(|l| (*l, l.dir(roots)))
        .filter(|(_, dir)| app.profile.starts_with(dir))
        .max_by_key(|(l, dir)| (dir.as_os_str().len(), l.install == app.install))
        .unwrap_or_else(|| panic!("{} is in no location: {app:#?}", app.profile.display()))
}

/// Every file of a fixture home, relative to it, but its `expected.txt`.
fn fixture_files(home: &Path) -> Vec<PathBuf> {
    let mut files = files_under(home);
    files.retain(|f| f != Path::new("expected.txt"));
    files
}

/// Every file under a folder, relative to it.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap())
            .collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                walk(root, &entry.path(), out);
            } else if kind.is_file() {
                out.push(entry.path().strip_prefix(root).unwrap().to_path_buf());
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out
}

/// Copies a folder, except one folder in it (the location's, which goes elsewhere).
fn copy_except(from: &Path, to: &Path, skip: &Path) {
    if from == skip {
        return;
    }
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_except(&entry.path(), &target, skip);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A new home with the client's fixture files at `location`: the files of the fixture's own
/// location go to `location`'s folder, the others (GNOME Online Accounts' file) stay where they
/// are. Returns the home, its roots and the location's folder in it.
fn home_at(client: &dyn MailClient, location: &Location) -> (tempfile::TempDir, Roots, PathBuf) {
    let (fixture_home, _) = fixture(client);
    let (_, fixture_dir) = fixture_location(client);
    let home = tempfile::tempdir().unwrap();
    let roots = Roots::under(home.path(), location.platform);
    copy_except(&fixture_home, home.path(), &fixture_dir);
    let dir = location.dir(&roots);
    copy_except(&fixture_dir, &dir, Path::new(""));
    (home, roots, dir)
}

/// The scan, run on a thread so that a hang fails the test instead of blocking it.
fn scan_within(roots: &Roots, what: &str) -> Vec<FoundApp> {
    let roots = roots.clone();
    let (send, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(scan(&roots));
    });
    answer
        .recv_timeout(HANG)
        .unwrap_or_else(|_| panic!("{what}: the scan panicked or did not end"))
}

/// Whether `HYPERBOX_BLESS` asks to write the `expected.txt` of a home ("thunderbird/snap"):
/// `all`, the client's id, or the home's own name. Only the named homes are written; the others
/// are still checked, so a change in another app's result cannot be written over by mistake.
fn bless(home: &str) -> bool {
    std::env::var("HYPERBOX_BLESS").is_ok_and(|asked| {
        asked == "all" || asked == home || home.starts_with(&format!("{asked}/"))
    })
}

/// The names of the folders in a folder, sorted; files (a `.DS_Store`) are not homes.
fn folders(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The expected text of a client, or `None` while it is being written.
fn expected(client: &dyn MailClient) -> Option<String> {
    let (home, _) = fixture(client);
    let path = home.join("expected.txt");
    let name = home
        .strip_prefix(manifest().join("tests/fixtures/real"))
        .unwrap();
    if bless(&name.to_string_lossy()) {
        let roots = Roots::under(&home, fixture(client).1);
        std::fs::write(&path, seen(&scan(&roots), &roots)).unwrap();
        return None;
    }
    Some(std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "{}: no {}; HYPERBOX_BLESS={} writes it",
            client.app().id,
            path.display(),
            client.app().id
        )
    }))
}

/// The install the scan gives for the files at `location`: the first location of the client
/// on that platform with the same folder.
fn install_at(client: &dyn MailClient, location: &Location, roots: &Roots) -> Install {
    let dir = location.dir(roots);
    client
        .locations()
        .iter()
        .find(|l| l.platform == location.platform && same_folder(&l.dir(roots), &dir))
        .unwrap()
        .install
}

/// One folder: the same path, or two names of it on a disk that ignores case (a Mac's), where
/// the Flatpak IDs `org.mozilla.Thunderbird` and `org.mozilla.thunderbird` are one folder.
fn same_folder(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    a == b
        || matches!(
            (std::fs::metadata(a), std::fs::metadata(b)),
            (Ok(a), Ok(b)) if (a.dev(), a.ino()) == (b.dev(), b.ino())
        )
}

#[test]
fn every_client_finds_its_expected_accounts() {
    for client in CLIENTS {
        let id = client.app().id;
        let Some(expected) = expected(*client) else {
            continue;
        };
        let (home, platform) = fixture(*client);
        let (location, _) = fixture_location(*client);
        let roots = Roots::under(&home, platform);
        let apps = scan(&roots);
        assert!(
            apps.iter().any(|a| !a.accounts.is_empty()),
            "{id}: the fixture has no account"
        );
        assert!(
            apps.iter()
                .all(|a| a.app == client.app() && a.install == location.install),
            "{id}: another app or install found: {apps:#?}"
        );
        assert!(
            apps.iter().all(|a| a.problems.is_empty()),
            "{id}: {apps:#?}"
        );
        assert_eq!(seen(&apps, &roots), expected, "{id}");
    }
}

#[test]
fn every_location_finds_the_accounts() {
    for client in CLIENTS {
        let Some(expected) = expected(*client) else {
            continue;
        };
        for location in client.locations() {
            let (_home, roots, dir) = home_at(*client, location);
            let what = format!("{} at {}", client.app().id, dir.display());
            let apps = scan_within(&roots, &what);
            let install = install_at(*client, location, &roots);
            assert!(
                apps.iter()
                    .all(|a| a.app == client.app() && a.install == install),
                "{what}: expected {install:?} of this app only: {apps:#?}"
            );
            assert_eq!(seen(&apps, &roots), expected, "{what}");
            // On the other platforms the folder is found only when the client looks there too
            // (Claws Mail's `~/.claws-mail`).
            for platform in [Platform::Linux, Platform::MacOs, Platform::Windows] {
                let other = Roots::under(&roots.home, platform);
                if platform == location.platform
                    || client
                        .locations()
                        .iter()
                        .any(|l| l.platform == platform && l.dir(&other) == dir)
                {
                    continue;
                }
                let apps = scan_within(&other, &what);
                assert!(
                    apps.iter().all(|a| a.accounts.is_empty()),
                    "{what}: found on {platform:?}: {apps:#?}"
                );
            }
        }
    }
}

/// The kind of install that a home of the real app was made with, by its folder's name:
/// `flatpak…`, `snap…`, `windows-store…`, else native (`native`, `tarball…`, `macos…`,
/// `windows…`).
fn install_kind(install: Install) -> &'static str {
    match install {
        Install::Native => "native",
        Install::Flatpak(_) => "flatpak",
        Install::Snap(_) => "snap",
        Install::Store(_) => "store",
    }
}

fn kind_of(name: &str) -> &'static str {
    if name.starts_with("windows-store") {
        return "store";
    }
    ["flatpak", "snap"]
        .into_iter()
        .find(|k| name.starts_with(k))
        .unwrap_or("native")
}

#[test]
fn every_real_home_finds_its_expected_accounts() {
    // Each home that a real app wrote, in each install it ran in: the scan finds its
    // `expected.txt` (checked against what the app shows), in a location of that install.
    let real = manifest().join("tests/fixtures/real");
    let (mut homes, mut checked, mut blessed) = (0, 0, 0);
    // Every folder is a client's: a home under another name would never be checked.
    for id in folders(&real) {
        assert!(
            CLIENTS.iter().any(|c| c.app().id == id),
            "real/{id} is no client's"
        );
    }
    for client in CLIENTS {
        for name in folders(&real.join(client.app().id)) {
            let variant = real.join(client.app().id).join(&name);
            let what = format!("{}/{name}", client.app().id);
            homes += 1;
            let expected = variant.join("expected.txt");
            let bless = bless(&what);
            assert!(
                bless || expected.is_file(),
                "{what}: no expected.txt; HYPERBOX_BLESS={what} writes it"
            );
            let platform = platform_of(&name);
            let kind = kind_of(&name);
            let roots = Roots::under(&variant, platform);
            let apps = scan(&roots);
            if bless {
                std::fs::write(&expected, seen(&apps, &roots)).unwrap();
                blessed += 1;
                continue;
            }
            checked += 1;
            assert!(
                apps.iter().any(|a| a.app == client.app()),
                "{what}: nothing found: {apps:#?}"
            );
            // A home can hold another app too (Betterbird beside Thunderbird).
            for app in &apps {
                // The location of the install the app ran in holds the profile. The scan names
                // the first location with that folder (a Flatpak in the home folder is native).
                let client = client_of(app);
                let dir = location_of(app, &roots).1;
                let location = client
                    .locations()
                    .iter()
                    .find(|l| {
                        l.platform == platform
                            && l.dir(&roots) == dir
                            && install_kind(l.install) == kind
                    })
                    .unwrap_or_else(|| {
                        panic!("{what}: no {kind} location holds {}", dir.display())
                    });
                assert_eq!(app.install, install_at(client, location, &roots), "{what}");
            }
            assert_eq!(
                seen(&apps, &roots),
                std::fs::read_to_string(&expected).unwrap(),
                "{what}"
            );
        }
    }
    let asked = std::env::var("HYPERBOX_BLESS").ok();
    assert!(
        asked.is_none() || blessed > 0,
        "HYPERBOX_BLESS={asked:?} names no home: give <id>, <id>/<install> or all"
    );
    assert!(
        checked + blessed == homes && homes >= CLIENTS.len(),
        "{checked} of {homes} real homes"
    );
}

/// The addresses of the expected accounts.
fn expected_addresses(client: &dyn MailClient) -> Vec<String> {
    let (home, platform) = fixture(client);
    scan(&Roots::under(&home, platform))
        .iter()
        .flat_map(|a| a.accounts.iter().map(|a| a.address.clone()))
        .collect()
}

/// A changed file gives no account that the fixture does not have. A cut may leave the start of
/// an address ("alice@exa"); a change never adds one.
fn assert_no_new_account(apps: &[FoundApp], expected: &[String], what: &str) {
    for account in apps.iter().flat_map(|a| &a.accounts) {
        assert!(
            expected
                .iter()
                .any(|e| e.starts_with(account.address.as_str())),
            "{what}: an account that is not in the fixture: {account:#?}"
        );
    }
}

/// xorshift64*: small, seeded, so a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Bytes that matter to the parsers, to put in at random places.
const TOKENS: &[&[u8]] = &[
    b"\n",
    b"\r\n",
    b"[",
    b"]",
    b"=",
    b"\\",
    b"\"",
    b"user_pref(\"",
    b"<",
    b">",
    b"@",
    b",",
    b";",
    b"\x00",
    b"\xff\xfe",
    b"999999999999999999999",
    b"-1",
    b"/../../",
];

fn mangle(rng: &mut Rng, bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    for _ in 0..=rng.below(8) {
        let at = rng.below(out.len() + 1);
        match rng.below(4) {
            0 => {
                let token = TOKENS[rng.below(TOKENS.len())];
                out.splice(at..at, token.iter().copied());
            }
            1 if !out.is_empty() => {
                let end = (at + rng.below(32)).min(out.len());
                out.drain(at.min(out.len())..end);
            }
            2 if at < out.len() => out[at] = rng.next() as u8,
            _ => {
                let noise: Vec<u8> = (0..rng.below(64)).map(|_| rng.next() as u8).collect();
                out.splice(at..at, noise);
            }
        }
    }
    out
}

/// Where a file is cut, as a write that stopped part-way cuts it: around each line end, and at
/// 32 places between.
fn cuts(bytes: &[u8]) -> Vec<usize> {
    let mut ends: Vec<usize> = bytes
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .flat_map(|(at, _)| [at.saturating_sub(1), at, at + 1])
        .chain((0..=32).map(|i| bytes.len() * i / 32))
        .filter(|end| *end <= bytes.len())
        .collect();
    ends.sort_unstable();
    ends.dedup();
    ends
}

/// Each client's own check, on a thread of its own: the clients run at once.
fn for_each_client(check: fn(&'static dyn MailClient)) {
    std::thread::scope(|scope| {
        for client in CLIENTS {
            std::thread::Builder::new()
                .name(client.app().id.into())
                .spawn_scoped(scope, move || check(*client))
                .unwrap();
        }
    });
}

#[test]
fn cut_and_random_bytes_never_panic() {
    for_each_client(|client| {
        let id = client.app().id;
        let (_, platform) = fixture(client);
        let location = fixture_location(client).0;
        let (home, roots, _) = home_at(client, &location);
        let expected = expected_addresses(client);
        let mut rng = Rng(0x5eed_0002 ^ id.len() as u64);
        assert_eq!(roots.platform, platform);
        for file in fixture_files(home.path()) {
            let path = home.path().join(&file);
            let bytes = std::fs::read(&path).unwrap();
            let mut inputs: Vec<Vec<u8>> = cuts(&bytes)
                .into_iter()
                .map(|e| bytes[..e].to_vec())
                .collect();
            for _ in 0..12 {
                let mangled = mangle(&mut rng, &bytes);
                let cut = rng.below(mangled.len() + 1);
                inputs.push(mangled[..cut].to_vec());
                inputs.push(mangled);
            }
            for input in inputs {
                std::fs::write(&path, &input).unwrap();
                let what = format!(
                    "{id}: {} as {:?}",
                    file.display(),
                    String::from_utf8_lossy(&input)
                );
                let apps = scan(&roots);
                // A random change can make any value; only a cut must keep the addresses.
                if bytes.starts_with(&input) {
                    assert_no_new_account(&apps, &expected, &what);
                }
            }
            std::fs::write(&path, &bytes).unwrap();
        }
    });
}

/// A file that does not read, in each way it can happen.
#[derive(Debug, Clone, Copy)]
enum Broken {
    Empty,
    Folder,
    Fifo,
    LinkLoop,
    TooLarge,
    NoPermission,
}

const BROKEN: [Broken; 6] = [
    Broken::Empty,
    Broken::Folder,
    Broken::Fifo,
    Broken::LinkLoop,
    Broken::TooLarge,
    Broken::NoPermission,
];

/// Breaks the file. `false` when the break does not stop a read here (no permission, as root).
fn break_file(path: &Path, how: Broken) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match how {
        Broken::Empty => std::fs::write(path, b"").unwrap(),
        Broken::Folder => {
            std::fs::remove_file(path).unwrap();
            std::fs::create_dir(path).unwrap();
        }
        Broken::Fifo => {
            std::fs::remove_file(path).unwrap();
            let made = std::process::Command::new("mkfifo")
                .arg(path)
                .status()
                .unwrap();
            assert!(made.success());
        }
        Broken::LinkLoop => {
            std::fs::remove_file(path).unwrap();
            std::os::unix::fs::symlink(path, path).unwrap();
        }
        Broken::TooLarge => std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_len(MAX_CONFIG + 1)
            .unwrap(),
        Broken::NoPermission => {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
            if std::fs::read(path).is_ok() {
                return false;
            }
        }
    }
    true
}

/// Puts the file back as it was.
fn mend(path: &Path, bytes: &[u8]) {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir(path).unwrap(),
        Ok(_) => {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).ok();
            std::fs::remove_file(path).unwrap();
        }
        Err(_) => {}
    }
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn a_file_that_does_not_read_never_panics() {
    for_each_client(|client| {
        let id = client.app().id;
        let location = fixture_location(client).0;
        let (home, roots, _) = home_at(client, &location);
        let expected = expected_addresses(client);
        for file in fixture_files(home.path()) {
            let path = home.path().join(&file);
            let bytes = std::fs::read(&path).unwrap();
            for how in BROKEN {
                if !break_file(&path, how) {
                    mend(&path, &bytes);
                    continue;
                }
                let what = format!("{id}: {} {how:?}", file.display());
                let apps = scan_within(&roots, &what);
                assert_no_new_account(&apps, &expected, &what);
                for problem in apps.iter().flat_map(|a| &a.problems) {
                    assert_eq!(
                        problem,
                        &ScanProblem::Unreadable { path: path.clone() },
                        "{what}: a problem with another file"
                    );
                }
                mend(&path, &bytes);
            }
        }
    });
}

#[test]
fn a_broken_profile_gives_no_account() {
    for_each_client(|client| {
        let id = client.app().id;
        for location in client.locations() {
            for how in BROKEN {
                let (home, roots, dir) = home_at(client, location);
                let mut broke = true;
                for file in fixture_files(home.path()) {
                    broke &= break_file(&home.path().join(file), how);
                }
                if !broke {
                    continue;
                }
                let what = format!("{id}: every file at {} {how:?}", dir.display());
                let apps = scan_within(&roots, &what);
                assert!(
                    apps.iter().all(|a| a.accounts.is_empty()),
                    "{what}: {apps:#?}"
                );
            }
            // The location's folder: a link that loops, and none at all.
            for looping in [true, false] {
                let (_home, roots, dir) = home_at(client, location);
                std::fs::remove_dir_all(&dir).unwrap();
                if looping {
                    std::os::unix::fs::symlink(&dir, &dir).unwrap();
                }
                let what = format!("{id}: {} looping {looping}", dir.display());
                let apps = scan_within(&roots, &what);
                assert!(
                    apps.iter().all(|a| a.accounts.is_empty()),
                    "{what}: {apps:#?}"
                );
            }
        }
    });
}

#[test]
fn a_half_written_profile_never_panics() {
    for_each_client(|client| {
        let id = client.app().id;
        let location = fixture_location(client).0;
        let (home, roots, _) = home_at(client, &location);
        let expected = expected_addresses(client);
        for file in fixture_files(home.path()) {
            let path = home.path().join(file);
            let bytes = std::fs::read(&path).unwrap();
            std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
        }
        let what = format!("{id}: every file cut in half");
        assert_no_new_account(&scan_within(&roots, &what), &expected, &what);
    });
}

/// The columns of the support matrix: each location is in one.
const COLUMNS: [(&str, Platform, &str); 6] = [
    ("Linux", Platform::Linux, "native"),
    ("Linux Flatpak", Platform::Linux, "flatpak"),
    ("Linux Snap", Platform::Linux, "snap"),
    ("macOS", Platform::MacOs, "native"),
    ("Windows", Platform::Windows, "native"),
    ("Windows Store", Platform::Windows, "store"),
];

fn column(location: &Location) -> &'static str {
    let install = install_kind(location.install);
    COLUMNS
        .iter()
        .find(|(_, platform, kind)| *platform == location.platform && *kind == install)
        .map(|(name, _, _)| *name)
        .unwrap_or_else(|| panic!("no column of the matrix for {location:?}: add one"))
}

/// A location's folder as the matrix shows it: from `~`, and on Windows from the folders'
/// variables (`%APPDATA%\Thunderbird`) or the registry key (`HKCU\Software\…`).
fn shown(location: &Location, platform: Platform) -> String {
    if platform != Platform::Windows {
        return location
            .dir(&Roots::under(Path::new("~"), platform))
            .display()
            .to_string();
    }
    let roots = Roots {
        home: "%USERPROFILE%".into(),
        config_home: "%USERPROFILE%/.config".into(),
        app_data: "%APPDATA%".into(),
        local_app_data: "%LOCALAPPDATA%".into(),
        registry: Registry::Exports("HKCU".into()),
        platform,
    };
    location
        .dir(&roots)
        .display()
        .to_string()
        .replace('/', "\\")
}

/// The support matrix of `CLIENTS`: each app's folders for each platform and install.
fn matrix() -> String {
    let mut out = String::from("| App |");
    for (name, _, _) in COLUMNS {
        out.push_str(&format!(" {name} |"));
    }
    out.push_str("\n| --- |");
    out.push_str(&" --- |".repeat(COLUMNS.len()));
    out.push('\n');
    for client in CLIENTS {
        out.push_str(&format!("| {} |", client.app().name));
        for (name, platform, _) in COLUMNS {
            let cell: Vec<String> = client
                .locations()
                .iter()
                .filter(|l| column(l) == name)
                .map(|l| format!("`{}`", shown(l, platform)))
                .collect();
            let cell = if cell.is_empty() {
                "none".to_owned()
            } else {
                cell.join("<br>")
            };
            out.push_str(&format!(" {cell} |"));
        }
        out.push('\n');
    }
    out
}

#[test]
fn the_support_matrix_is_in_the_adr() {
    let adr = manifest().join("../../docs/adr/0027-accounts-from-other-mail-apps.md");
    let text = std::fs::read_to_string(&adr).unwrap();
    let (start, end) = (
        "<!-- support-matrix:start -->\n",
        "<!-- support-matrix:end -->",
    );
    let table = text
        .split_once(start)
        .and_then(|(_, rest)| rest.split_once(end))
        .map(|(table, _)| table);
    let expected = matrix();
    assert!(
        table == Some(expected.as_str()),
        "the support matrix in {} is not the one of CLIENTS. Paste this between the markers:\n\n{expected}",
        adr.display()
    );
}

#[test]
fn every_location_is_well_formed() {
    let mut ids = Vec::new();
    for client in CLIENTS {
        let app = client.app();
        assert!(
            !ids.contains(&app.id),
            "{}: two clients with this id",
            app.id
        );
        ids.push(app.id);
        assert!(!client.locations().is_empty(), "{}: no location", app.id);
        for (i, location) in client.locations().iter().enumerate() {
            assert!(
                !location.path.starts_with('/') && !location.path.contains(".."),
                "{}: {location:?} must stay under its base",
                app.id
            );
            assert!(
                !client.locations()[..i].contains(location),
                "{}: {location:?} twice",
                app.id
            );
            column(location);
        }
    }
}
