//! Fuzz-style checks: every cut of every fixture file, and seeded random changes of them, go
//! through each reader and config parser. Nothing may panic, hang or break the readers' own
//! rules (positions only move forward, an item's bytes are at most the limit). Seeded, so a
//! failure repeats.

use crate::config::{ini::Ini, plist, prefs::Prefs, xml};
use crate::found::{LocalFolder, LocalStore, StoreFormat};
use crate::mail::{Item, Position, Reader};
use std::path::{Path, PathBuf};

/// xorshift64*: small, seeded, good enough to pick bytes.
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
    b"\n\n",
    b"From - Mon Jan  1 00:00:00 2024\n",
    b">From ",
    b"[",
    b"]",
    b"=",
    b"\\",
    b"\\u",
    b"\\x4",
    b"\"",
    b"'",
    b"user_pref(\"",
    b"/*",
    b"<",
    b">",
    b"</",
    b"<dict>",
    b"<key>flags</key><integer>",
    b"&amp;",
    b"&#x",
    b"--b1",
    b"--b1--",
    b"boundary=\"b1\"",
    b"Content-Type: multipart/mixed;",
    b"X-Mozilla-Status: 0009\n",
    b"\x00",
    b"\xff\xfe",
    b"999999999999999999999",
    b"-1",
];

fn fixture_files() -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    collect(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &mut out,
    );
    out.sort();
    out
}

fn collect(dir: &Path, out: &mut Vec<Vec<u8>>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect(&entry.path(), out);
        } else if kind.is_file()
            && let Ok(bytes) = std::fs::read(entry.path())
        {
            out.push(bytes);
        }
    }
}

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
                let len = rng.below(64);
                let noise: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
                out.splice(at..at, noise);
            }
        }
    }
    out
}

/// Every input: each fixture, its cuts, and mangled copies with some of their cuts. `every`:
/// each cut of each file; else 64 cuts per file.
fn inputs(seed: u64, copies: usize, every: bool) -> Vec<Vec<u8>> {
    let mut rng = Rng(seed);
    let mut out = Vec::new();
    for bytes in fixture_files() {
        let step = if every { 1 } else { (bytes.len() / 64).max(1) };
        for end in (0..=bytes.len()).step_by(step) {
            out.push(bytes[..end].to_vec());
        }
        for _ in 0..copies {
            let mangled = mangle(&mut rng, &bytes);
            for _ in 0..4 {
                let end = rng.below(mangled.len() + 1);
                out.push(mangled[..end].to_vec());
            }
            out.push(mangled);
        }
    }
    for _ in 0..200 {
        let len = rng.below(512);
        out.push(
            (0..len)
                .map(|_| TOKENS[rng.below(TOKENS.len())][0])
                .collect(),
        );
    }
    out
}

fn parse_configs(bytes: &[u8]) {
    let ini = Ini::parse(bytes);
    for group in ini.groups().collect::<Vec<_>>() {
        let _ = (
            ini.list(group, "sender_mailboxes"),
            ini.int(group, "port"),
            ini.bool(group, "x"),
        );
    }
    let mut prefs = Prefs::default();
    prefs.add(bytes);
    let _ = (
        prefs.list("mail.accountmanager.accounts"),
        prefs.int("x"),
        prefs.bool("x"),
    );
    let _ = xml::parse(bytes);
    let _ = plist::top_integer(bytes, "flags");
    crate::scan::parse_for_fuzz(bytes);
    crate::mail::parse_marks_for_fuzz(bytes);
    let _ = crate::ics::join(Some("x"), &[String::from_utf8_lossy(bytes)]);
    let _ = crate::vcard::write(&[crate::vcard::Person {
        name: String::from_utf8_lossy(bytes).into_owned(),
        address: "a@example.com".into(),
    }]);
}

#[test]
fn config_parsers_never_panic() {
    for bytes in inputs(0x5eed_0001, 12, true) {
        parse_configs(&bytes);
    }
}

/// Reads `bytes` as a one-folder store of `format`, with a small message limit, and checks the
/// reader's rules.
fn read_as(dir: &Path, format: StoreFormat, bytes: &[u8], n: usize) {
    let location: PathBuf = match format {
        StoreFormat::Mbox => dir.join(format!("m{n}")),
        StoreFormat::Emlx => dir.join(format!("e{n}.mbox/Messages/7.partial.emlx")),
        _ => dir.join(format!("d{n}/cur/1.x:2,S")),
    };
    std::fs::create_dir_all(location.parent().unwrap()).unwrap();
    std::fs::write(&location, bytes).unwrap();
    let folder_dir = match format {
        StoreFormat::Mbox => location.clone(),
        StoreFormat::Emlx => dir.join(format!("e{n}.mbox")),
        _ => dir.join(format!("d{n}")),
    };
    let store = LocalStore {
        label: "fuzz".into(),
        format,
        root: dir.to_path_buf(),
        folders: vec![LocalFolder {
            path: vec!["F".into()],
            role: None,
            bytes: 0,
            location: folder_dir,
        }],
    };
    let limit = 4096;
    let mut last = Position::START;
    for item in Reader::new(store, Position::START, limit) {
        assert!(item.next() > last, "positions move forward");
        last = item.next();
        match item {
            Item::Message(m) => assert!(m.raw.len() <= bytes.len() * 2 + limit),
            Item::Problem { bytes: kept, .. } => assert!(kept.len() <= bytes.len() + limit),
            Item::Skipped { .. } => {}
            Item::Stopped { .. } => panic!("a fixture on a local disk never stops"),
        }
    }
}

#[test]
fn mail_readers_never_panic() {
    let dir = tempfile::tempdir().unwrap();
    let formats = [
        StoreFormat::Mbox,
        StoreFormat::Emlx,
        StoreFormat::Maildir {
            flavor: crate::found::MaildirFlavor::Plus,
        },
    ];
    for (n, bytes) in inputs(0x5eed_0002, 6, false).into_iter().enumerate() {
        read_as(dir.path(), formats[n % formats.len()], &bytes, n);
    }
}

#[test]
fn status_headers_and_partial_messages_never_panic() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("2")).unwrap();
    std::fs::write(dir.path().join("2/file.bin"), b"attachment").unwrap();
    for bytes in inputs(0x5eed_0003, 8, true) {
        let (out, _) = crate::mail::headers::strip_status(&bytes);
        assert!(out.len() <= bytes.len());
        let _ = crate::mail::rebuild_for_fuzz(&bytes, dir.path());
    }
}
