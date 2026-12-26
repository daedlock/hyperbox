//! A message too large for one Graph request, cut into a skeleton and its largest attachments
//!: the skeleton is the person's own bytes with whole attachment parts taken out, so
//! every header, the body and the other parts stay as the composer built them. The parts that
//! are taken out go to Graph one by one as attachments of the draft.
//!
//! A leaf part of a multipart with `base64`, `quoted-printable`, `7bit`, `8bit` or `binary`
//! transfer encoding is taken out, and so is an attached mail (`message/rfc822`): its bytes are
//! decoded from the transfer encoding, never converted from a charset, and its `charset` stays
//! in its content type. A body part stays in the skeleton.
//!
//! An attached mail goes to Graph as a file of type `message/rfc822`, not as an
//! `itemAttachment`: an item attachment takes the mail as Graph's JSON properties, not as MIME
//! (message-post-attachments, checked 2026-11-20), so its own headers and parts would be lost.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mail_parser::decoders::quoted_printable::quoted_printable_decode;
use mail_parser::{MessageParser, MimeHeaders, PartType};

/// The message, cut.
#[derive(Debug)]
pub(crate) struct Split {
    pub skeleton: Vec<u8>,
    /// The parts taken out, in the message's order.
    pub parts: Vec<Part>,
    /// The Message-ID, without angle brackets.
    pub message_id: Option<String>,
}

/// One attachment taken out of the message.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub name: String,
    /// `type/subtype`, with the part's `charset` when it has one.
    pub content_type: String,
    /// Without angle brackets.
    pub content_id: Option<String>,
    pub inline: bool,
    pub bytes: Vec<u8>,
}

/// A part that can be taken out: its bytes in `raw`, from the line break before its delimiter
/// line to the line break before the next one.
struct Candidate {
    start: usize,
    end: usize,
    part: Part,
}

/// `raw` with the largest attachment parts taken out until `fits` says yes for the skeleton's
/// length. `None` when the message cannot be parsed or does not fit without every part.
pub(crate) fn split(raw: &[u8], fits: impl Fn(usize) -> bool) -> Option<Split> {
    let message = MessageParser::default().parse(raw)?;
    // Graph rebuilds the skeleton on upload. Splitting a signed entity would
    // silently invalidate its signature, so require a single MIME submission.
    if message
        .content_type()
        .and_then(|ct| ct.subtype())
        .is_some_and(|s| s.eq_ignore_ascii_case("signed"))
    {
        return None;
    }
    let mut boundary = vec![None; message.parts.len()];
    for part in &message.parts {
        if let PartType::Multipart(children) = &part.body {
            let b = part.content_type().and_then(|ct| ct.attribute("boundary"));
            for &child in children {
                if let (Some(slot), Some(b)) = (boundary.get_mut(child as usize), b) {
                    *slot = Some(b.to_owned());
                }
            }
        }
    }
    let mut candidates: Vec<Candidate> = message
        .parts
        .iter()
        .zip(&boundary)
        .filter_map(|(part, boundary)| candidate(raw, part, boundary.as_deref()?))
        .collect();
    // The largest first: the fewest requests.
    candidates.sort_by_key(|c| std::cmp::Reverse(c.end - c.start));
    let mut size = raw.len();
    let mut taken = Vec::new();
    for candidate in candidates {
        if fits(size) {
            break;
        }
        size -= candidate.end - candidate.start;
        taken.push(candidate);
    }
    if !fits(size) {
        return None;
    }
    taken.sort_by_key(|c| c.start);
    let mut skeleton = Vec::with_capacity(size);
    let mut at = 0;
    for c in &taken {
        skeleton.extend_from_slice(&raw[at..c.start]);
        at = c.end;
    }
    skeleton.extend_from_slice(&raw[at..]);
    Some(Split {
        skeleton,
        message_id: message.message_id().map(str::to_owned),
        parts: taken.into_iter().map(|c| c.part).collect(),
    })
}

/// The part as a [`Candidate`], when it is an attachment that can be taken out whole.
fn candidate(raw: &[u8], part: &mail_parser::MessagePart, boundary: &str) -> Option<Candidate> {
    if !matches!(
        part.body,
        PartType::Binary(_)
            | PartType::InlineBinary(_)
            | PartType::Text(_)
            | PartType::Html(_)
            | PartType::Message(_)
    ) {
        return None;
    }
    let content_type = part.content_type().map(|ct| {
        let kind = match ct.subtype() {
            Some(sub) => format!("{}/{sub}", ct.ctype()),
            None => ct.ctype().to_owned(),
        };
        match ct.attribute("charset") {
            Some(charset) => format!("{kind}; charset={charset}"),
            None => kind,
        }
    });
    let content_type = content_type.unwrap_or_else(|| "text/plain".into());
    let mail = matches!(part.body, PartType::Message(_));
    let disposition = part.content_disposition();
    let attachment = disposition.is_some_and(|d| d.is_attachment());
    let body_text = part.content_type().is_some_and(|ct| {
        ct.ctype().eq_ignore_ascii_case("text")
            && ct.subtype().is_some_and(|sub| {
                sub.eq_ignore_ascii_case("plain") || sub.eq_ignore_ascii_case("html")
            })
    }) || part.content_type().is_none();
    let named = part.attachment_name().is_some() || part.content_id().is_some();
    if !attachment && !mail && (body_text || !named) {
        return None;
    }
    let encoding = part
        .content_transfer_encoding()
        .map(str::to_ascii_lowercase);
    let (start, end) = range(raw, part.offset_header as usize, boundary)?;
    let body = raw.get(part.offset_body as usize..end)?;
    let bytes = match encoding.as_deref() {
        Some("base64") => {
            let text: Vec<u8> = body
                .iter()
                .copied()
                .filter(|b| !b.is_ascii_whitespace())
                .collect();
            STANDARD.decode(text).ok()?
        }
        Some("quoted-printable") => quoted_printable_decode(body)?,
        None | Some("7bit" | "8bit" | "binary") => body.to_vec(),
        Some(_) => return None,
    };
    let fallback = if mail { "message.eml" } else { "attachment" };
    Some(Candidate {
        start,
        end,
        part: Part {
            name: part.attachment_name().unwrap_or(fallback).to_owned(),
            content_type,
            content_id: part
                .content_id()
                .map(|id| id.trim_matches(['<', '>']).to_owned()),
            inline: disposition.is_some_and(|d| d.is_inline()),
            bytes,
        },
    })
}

/// The bytes of the part whose header starts at `header`: from the line break before its
/// delimiter line (`--boundary`) to the line break before the next delimiter line. Taking out
/// this range leaves the line breaks of the parts around it as they were.
fn range(raw: &[u8], header: usize, boundary: &str) -> Option<(usize, usize)> {
    let delimiter = format!("--{boundary}");
    let delimiter = delimiter.as_bytes();
    let before = raw.get(..header)?;
    let at = (0..before.len().checked_sub(delimiter.len())? + 1)
        .rev()
        .find(|&i| before[i..].starts_with(delimiter) && (i == 0 || before[i - 1] == b'\n'))?;
    let start = if at >= 2 && &raw[at - 2..at] == b"\r\n" {
        at - 2
    } else {
        at.saturating_sub(1)
    };
    let mut next = Vec::with_capacity(delimiter.len() + 1);
    next.push(b'\n');
    next.extend_from_slice(delimiter);
    let after = raw.get(header..)?;
    let found = after.windows(next.len()).position(|w| w == next)? + header;
    let end = if found > 0 && raw[found - 1] == b'\r' {
        found - 1
    } else {
        found
    };
    (end >= header).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_messages_are_never_split_for_upload() {
        let raw = message(&[0; 2048], &[], &[]);
        let signed =
            String::from_utf8(raw)
                .unwrap()
                .replacen("multipart/mixed", "multipart/signed", 1);
        assert!(split(signed.as_bytes(), |_| true).is_none());
    }

    fn b64(bytes: &[u8]) -> String {
        let text = STANDARD.encode(bytes);
        let lines: Vec<&str> = text
            .as_bytes()
            .chunks(76)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect();
        lines.join("\r\n")
    }

    fn message(big: &[u8], small: &[u8], image: &[u8]) -> Vec<u8> {
        format!(
            "From: Lina <lina@example.com>\r\n\
To: Sam <sam@example.com>\r\n\
Subject: Plans\r\n\
Message-ID: <hb-247@example.com>\r\n\
In-Reply-To: <thread-1@example.com>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"outer\"\r\n\
\r\n\
--outer\r\n\
Content-Type: multipart/related; boundary=\"inner\"\r\n\
\r\n\
--inner\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p>See <img src=\"cid:pic@example.com\"></p>\r\n\
--inner\r\n\
Content-Type: image/png; name=\"pic.png\"\r\n\
Content-Disposition: inline; filename=\"pic.png\"\r\n\
Content-ID: <pic@example.com>\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
{}\r\n\
--inner--\r\n\
\r\n\
--outer\r\n\
Content-Type: application/pdf; name=\"big.pdf\"\r\n\
Content-Disposition: attachment; filename=\"big.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
{}\r\n\
--outer\r\n\
Content-Type: text/csv; name=\"small.csv\"\r\n\
Content-Disposition: attachment; filename=\"small.csv\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
{}\r\n\
--outer--\r\n",
            b64(image),
            b64(big),
            b64(small)
        )
        .into_bytes()
    }

    fn bytes(n: usize, seed: u8) -> Vec<u8> {
        (0..n).map(|i| (i as u8).wrapping_mul(31) ^ seed).collect()
    }

    #[test]
    fn the_largest_parts_go_until_the_rest_fits_and_the_rest_is_unchanged() {
        let (big, small, image) = (bytes(60_000, 1), bytes(2_000, 2), bytes(30_000, 3));
        let raw = message(&big, &small, &image);

        let split = split(&raw, |len| len <= 10_000).unwrap();

        assert_eq!(split.message_id.as_deref(), Some("hb-247@example.com"));
        let names: Vec<&str> = split.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["pic.png", "big.pdf"], "in the message's order");
        assert_eq!(split.parts[0].bytes, image);
        assert_eq!(
            split.parts[0].content_id.as_deref(),
            Some("pic@example.com")
        );
        assert!(split.parts[0].inline);
        assert_eq!(split.parts[0].content_type, "image/png");
        assert_eq!(split.parts[1].bytes, big);
        assert!(!split.parts[1].inline);
        // The skeleton is the message without the two parts, byte for byte.
        let expected = message(&[], &small, &[]);
        let expected = String::from_utf8(expected).unwrap();
        let cut = |text: &str, part: &str| {
            let from = text.find(part).unwrap();
            let to = from + text[from..].find("\r\n--").unwrap();
            let start = text[..from].rfind("\r\n--").unwrap();
            format!("{}{}", &text[..start], &text[to..])
        };
        let expected = cut(&expected, "Content-Type: image/png");
        let expected = cut(&expected, "Content-Type: application/pdf");
        assert_eq!(String::from_utf8(split.skeleton.clone()).unwrap(), expected);
        // It is still a message with its body, its small part and its headers.
        let parsed = MessageParser::default().parse(&split.skeleton).unwrap();
        assert_eq!(parsed.message_id(), Some("hb-247@example.com"));
        assert_eq!(parsed.attachment_count(), 1);
        assert!(parsed.body_html(0).unwrap().contains("cid:pic@example.com"));
    }

    #[test]
    fn a_message_that_fits_keeps_every_part() {
        let raw = message(&bytes(500, 1), &bytes(500, 2), &bytes(500, 3));
        let split = split(&raw, |_| true).unwrap();
        assert!(split.parts.is_empty());
        assert_eq!(split.skeleton, raw);
    }

    #[test]
    fn a_body_too_large_without_its_attachments_does_not_split() {
        let raw = message(&bytes(500, 1), &bytes(500, 2), &bytes(500, 3));
        assert!(split(&raw, |len| len < 200).is_none());
        let plain = b"Subject: x\r\nMessage-ID: <a@example.com>\r\n\r\nlong text\r\n";
        assert!(split(plain, |len| len < 10).is_none());
    }

    #[test]
    fn a_quoted_printable_attachment_is_taken_out_decoded_with_its_charset() {
        // As the composer writes a text file with LF line ends: binary quoted-printable, the
        // LF as `=0A`, soft line breaks.
        let raw = b"Subject: x\r\nMessage-ID: <qp@example.com>\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=b\r\n\r\n\
--b\r\nContent-Type: text/plain\r\n\r\nhi\r\n\
--b\r\nContent-Type: text/csv; charset=iso-8859-1; name=a.csv\r\n\
Content-Disposition: attachment; filename=a.csv\r\n\
Content-Transfer-Encoding: quoted-printable\r\n\r\n\
caf=E9,1=0Ath=\r\ne,2=0A\r\n--b--\r\n";

        let split = split(raw, |len| len < raw.len() - 100).unwrap();

        assert_eq!(split.parts.len(), 1);
        let part = &split.parts[0];
        assert_eq!(part.bytes, b"caf\xe9,1\nthe,2\n");
        assert_eq!(part.content_type, "text/csv; charset=iso-8859-1");
        assert_eq!(part.name, "a.csv");
        let parsed = MessageParser::default().parse(&split.skeleton).unwrap();
        assert_eq!(parsed.attachment_count(), 0);
        assert_eq!(parsed.body_text(0).as_deref(), Some("hi"));
    }

    #[test]
    fn an_attached_mail_is_taken_out_as_it_is() {
        let inner = "From: Omar <omar@example.org>\r\nSubject: Old\r\n\
Message-ID: <old@example.org>\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=inner\r\n\r\n\
--inner\r\nContent-Type: text/plain\r\n\r\nold text\r\n\
--inner\r\nContent-Type: application/pdf; name=x.pdf\r\n\
Content-Transfer-Encoding: base64\r\n\r\nAAEC\r\n--inner--\r\n";
        let raw = format!(
            "Subject: Fwd\r\nMessage-ID: <fwd@example.com>\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=outer\r\n\r\n\
--outer\r\nContent-Type: text/plain\r\n\r\nsee below\r\n\
--outer\r\nContent-Type: message/rfc822\r\n\
Content-Disposition: attachment; filename=\"old.eml\"\r\n\
Content-Transfer-Encoding: 7bit\r\n\r\n{inner}\r\n--outer--\r\n"
        );

        let split = split(raw.as_bytes(), |len| len < raw.len() - 100).unwrap();

        assert_eq!(split.parts.len(), 1);
        let part = &split.parts[0];
        assert_eq!(part.bytes, inner.as_bytes());
        assert_eq!(part.content_type, "message/rfc822");
        assert_eq!(part.name, "old.eml");
        let parsed = MessageParser::default().parse(&split.skeleton).unwrap();
        assert_eq!(parsed.body_text(0).as_deref(), Some("see below"));
        assert_eq!(parsed.attachment_count(), 0);
    }

    #[test]
    fn untrusted_messages_never_panic() {
        let raw = message(&bytes(3_000, 1), &bytes(300, 2), &bytes(900, 3));
        for cut in (0..raw.len()).step_by(37) {
            let _ = split(&raw[..cut], |len| len < 1_000);
        }
        for seed in 0..200u32 {
            let mut noisy = raw.clone();
            for i in (seed as usize..noisy.len()).step_by(97 + seed as usize) {
                noisy[i] = (seed as u8).wrapping_mul(7) ^ b'-';
            }
            let _ = split(&noisy, |len| len < 1_000);
        }
    }
}
