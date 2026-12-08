//! Fuzz-style checks: every cut of every fixture file, and seeded random changes of them, go
//! through each config parser and account reader. Nothing may panic or hang. Seeded, so a
//! failure repeats.

use crate::config::{ini::Ini, mailbox, prefs::Prefs};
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
        prefs.str("x"),
    );
    let _ = mailbox(&String::from_utf8_lossy(bytes));
    crate::scan::parse_for_fuzz(bytes);
}

#[test]
fn config_parsers_never_panic() {
    for bytes in inputs(0x5eed_0001, 12, true) {
        parse_configs(&bytes);
    }
}
