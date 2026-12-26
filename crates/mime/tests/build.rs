//! `build`, checked by parsing what it writes.

use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{AccountId, Address, Draft, DraftAttachment};
use hyperbox_mime::{build, parse};

const DATE: i64 = 1_794_333_912;
const HTML: &str =
    "<p>Hi all,</p><p>See you at 9.</p><img src=\"cid:map@hyperbox.example.com\"><p>Zoë</p>";

fn addr(name: Option<&str>, email: &str) -> Address {
    Address {
        name: name.map(String::from),
        email: email.into(),
    }
}

fn draft() -> Draft {
    Draft {
        sign: None,
        from: Some(addr(Some("Zoë Ålund"), "zoe@example.com")),
        reply_to: vec![addr(Some("Trip desk"), "trips@example.com")],
        to: vec![
            addr(Some("Haddad, Lina"), "lina@example.com"),
            addr(None, "omar@example.org"),
            // Long names make the header fold.
            addr(
                Some("Ålund-Haddad, Zoë Marie (Example Travel)"),
                "zoe.marie@example.com",
            ),
            addr(
                Some("Dr. Sam \\ Lee, Example Travel Team"),
                "sam.lee@example.org",
            ),
        ],
        cc: vec![addr(Some("Sam \"the\" Lee"), "sam@example.org")],
        bcc: vec![addr(None, "rami@example.com")],
        subject: "Café plans — Friday".into(),
        text: "Hi all,\nSee you at 9.\n\nZoë".into(),
        html: Some(HTML.into()),
        in_reply_to: Some("first-1@mail.example.org".into()),
        references: vec![
            "root-0@mail.example.org".into(),
            "<first-1@mail.example.org>".into(),
        ],
        attachments: vec![
            DraftAttachment {
                name: "plan.pdf".into(),
                mime_type: "application/pdf".into(),
                data: (0..=255).collect(),
                content_id: None,
            },
            DraftAttachment {
                name: "menú del día.txt".into(),
                mime_type: "Text/Plain".into(),
                data: "Café con leche\n".as_bytes().to_vec(),
                content_id: None,
            },
            DraftAttachment {
                name: "map.png".into(),
                mime_type: "image/png".into(),
                data: vec![0x89, b'P', b'N', b'G', 0, 1, 2, 3],
                content_id: Some("<map@hyperbox.example.com>".into()),
            },
        ],
    }
}

fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

#[test]
fn round_trip_through_parse() {
    let raw = build(&draft(), DATE, "sent-1@hyperbox.example.com").unwrap();
    let (meta, body) = parse(&raw, AccountId(1), "x", None).unwrap();

    assert_eq!(meta.from, addr(Some("Zoë Ålund"), "zoe@example.com"));
    assert_eq!(meta.reply_to, draft().reply_to);
    assert_eq!(meta.to, draft().to);
    assert_eq!(meta.cc, draft().cc);
    assert_eq!(meta.subject, "Café plans — Friday");
    assert_eq!(meta.date, DATE);
    assert_eq!(
        meta.message_id.as_deref(),
        Some("sent-1@hyperbox.example.com")
    );
    assert_eq!(
        meta.in_reply_to.as_deref(),
        Some("first-1@mail.example.org")
    );
    assert_eq!(
        meta.references,
        ["root-0@mail.example.org", "first-1@mail.example.org"]
    );
    assert_eq!(
        lf(body.text.as_deref().unwrap()),
        "Hi all,\nSee you at 9.\n\nZoë"
    );
    assert_eq!(body.html, draft().html);
    assert_eq!(meta.snippet, "Hi all, See you at 9. Zoë");
    assert!(!meta.automated);

    // mixed[ alternative[ text, related[ html, map.png ] ], plan.pdf, menu ]
    let files: Vec<_> = meta
        .attachments
        .iter()
        .map(|a| {
            (
                a.name.as_str(),
                a.mime_type.as_str(),
                a.size,
                a.part.as_str(),
                a.inline,
            )
        })
        .collect();
    assert_eq!(
        files,
        [
            ("map.png", "image/png", 8, "1.2.2", true),
            ("plan.pdf", "application/pdf", 256, "2", false),
            (
                "menú del día.txt",
                "text/plain",
                "Café con leche\n".len() as u64,
                "3",
                false
            ),
        ]
    );
}

#[test]
fn writes_valid_rfc5322() {
    let raw = build(&draft(), DATE, "sent-1@hyperbox.example.com").unwrap();
    assert!(raw.is_ascii(), "all non-ASCII text is encoded");
    let text = String::from_utf8(raw).unwrap();
    let (head, _) = text.split_once("\r\n\r\n").unwrap();
    for line in text.split("\r\n") {
        assert!(
            !line.contains('\n') && !line.contains('\r'),
            "bare line end: {line:?}"
        );
        assert!(line.len() <= 998, "line too long");
    }
    for name in [
        "Date: ",
        "From: ",
        "To: ",
        "Cc: ",
        "Bcc: ",
        "Reply-To: ",
        "Subject: ",
        "Message-ID: ",
    ] {
        assert!(
            head.lines().filter(|l| l.starts_with(name)).count() == 1,
            "one {name}"
        );
    }
    assert!(head.contains("Date: Tue, 10 Nov 2026 18:05:12 +0000"));
    assert!(head.contains("MIME-Version: 1.0"));
    assert!(head.contains("Content-Type: multipart/mixed"));
    assert!(text.contains("Content-Type: multipart/alternative"));
    assert!(text.contains("Content-Type: multipart/related"));
    assert!(text.contains("Content-ID: <map@hyperbox.example.com>"));
    for line in head.split("\r\n") {
        assert!(line.len() <= 78, "header line over 78: {line}");
    }
    // A display name is an unquoted encoded word, or a quoted string with escapes.
    assert!(head.contains("From: =?utf-8?B?"));
    assert!(head.contains("\"Haddad, Lina\" <lina@example.com>"));
    assert!(head.contains("\"Sam \\\"the\\\" Lee\" <sam@example.org>"));
}

#[test]
fn text_only_is_one_part() {
    let draft = Draft {
        from: Some(addr(None, "zoe@example.com")),
        to: vec![addr(None, "lina@example.com")],
        subject: "Hi".into(),
        text: "Short note.".into(),
        ..Draft::default()
    };
    let raw = String::from_utf8(build(&draft, DATE, "n@example.com").unwrap()).unwrap();
    assert!(raw.contains("Content-Type: text/plain; charset="));
    assert!(!raw.contains("multipart"));
    for header in ["In-Reply-To", "References", "Cc:", "Reply-To"] {
        assert!(!raw.contains(header), "{header}");
    }
    let (meta, body) = parse(raw.as_bytes(), AccountId(1), "x", None).unwrap();
    assert_eq!(body.text.as_deref().map(str::trim_end), Some("Short note."));
    assert_eq!(body.html, None);
    assert!(meta.attachments.is_empty());
}

#[test]
fn a_reply_threads_with_its_parent() {
    let parent = std::fs::read(format!(
        "{}/tests/fixtures/plain.eml",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let (parent, _) = parse(&parent, AccountId(1), "p", None).unwrap();
    let parent_id = parent.message_id.clone().unwrap();
    let mut references = parent.references.clone();
    references.push(parent_id.clone());
    let reply = Draft {
        from: Some(addr(None, "omar@example.org")),
        to: vec![parent.from.clone()],
        subject: format!("Re: {}", parent.subject.trim_start_matches("Re: ")),
        text: "Thanks!".into(),
        in_reply_to: Some(parent_id.clone()),
        references: references.clone(),
        ..Draft::default()
    };
    let raw = build(&reply, DATE, "reply-3@mail.example.org").unwrap();
    let (meta, _) = parse(&raw, AccountId(1), "r", None).unwrap();
    assert_eq!(meta.in_reply_to, Some(parent_id));
    assert_eq!(meta.references, references);
    assert_eq!(meta.subject, "Re: Gate change for Friday");
}

#[test]
fn header_text_cannot_add_headers() {
    let draft = Draft {
        from: Some(addr(
            Some("Zoe\r\nBcc: evil@example.com"),
            "zoe@example.com",
        )),
        to: vec![addr(None, "lina@example.com")],
        subject: "Hi\r\nBcc: evil@example.com".into(),
        text: "x".into(),
        ..Draft::default()
    };
    let raw = String::from_utf8(build(&draft, DATE, "n@example.com").unwrap()).unwrap();
    assert!(!raw.contains("\r\nBcc:"));
    let (meta, _) = parse(raw.as_bytes(), AccountId(1), "x", None).unwrap();
    assert_eq!(meta.subject, "Hi Bcc: evil@example.com");
}

#[test]
fn bad_drafts_are_invalid() {
    let ok = draft();
    let cases = [
        Draft {
            from: None,
            ..ok.clone()
        },
        Draft {
            to: vec![addr(None, "lina@example.com\r\nBcc: evil@example.com")],
            ..ok.clone()
        },
        Draft {
            cc: vec![addr(Some("Lina"), "not an address")],
            ..ok.clone()
        },
        Draft {
            in_reply_to: Some("a b@example.com".into()),
            ..ok.clone()
        },
        Draft {
            references: vec!["<>".into()],
            ..ok.clone()
        },
        // No SMTPUTF8 yet.
        Draft {
            to: vec![addr(None, "zoë@example.com")],
            ..ok.clone()
        },
        Draft {
            reply_to: vec![addr(None, "trips@exämple.com")],
            ..ok.clone()
        },
    ];
    for case in cases {
        let err = build(&case, DATE, "n@example.com").unwrap_err();
        assert!(matches!(err, Error::Invalid(_)), "{err:?}");
    }
    assert!(build(&ok, DATE, "no id").is_err());
}

#[test]
fn hard_display_names_round_trip() {
    let names = [
        // One word too long for a line.
        "Supercalifragilisticexpialidocious-Supercalifragilisticexpialidocious-Example-Travel-Desk",
        // Text that looks like an encoded word stays text.
        "=?utf-8?B?QWRtaW4=?=",
        "Lina =?x?Q?y?= Haddad",
        // Long non-ASCII text.
        &"Ålund ".repeat(30),
    ];
    for name in names {
        let draft = Draft {
            from: Some(addr(Some(name), "zoe@example.com")),
            to: vec![addr(Some(name), "lina@example.com")],
            text: "x".into(),
            ..Draft::default()
        };
        let raw = build(&draft, DATE, "n@example.com").unwrap();
        let text = String::from_utf8(raw.clone()).unwrap();
        let (head, _) = text.split_once("\r\n\r\n").unwrap();
        for line in head.split("\r\n") {
            assert!(line.len() <= 78, "header line over 78 for {name:?}: {line}");
        }
        let (meta, _) = parse(&raw, AccountId(1), "x", None).unwrap();
        let want = addr(Some(name.trim()), "zoe@example.com");
        assert_eq!(meta.from, want, "{head}");
        assert_eq!(meta.to[0].name.as_deref(), Some(name.trim()));
    }
}

#[test]
fn inline_images_without_html_are_attachments() {
    let draft = Draft {
        from: Some(addr(None, "zoe@example.com")),
        to: vec![addr(None, "lina@example.com")],
        text: "See the map.".into(),
        attachments: vec![DraftAttachment {
            name: "map.png".into(),
            mime_type: "image/png".into(),
            data: vec![1, 2, 3],
            content_id: Some("map@hyperbox.example.com".into()),
        }],
        ..Draft::default()
    };
    let raw = build(&draft, DATE, "n@example.com").unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("multipart/related"));
    let (meta, body) = parse(&raw, AccountId(1), "x", None).unwrap();
    assert_eq!(
        body.text.as_deref().map(str::trim_end),
        Some("See the map.")
    );
    let map = &meta.attachments[0];
    assert_eq!(
        (map.name.as_str(), map.part.as_str(), map.inline),
        ("map.png", "2", false)
    );
}

/// RFC 2046 section 5.2.1: an attached mail is never base64. It goes as it is, with CRLF
/// line ends, so readers open it as a mail.
#[test]
fn attached_mail_is_not_base64() {
    let eml = "From: Lina <lina@example.com>\nSubject: Café\n\nSee you at 9.\n";
    let draft = Draft {
        from: Some(addr(None, "zoe@example.com")),
        to: vec![addr(None, "omar@example.org")],
        text: "Forwarded.".into(),
        attachments: vec![DraftAttachment {
            name: "lunch.eml".into(),
            mime_type: "message/rfc822".into(),
            data: eml.as_bytes().to_vec(),
            content_id: None,
        }],
        ..Draft::default()
    };
    let raw = build(&draft, DATE, "n@example.com").unwrap();
    let text = String::from_utf8(raw.clone()).unwrap();
    let part = &text[text
        .find("Content-Type: message/rfc822")
        .expect("the mail part")..];
    let headers = &part[..part.find("\r\n\r\n").unwrap()];
    assert!(
        headers.contains("Content-Transfer-Encoding: 8bit"),
        "{headers}"
    );
    assert!(!headers.contains("base64"), "{headers}");
    assert!(
        part.contains(
            "\r\n\r\nFrom: Lina <lina@example.com>\r\nSubject: Café\r\n\r\nSee you at 9.\r\n"
        ),
        "{part}"
    );
    assert!(
        !raw.windows(2).any(|w| w[1] == b'\n' && w[0] != b'\r'),
        "bare LF"
    );

    let ascii = Draft {
        attachments: vec![DraftAttachment {
            data: b"Subject: Hi\r\n\r\nHello\r\n".to_vec(),
            ..draft.attachments[0].clone()
        }],
        ..draft
    };
    let raw = String::from_utf8(build(&ascii, DATE, "n@example.com").unwrap()).unwrap();
    assert!(raw.contains("Content-Transfer-Encoding: 7bit"), "{raw}");
    let (meta, _) = parse(raw.as_bytes(), AccountId(1), "x", None).unwrap();
    assert_eq!(meta.attachments.len(), 1);
    assert_eq!(meta.attachments[0].mime_type, "message/rfc822");
}
