//! Fuzz-style checks: random, cut and mangled bytes never panic `parse` or `part`. Seeded, so a failure
//! repeats.

use hyperbox_core::contract::model::AccountId;
use hyperbox_mime::{parse, part};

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

fn fixtures() -> Vec<Vec<u8>> {
    let dir = format!("{}/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    let mut all: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| std::fs::read(entry.unwrap().path()).unwrap())
        .collect();
    all.sort();
    all
}

/// Parses and checks the contract limits of what comes back.
fn check(raw: &[u8]) {
    if let Ok((meta, _)) = parse(raw, AccountId(1), "x", Some(0)) {
        assert!(meta.snippet.chars().count() <= 200);
        assert!(!meta.snippet.contains(['\n', '\r']));
        assert_eq!(meta.size, raw.len() as u64);
        for a in &meta.attachments {
            part(raw, &a.part);
        }
    }
    for path in ["1", "2", "1.1", "2.3.1"] {
        part(raw, path);
    }
}

#[test]
fn every_cut_of_every_fixture() {
    for raw in fixtures() {
        for end in 0..=raw.len() {
            check(&raw[..end]);
        }
    }
}

#[test]
fn mangled_fixtures() {
    let mut rng = Rng(0x5eed_0001);
    for raw in fixtures() {
        for _ in 0..500 {
            let mut bytes = raw.clone();
            for _ in 0..1 + rng.below(16) {
                let at = rng.below(bytes.len());
                match rng.below(3) {
                    0 => bytes[at] = rng.next() as u8,
                    1 => {
                        bytes.remove(at);
                    }
                    _ => bytes.insert(at, b"\r\n:<>=?\"-;\\"[rng.below(11)]),
                }
            }
            check(&bytes);
        }
    }
}

#[test]
fn random_bytes() {
    let mut rng = Rng(0x5eed_0002);
    for _ in 0..3_000 {
        let len = rng.below(2_048);
        let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        check(&bytes);
    }
}

#[test]
fn random_mime_pieces() {
    const PIECES: &[&str] = &[
        "From: ",
        "To: ",
        "Subject: ",
        "Date: ",
        "Received: from a by b; ",
        "Message-ID: <",
        "References: ",
        "List-Post: <mailto:",
        "Auto-Submitted: ",
        "Content-Type: multipart/mixed; boundary=b\r\n",
        "Content-Type: multipart/alternative; boundary=\"c\"\r\n",
        "Content-Type: text/html; charset=koi8-r\r\n",
        "Content-Type: message/rfc822\r\n",
        "Content-Transfer-Encoding: base64\r\n",
        "Content-Transfer-Encoding: quoted-printable\r\n",
        "Content-Disposition: attachment; filename*=utf-8''%C3%A9\r\n",
        "Content-ID: <x>\r\n",
        "\r\n--b\r\n",
        "\r\n--c\r\n",
        "\r\n--b--\r\n",
        "=?utf-8?B?",
        "=?iso-8859-1?Q?=E9",
        "?=",
        "\r\n",
        "\r\n\r\n",
        " ",
        "<p>",
        "<style>",
        "</blockquote>",
        "&#x",
        "&amp",
        "> ",
        "-- \r\n",
        "wrote:\r\n",
        "Lina <lina@example.com>",
        "Mon, 31 Feb 2026 25:61:61 +9999",
        "é",
        "\u{200B}",
    ];
    let mut rng = Rng(0x5eed_0003);
    for _ in 0..3_000 {
        let mut text = String::new();
        for _ in 0..rng.below(80) {
            text.push_str(PIECES[rng.below(PIECES.len())]);
        }
        check(text.as_bytes());
    }
}

#[test]
fn known_parser_panics_are_fixed() {
    // mail-parser 0.11.3 panicked on a last Received line that ends in a fold (fixed in 0.11.6).
    for raw in [
        &b"Received: x\r\n "[..],
        b"Received:\n\t",
        b"Received: x\n\t",
    ] {
        check(raw);
    }
}

#[test]
fn deep_nesting() {
    let depth = 5_000;
    let mut raw = String::from("From: a@example.com\r\n");
    for n in 0..depth {
        raw.push_str(&format!(
            "Content-Type: multipart/mixed; boundary=\"b{n}\"\r\n\r\n--b{n}\r\n"
        ));
    }
    raw.push_str("Content-Type: text/plain\r\n\r\ndeep\r\n");
    check(raw.as_bytes());

    let mut quotes = String::from("From: a@example.com\r\nContent-Type: text/html\r\n\r\n");
    quotes.push_str(&"<blockquote>".repeat(depth));
    quotes.push_str("hidden");
    check(quotes.as_bytes());
}
