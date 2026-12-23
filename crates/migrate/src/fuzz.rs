//! Fuzz-style checks of the shared config parsers (INI, prefs, registry exports, SQLite with
//! its WAL): every cut of every fixture file, and seeded
//! random changes of them. Nothing may panic or hang. Seeded, so a failure repeats. Each
//! client's reader gets the same through the scan, in `tests/conformance.rs`.

use crate::config::{ini::Ini, mailbox, prefs::Prefs, registry::RegTree, sqlite};
use std::path::Path;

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
    b"@",
    b",",
    b"[Account: ",
    b"[Identity #",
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
/// the cuts of [`cuts`]; else 64 cuts per file.
fn inputs(seed: u64, copies: usize, every: bool) -> Vec<Vec<u8>> {
    let mut rng = Rng(seed);
    let mut out = Vec::new();
    for bytes in fixture_files() {
        let ends = if every {
            cuts(&bytes)
        } else {
            (0..=bytes.len())
                .step_by((bytes.len() / 64).max(1))
                .collect()
        };
        for end in ends {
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

/// Where a file is cut, as a write that stopped part-way cuts it. A small file is cut at every
/// byte. A large one (a real app's prefs.js) is cut at each line end, one byte on each side, and
/// at 256 places between: every byte would parse the whole file once per byte, minutes for the
/// real-app fixtures.
fn cuts(bytes: &[u8]) -> Vec<usize> {
    const SMALL: usize = 4096;
    if bytes.len() <= SMALL {
        return (0..=bytes.len()).collect();
    }
    let mut ends: Vec<usize> = bytes
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .flat_map(|(at, _)| [at.saturating_sub(1), at, at + 1])
        .chain((0..=256).map(|i| bytes.len() * i / 256))
        .filter(|end| *end <= bytes.len())
        .collect();
    ends.sort_unstable();
    ends.dedup();
    ends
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
        prefs.str("x"),
    );
    let _ = mailbox(&String::from_utf8_lossy(bytes));
    if let Some(tree) = RegTree::parse(bytes) {
        for key in tree.keys("") {
            let _ = (
                tree.keys(&key),
                tree.text(&key, "Email"),
                tree.subtree(&key),
            );
        }
    }
    // A WAL against the bytes themselves: its frames must fit any image.
    for wal in [None, Some(bytes)] {
        if let Some(db) = sqlite::database(bytes, wal) {
            let _ = db.prepare("SELECT key, value FROM AccountsJson").is_ok();
        }
    }
}

#[test]
fn config_parsers_never_panic() {
    for bytes in inputs(0x5eed_0001, 12, true) {
        parse_configs(&bytes);
    }
}
