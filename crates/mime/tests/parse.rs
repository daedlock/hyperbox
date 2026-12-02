//! `parse` against the fixture messages in `tests/fixtures/` (all written for these tests).

use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{AccountId, Address, MessageBody, MessageMeta};
use hyperbox_mime::{parse, part};

/// 2026-11-10 18:05:12 UTC.
const NOV_10: i64 = 1_794_333_912;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn parse_fixture(name: &str) -> (MessageMeta, MessageBody) {
    parse(&fixture(name), AccountId(7), "1:42", None).unwrap()
}

fn addr(name: Option<&str>, email: &str) -> Address {
    Address {
        name: name.map(String::from),
        email: email.into(),
    }
}

#[test]
fn plain() {
    let raw = fixture("plain.eml");
    let (meta, body) = parse(&raw, AccountId(7), "1:42", None).unwrap();
    assert_eq!(meta.account, AccountId(7));
    assert_eq!(meta.remote_id, "1:42");
    assert_eq!(meta.id.0, 0);
    assert_eq!(meta.subject, "Re: Gate change for Friday");
    assert_eq!(meta.from, addr(Some("Lina Haddad"), "lina@example.com"));
    assert_eq!(
        meta.to,
        [
            addr(Some("Omar Nasser"), "omar@example.org"),
            addr(None, "sam@example.org")
        ]
    );
    assert_eq!(meta.cc, [addr(Some("Haddad, Rami"), "rami@example.com")]);
    assert_eq!(meta.message_id.as_deref(), Some("reply-2@mail.example.com"));
    assert_eq!(
        meta.in_reply_to.as_deref(),
        Some("first-1@mail.example.org")
    );
    assert_eq!(
        meta.references,
        ["root-0@mail.example.org", "first-1@mail.example.org"]
    );
    // 09:41 at +0200 is 07:41 UTC.
    assert_eq!(meta.date, 1_794_210_060);
    assert_eq!(
        meta.snippet,
        "Hi Omar, The gate moved to B12. Boarding starts at 09:10 — see you there."
    );
    assert_eq!(meta.size, raw.len() as u64);
    assert!(meta.attachments.is_empty());
    assert!(!meta.automated);
    assert!(meta.reply_to.is_empty());
    assert!(meta.provider_thread.is_none() && meta.folders.is_empty());
    let text = body.text.unwrap();
    assert!(text.starts_with("Hi Omar,\r\n"));
    assert!(text.contains("> Is the gate still A4?"));
    assert_eq!(body.html, None);
}

#[test]
fn html_only() {
    let (meta, body) = parse_fixture("html-only.eml");
    assert_eq!(body.text, None);
    let html = body.html.unwrap();
    assert!(html.contains("lamps &amp; rugs — 20% off"), "{html}");
    assert_eq!(
        meta.snippet,
        "New lamps are in Hello Lina, Our picks this week: lamps & rugs — 20% off."
    );
    assert!(meta.automated);
    assert_eq!(meta.date, NOV_10);
    assert_eq!(
        meta.reply_to,
        [
            addr(Some("Example Shop Help"), "help@shop.example.com"),
            addr(None, "orders@shop.example.com")
        ]
    );
}

#[test]
fn named_text_parts_are_attachments() {
    let (meta, body) = parse_fixture("inline-text-file.eml");
    assert_eq!(
        body.text.as_deref().map(str::trim),
        Some("The notes are attached.")
    );
    assert_eq!(body.html, None);
    let got: Vec<_> = meta
        .attachments
        .iter()
        .map(|a| (a.name.as_str(), a.mime_type.as_str(), a.part.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("notes.txt", "text/plain", "2"),
            ("map.html", "text/html", "3")
        ]
    );
    assert_eq!(meta.snippet, "The notes are attached.");
}

#[test]
fn multipart_alternative() {
    let (meta, body) = parse_fixture("alternative.eml");
    assert_eq!(
        body.text.as_deref(),
        Some("Hi Sam,\r\n\r\nThe *draft* is ready for review.\r\n")
    );
    assert_eq!(
        body.html.as_deref(),
        Some(
            "<html><body><p>Hi Sam,</p><p>The <b>draft</b> is ready for review.</p></body></html>"
        )
    );
    assert_eq!(meta.snippet, "Hi Sam, The *draft* is ready for review.");
    assert!(meta.attachments.is_empty());
}

#[test]
fn attachments() {
    let (meta, body) = parse_fixture("attachments.eml");
    assert_eq!(
        body.text.as_deref().map(str::trim),
        Some("The tickets and the hotel notes are attached.")
    );
    assert!(body.html.unwrap().contains("<p>The tickets"));
    let got: Vec<_> = meta
        .attachments
        .iter()
        .map(|a| {
            (
                a.name.as_str(),
                a.mime_type.as_str(),
                a.part.as_str(),
                a.inline,
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("tickets.pdf", "application/pdf", "2", false),
            ("hotel notes.txt", "text/plain", "3", false),
            ("Old plan.eml", "message/rfc822", "4", false),
        ]
    );
    assert_eq!(meta.attachments[0].size, 97);
    assert_eq!(
        meta.attachments[1].size,
        "Room 412. Late check-in is fine.\r\n".len() as u64
    );
    assert!(meta.attachments[2].size > 100);
}

/// `part` gives each attachment by the part path `parse` names, decoded, with the size
/// `parse` counts; a container or a path with no part gives nothing.
#[test]
fn a_part_by_its_path() {
    let raw = fixture("attachments.eml");
    let (meta, _) = parse(&raw, AccountId(7), "1:42", None).unwrap();
    for a in &meta.attachments {
        let bytes = part(&raw, &a.part).unwrap_or_else(|| panic!("part {}", a.part));
        assert_eq!(bytes.len() as u64, a.size, "{}", a.part);
    }
    assert!(part(&raw, "2").unwrap().starts_with(b"%PDF-1.4\n"));
    assert_eq!(
        part(&raw, "3").unwrap(),
        b"Room 412. Late check-in is fine.\r\n"
    );
    assert!(part(&raw, "4").unwrap().starts_with(b"From: Rami Haddad"));
    assert_eq!(
        part(&raw, "1.2").unwrap(),
        b"<p>The tickets and the hotel notes are attached.</p>\r\n"
    );
    for path in ["", "1", "0", "5", "1.3", "2.1", "4.1", "a", "1..1", "-1"] {
        assert_eq!(part(&raw, path), None, "{path:?}");
    }
    let single = fixture("plain.eml");
    assert!(part(&single, "1").is_some());
    assert_eq!(part(&single, "2"), None);
}

#[test]
fn inline_image() {
    let (meta, body) = parse_fixture("inline-image.eml");
    assert!(body.html.unwrap().contains("cid:logo@example.org"));
    assert_eq!(
        meta.snippet,
        "Here is the new logo. The source files are in the zip."
    );
    let logo = &meta.attachments[0];
    assert_eq!(
        (
            logo.name.as_str(),
            logo.mime_type.as_str(),
            logo.part.as_str()
        ),
        ("logo.png", "image/png", "1.2")
    );
    assert!(logo.inline);
    assert_eq!(logo.size, 70);
    let zip = &meta.attachments[1];
    assert_eq!(
        (zip.name.as_str(), zip.part.as_str()),
        ("logo-source.zip", "2")
    );
    assert!(!zip.inline);
    assert_eq!(meta.attachments.len(), 2);
}

#[test]
fn non_utf8_charsets() {
    let (meta, body) = parse_fixture("latin1.eml");
    assert_eq!(meta.subject, "Café mañana");
    assert_eq!(meta.from, addr(Some("José Muñoz"), "jose@example.org"));
    assert_eq!(
        body.text.as_deref().map(str::trim),
        Some("¿Café mañana a las 9? Cuesta 3 EUR.")
    );
    assert_eq!(
        body.html.as_deref().map(str::trim),
        Some("<p>¿Café mañana a las 9? Cuesta 3 €.</p>")
    );
}

#[test]
fn encoded_word_names_and_groups() {
    let (meta, _) = parse_fixture("encoded-names.eml");
    assert_eq!(meta.from, addr(Some("Zoë Ålund"), "zoe@example.com"));
    assert_eq!(meta.subject, "Rechnung für Oktober – bezahlt");
    assert_eq!(
        meta.to,
        [
            addr(Some("José"), "jose@example.org"),
            addr(None, "a@example.org"),
            addr(Some("B. Example"), "b@example.org"),
            // A name that only repeats the address is dropped.
            addr(None, "lina@example.com"),
        ]
    );
    assert!(meta.cc.is_empty());
    assert!(meta.bcc.is_empty());
}

#[test]
fn the_senders_copy_keeps_bcc() {
    let raw = "From: Me <me@example.com>\r\nTo: a@example.org\r\n\
        Bcc: Omar <omar@example.org>, b@example.org\r\nSubject: hi\r\n\r\nbody\r\n";
    let (meta, _) = parse(raw.as_bytes(), AccountId(7), "1:42", None).unwrap();
    assert_eq!(
        meta.bcc,
        [
            addr(Some("Omar"), "omar@example.org"),
            addr(None, "b@example.org")
        ]
    );
}

#[test]
fn missing_date_falls_back() {
    let raw = fixture("no-date.eml");
    // The server's received time first.
    let (meta, _) = parse(&raw, AccountId(1), "x", Some(1_000)).unwrap();
    assert_eq!(meta.date, 1_000);
    // Else the newest Received header.
    let (meta, _) = parse(&raw, AccountId(1), "x", None).unwrap();
    assert_eq!(meta.date, NOV_10);
    // Else 0.
    let bare = b"From: a@example.com\r\nSubject: s\r\n\r\nbody\r\n";
    let (meta, _) = parse(bare, AccountId(1), "x", None).unwrap();
    assert_eq!(meta.date, 0);
}

#[test]
fn a_date_at_or_before_1970_is_unknown() {
    for date in [
        "Thu, 01 Jan 1970 00:00:00 +0000",
        "Wed, 31 Dec 1969 12:00:00 +0000",
    ] {
        let raw = format!("From: a@example.com\r\nDate: {date}\r\n\r\nbody\r\n");
        let (meta, _) = parse(raw.as_bytes(), AccountId(1), "x", Some(NOV_10)).unwrap();
        assert_eq!(meta.date, NOV_10, "{date}");
        let (meta, _) = parse(raw.as_bytes(), AccountId(1), "x", None).unwrap();
        assert_eq!(meta.date, 0, "{date}");
        // A received time of 0 or less is unknown too.
        let (meta, _) = parse(raw.as_bytes(), AccountId(1), "x", Some(-5)).unwrap();
        assert_eq!(meta.date, 0, "{date}");
    }
}

#[test]
fn date_far_after_received_is_wrong() {
    let raw = fixture("alternative.eml");
    let day = 24 * 60 * 60;
    let (meta, _) = parse(&raw, AccountId(1), "x", Some(NOV_10 - 2 * day)).unwrap();
    assert_eq!(meta.date, NOV_10 - 2 * day);
    let (meta, _) = parse(&raw, AccountId(1), "x", Some(NOV_10 - 3_600)).unwrap();
    assert_eq!(meta.date, NOV_10);
}

#[test]
fn broken_mime_gives_what_it_can() {
    let raw = fixture("broken.eml");
    let (meta, body) = parse(&raw, AccountId(1), "x", Some(NOV_10)).unwrap();
    assert_eq!(meta.date, NOV_10);
    assert_eq!(meta.message_id, None);
    assert!(
        body.text
            .as_deref()
            .is_some_and(|t| t.contains("Readable text in a broken message.")),
        "{body:?}"
    );
    assert!(meta.snippet.starts_with("Readable text"));
}

#[test]
fn nothing_readable_is_a_parse_error() {
    let err = parse(b"", AccountId(1), "1:9", None).unwrap_err();
    assert!(
        matches!(err, Error::Parse(ref m) if m.contains("1:9")),
        "{err:?}"
    );
}

#[test]
fn format_flowed_text_is_unwrapped() {
    let (_, body) = parse_fixture("flowed.eml");
    assert_eq!(
        body.text.as_deref(),
        Some(
            "The gate changed to B12 and the flight now leaves at 8:15pm. See you at the gate, \
             unbelievably early.\n\n> Can you book the car?\n\n-- \nOmar\n"
        )
    );
    // Not flowed: every line break stays.
    let (_, body) = parse_fixture("plain.eml");
    assert!(body.text.unwrap().trim().contains('\n'));
}

#[test]
fn every_fixture_parses() {
    let dir = format!("{}/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let raw = std::fs::read(&path).unwrap();
        let (meta, _) = parse(&raw, AccountId(1), "x", None)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(meta.snippet.chars().count() <= 200);
        assert!(!meta.snippet.contains('\n'));
    }
}

/// A person's post to a discussion list: `list_post` is the list's address, from a folded
/// header with a web link first; the post stays personal mail.
#[test]
fn a_list_post_names_the_list() {
    let raw = b"From: Lina Haddad <lina@example.com>\r\n\
To: team@lists.example.org\r\n\
Subject: Friday\r\n\
List-Id: Team <team.lists.example.org>\r\n\
List-Post: <https://lists.example.org/team/post>,\r\n\t<mailto:team@lists.example.org> (members only)\r\n\
\r\n\
See you there.\r\n";
    let (meta, _) = parse(raw, AccountId(7), "1:43", None).unwrap();
    assert_eq!(meta.list_post.as_deref(), Some("team@lists.example.org"));
    assert!(!meta.automated);
    let (plain, _) = parse_fixture("plain.eml");
    assert_eq!(plain.list_post, None);
    let announce = b"From: News <news@lists.example.org>\r\nList-Post: NO\r\n\r\nHi\r\n";
    let (meta, _) = parse(announce, AccountId(7), "1:44", None).unwrap();
    assert_eq!(meta.list_post, None);
}
