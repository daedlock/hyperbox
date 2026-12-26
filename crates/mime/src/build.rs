//! A Draft into RFC 5322 bytes for the Outbox.

use hyperbox_core::contract::model::{Address, Draft, DraftAttachment, Timestamp};
use hyperbox_core::contract::{Error, Result};
use mail_builder::MessageBuilder;
use mail_builder::headers::content_type::ContentType;
use mail_builder::headers::date::Date;
use mail_builder::headers::message_id::MessageId;
use mail_builder::mime::MimePart;

/// Header lines fold before they pass this many characters (RFC 5322 section 2.1.1).
const LINE: usize = 78;
/// The longest display-name word written as it is. Longer words are encoded and split, so a
/// word after `Reply-To:` still fits in [`LINE`].
const WORD: usize = 64;
/// The longest address (RFC 5321 section 4.5.3.1.3).
const MAX_ADDRESS: usize = 254;

/// Builds the mail to send. `message_id` is without angle brackets; `date` is the send time.
///
/// The body is the text, or text and HTML as `multipart/alternative`. Attachments with a
/// `content_id` go with the HTML in `multipart/related` (without HTML they are plain
/// attachments); the others make the message `multipart/mixed`. `Bcc` is kept (contract v2).
///
/// [`Error::Invalid`] when the draft has no sender, or an address or message id that cannot be
/// written safely in a header. Addresses must be ASCII: there is no SMTPUTF8 yet.
pub fn build(draft: &Draft, date: Timestamp, message_id: &str) -> Result<Vec<u8>> {
    let from = draft
        .from
        .as_ref()
        .ok_or_else(|| Error::Invalid("The draft has no sender.".into()))?;
    // The address headers are written here: mail-builder writes a name that contains "=?" as
    // a quoted string, and readers (mail-parser too) decode encoded words even inside quotes.
    // mail-builder writes the rest.
    let mut out = Vec::new();
    address_header(&mut out, "From", std::slice::from_ref(from))?;
    for (name, list) in [
        ("Reply-To", &draft.reply_to),
        ("To", &draft.to),
        ("Cc", &draft.cc),
        ("Bcc", &draft.bcc),
    ] {
        if !list.is_empty() {
            address_header(&mut out, name, list)?;
        }
    }

    let mut mail = MessageBuilder::new()
        .date(Date::new(date))
        .message_id(MessageId::new(message_id_text(message_id)?));
    let subject = one_line(&draft.subject);
    if !subject.is_empty() {
        mail = mail.subject(subject);
    }
    if let Some(parent) = &draft.in_reply_to {
        mail = mail.in_reply_to(MessageId::new(message_id_text(parent)?));
    }
    if !draft.references.is_empty() {
        let refs = draft
            .references
            .iter()
            .map(|id| message_id_text(id))
            .collect::<Result<Vec<_>>>()?;
        mail = mail.references(MessageId::new_list(refs.into_iter()));
    }
    mail.body(body(draft)?)
        .write_to(&mut out)
        .map_err(|e| Error::Invalid(format!("cannot write the message: {e}")))?;
    Ok(out)
}

/// The MIME tree: `mixed[ alternative[ text, related[ html, inline… ], calendar ],
/// attachment… ]`, with each container left out when it has one child.
///
/// An iMIP part (`text/calendar; method=…`, RFC 6047 2.4) is the `calendar` body part, as
/// Outlook and Exchange need it to show a meeting message, and also an `application/ics`
/// file, for readers that look at attachments only (the form Google sends).
fn body(draft: &Draft) -> Result<MimePart<'_>> {
    let text = MimePart::new(ContentType::new("text/plain"), draft.text.as_str());
    let (inline, files): (Vec<_>, Vec<_>) = draft
        .attachments
        .iter()
        .partition(|file| draft.html.is_some() && file.content_id.is_some());
    let invite = files
        .iter()
        .find_map(|file| Some((calendar_method(&file.mime_type)?, file)))
        .map(|(method, file)| {
            let kind = ContentType::new("text/calendar")
                .attribute("method", method)
                .attribute("charset", "UTF-8");
            MimePart::new(kind, file.data.as_slice())
        });
    let mut alternatives = vec![text];
    if let Some(html) = &draft.html {
        let html = MimePart::new(ContentType::new("text/html"), html.as_str());
        alternatives.push(if inline.is_empty() {
            html
        } else {
            let mut parts = vec![html];
            for file in inline {
                parts.push(inline_part(file)?);
            }
            MimePart::new(ContentType::new("multipart/related"), parts)
        });
    }
    alternatives.extend(invite);
    let content = match alternatives.len() {
        1 => alternatives.remove(0),
        _ => MimePart::new(ContentType::new("multipart/alternative"), alternatives),
    };
    if files.is_empty() {
        return Ok(content);
    }
    let mut parts = vec![content];
    for file in files {
        let mut part = file_part(file).attachment(file_name(file));
        if let Some(id) = &file.content_id {
            part = part.cid(message_id_text(id)?);
        }
        parts.push(part);
    }
    Ok(MimePart::new(ContentType::new("multipart/mixed"), parts))
}

/// An image the HTML shows as `cid:<content_id>`.
fn inline_part(file: &DraftAttachment) -> Result<MimePart<'_>> {
    let id = message_id_text(file.content_id.as_deref().unwrap_or_default())?;
    let disposition = ContentType::new("inline").attribute("filename", file_name(file));
    Ok(file_part(file)
        .header("Content-Disposition", disposition)
        .cid(id))
}

fn file_part(file: &DraftAttachment) -> MimePart<'_> {
    if calendar_method(&file.mime_type).is_some() {
        return MimePart::new(ContentType::new("application/ics"), file.data.as_slice());
    }
    let kind = content_type(&file.mime_type);
    if kind == "message/rfc822" {
        return message_part(kind, &file.data);
    }
    MimePart::new(ContentType::new(kind), file.data.as_slice())
}

/// The iTIP method of an iMIP part (RFC 6047 2.4): `text/calendar; method=REQUEST`. Only this
/// one parameter is written, and only as an uppercase token.
fn calendar_method(mime_type: &str) -> Option<String> {
    let (kind, parameter) = mime_type.split_once(';')?;
    let (name, value) = parameter.split_once('=')?;
    let value = value.trim();
    let token =
        !value.is_empty() && value.len() <= 20 && value.chars().all(|c| c.is_ascii_alphabetic());
    (kind.trim().eq_ignore_ascii_case("text/calendar")
        && name.trim().eq_ignore_ascii_case("method")
        && token)
        .then(|| value.to_ascii_uppercase())
}

/// An attached mail (`.eml`) as it is, with CRLF line ends: RFC 2046 section 5.2.1 allows only
/// 7bit, 8bit or binary for `message/rfc822`, and readers do not open a base64 one as a mail.
fn message_part(kind: String, data: &[u8]) -> MimePart<'static> {
    let mut mail = Vec::with_capacity(data.len() + data.len() / 32);
    let mut bytes = data.iter().copied().peekable();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\r' => {
                bytes.next_if_eq(&b'\n');
                mail.extend_from_slice(b"\r\n");
            }
            b'\n' => mail.extend_from_slice(b"\r\n"),
            _ => mail.push(byte),
        }
    }
    let encoding = if mail.is_ascii() { "7bit" } else { "8bit" };
    MimePart::new(ContentType::new(kind), mail).transfer_encoding(encoding)
}

fn file_name(file: &DraftAttachment) -> String {
    match one_line(&file.name) {
        name if name.is_empty() => "attachment".to_string(),
        name => name,
    }
}

/// `To: Lina Haddad <lina@example.com>, omar@example.org`, folded only between words, never
/// inside a quoted name.
fn address_header(out: &mut Vec<u8>, name: &str, list: &[Address]) -> Result<()> {
    out.extend_from_slice(name.as_bytes());
    out.push(b':');
    let start = name.len() + 1;
    let mut line = start;
    for (n, address) in list.iter().enumerate() {
        let mut words = mailbox(address)?;
        if n + 1 < list.len()
            && let Some(last) = words.last_mut()
        {
            last.push(',');
        }
        for word in words {
            if line > start && line + 1 + word.len() > LINE {
                out.extend_from_slice(b"\r\n");
                line = 0;
            }
            out.push(b' ');
            out.extend_from_slice(word.as_bytes());
            line += 1 + word.len();
        }
    }
    out.extend_from_slice(b"\r\n");
    Ok(())
}

/// The words of one mailbox: the display name's words, then `<address>`.
fn mailbox(address: &Address) -> Result<Vec<String>> {
    let email = address.email.trim();
    if !valid_email(email) {
        return Err(Error::Invalid(format!(
            "\"{email}\" is not a mail address."
        )));
    }
    let name = address.name.as_deref().map(one_line).unwrap_or_default();
    if name.is_empty() {
        return Ok(vec![email.to_string()]);
    }
    let mut words = phrase(&name);
    words.push(format!("<{email}>"));
    Ok(words)
}

/// A display name (one line, single spaces) as header words: atoms as they are, or one quoted
/// string when it has ASCII specials. RFC 2047 encoded words when it is not ASCII, contains
/// "=?" (which readers would decode), or has a word too long for a line.
fn phrase(name: &str) -> Vec<String> {
    const ATEXT: &str = "!#$%&'*+-/=?^_`{|}~";
    let atom = |word: &str| {
        word.chars()
            .all(|c| c.is_ascii_alphanumeric() || ATEXT.contains(c))
    };
    let quoted = || format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""));
    if name.is_ascii() && !name.contains("=?") {
        if name.split(' ').all(|word| atom(word) && word.len() <= WORD) {
            return name.split(' ').map(String::from).collect();
        }
        let quoted = quoted();
        if quoted.len() <= WORD {
            return vec![quoted];
        }
    }
    encoded_words(name)
}

/// `=?utf-8?B?…?=` words of at most [`WORD`] characters, split between characters.
fn encoded_words(text: &str) -> Vec<String> {
    const MAX_BYTES: usize = 39; // 52 base64 characters + 12 = 64.
    let mut chunks = Vec::new();
    let mut start = 0;
    let mut end = 0;
    for (i, c) in text.char_indices() {
        if i + c.len_utf8() - start > MAX_BYTES {
            chunks.push(&text[start..end]);
            start = end;
        }
        end = i + c.len_utf8();
    }
    chunks.push(&text[start..]);
    chunks
        .into_iter()
        .map(|chunk| format!("=?utf-8?B?{}?=", base64(chunk.as_bytes())))
        .collect()
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `email` can stand in an address header of a built mail (see [`build`]).
pub fn is_address(email: &str) -> bool {
    valid_email(email.trim())
}

/// One mailbox for an address header: `Name <address>`, with the display name quoted or
/// encoded when RFC 5322 requires it. `None` when the address cannot be written safely.
pub fn format_mailbox(name: &str, email: &str) -> Option<String> {
    let email = email.trim();
    if !valid_email(email) {
        return None;
    }
    let name = one_line(name);
    if name.is_empty() || name.eq_ignore_ascii_case(email) {
        return Some(email.to_owned());
    }
    Some(format!("{} <{email}>", phrase(&name).join(" ")))
}

/// ASCII `local@domain` with nothing that could end the header or the address. Non-ASCII
/// addresses need SMTPUTF8, which Hyperbox does not send yet.
fn valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.rsplit_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && email.len() <= MAX_ADDRESS
        && email
            .chars()
            .all(|c| c.is_ascii_graphic() && !"<>,;:\"()\\".contains(c))
}

/// Control characters (line breaks too) become spaces, so header text stays one field.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A message id (or Content-ID) without brackets; `<…>` around it is removed.
fn message_id_text(id: &str) -> Result<String> {
    let id = id.trim().trim_start_matches('<').trim_end_matches('>');
    let bad = id.is_empty()
        || id
            .chars()
            .any(|c| !c.is_ascii_graphic() || c == '<' || c == '>');
    if bad {
        return Err(Error::Invalid(format!("\"{id}\" is not a message id.")));
    }
    Ok(id.to_string())
}

/// `type/subtype` from the draft, lowercase, or `application/octet-stream` when it is not one.
fn content_type(mime_type: &str) -> String {
    let token = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "!#$&-^_.+".contains(c))
    };
    match mime_type.trim().split_once('/') {
        Some((kind, sub)) if token(kind) && token(sub) => mime_type.trim().to_ascii_lowercase(),
        _ => "application/octet-stream".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(name: &str, list: &[Address]) -> String {
        let mut out = Vec::new();
        address_header(&mut out, name, list).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn phrases() {
        assert_eq!(phrase("Lina Haddad"), ["Lina", "Haddad"]);
        assert_eq!(phrase("Haddad, Lina"), ["\"Haddad, Lina\""]);
        assert_eq!(phrase("Say \"hi\""), ["\"Say \\\"hi\\\"\""]);
        assert_eq!(phrase("Zoë"), ["=?utf-8?B?Wm/Dqw==?="]);
        assert_eq!(phrase("=?x?Q?y?="), ["=?utf-8?B?PT94P1E/eT89?="]);
        assert!(phrase(&"a".repeat(WORD + 1))[0].starts_with("=?utf-8?B?"));
    }

    #[test]
    fn base64_matches_rfc_4648() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), encoded);
        }
    }

    #[test]
    fn long_names_split_into_short_words() {
        let words = encoded_words(&"é".repeat(100));
        assert!(words.iter().all(|word| word.len() <= WORD), "{words:?}");
        assert_eq!(words.len(), 6);
    }

    #[test]
    fn folds_between_mailboxes_only() {
        let lina = Address {
            name: Some("Haddad, Lina".into()),
            email: "lina@example.com".into(),
        };
        let text = header("To", &vec![lina; 4]);
        for line in text.split("\r\n").filter(|l| !l.is_empty()) {
            assert!(line.len() <= LINE, "{line}");
            assert_eq!(
                line.matches('"').count() % 2,
                0,
                "a fold inside quotes: {line}"
            );
        }
        assert!(text.contains(",\r\n \"Haddad, Lina\""), "{text}");
    }

    #[test]
    fn rejects_unsafe_and_non_ascii_addresses() {
        for email in [
            "",
            "lina",
            "@example.com",
            "lina@",
            "a b@example.com",
            "a@example.com\r\nBcc: x@example.com",
            "<a@example.com>",
            "zoë@example.com",
            "lina@exämple.com",
            &format!("{}@example.com", "a".repeat(250)),
        ] {
            assert!(!valid_email(email), "{email:?}");
        }
        assert!(valid_email("lina+news@example.com"));
        assert!(message_id_text("a@b\r\nX: y").is_err());
        assert!(message_id_text("ä@b").is_err());
        assert_eq!(message_id_text(" <a@b> ").unwrap(), "a@b");
        assert_eq!(one_line("Hi\r\nBcc: x"), "Hi Bcc: x");
    }

    #[test]
    fn content_types() {
        assert_eq!(content_type("Image/PNG"), "image/png");
        assert_eq!(
            content_type("application/vnd.example+json"),
            "application/vnd.example+json"
        );
        assert_eq!(
            content_type("text/plain; charset=utf-8"),
            "application/octet-stream"
        );
        assert_eq!(content_type("png"), "application/octet-stream");
        assert_eq!(
            calendar_method("text/calendar; method=reply").as_deref(),
            Some("REPLY")
        );
        for other in [
            "text/calendar",
            "text/plain; method=REPLY",
            "text/calendar; method=RE\r\nX: y",
            "text/calendar; charset=utf-8",
            "text/calendar; method=",
        ] {
            assert_eq!(calendar_method(other), None, "{other}");
        }
    }

    /// An invitation goes as a `text/calendar` part with its METHOD (RFC 6047), so that mail
    /// readers show it as one.
    #[test]
    fn an_invitation_part_names_its_method() {
        use mail_parser::{MessageParser, MimeHeaders, PartType};
        let draft = Draft {
            from: Some(Address {
                name: None,
                email: "lina@example.com".into(),
            }),
            to: vec![Address {
                name: None,
                email: "boss@example.com".into(),
            }],
            subject: "Accepted: Review".into(),
            text: "Accepted: Review".into(),
            attachments: vec![DraftAttachment {
                name: "invite.ics".into(),
                mime_type: "text/calendar; method=REPLY".into(),
                data: b"BEGIN:VCALENDAR\r\nMETHOD:REPLY\r\nEND:VCALENDAR\r\n".to_vec(),
                content_id: None,
            }],
            ..Draft::default()
        };
        let raw = build(&draft, 0, "a@example.com").unwrap();
        let mail = MessageParser::default().parse(&raw).unwrap();
        let kind = |at: usize| {
            let t = mail.parts[at].content_type().unwrap();
            format!("{}/{}", t.ctype(), t.subtype().unwrap_or_default())
        };
        let tree: Vec<String> = (0..mail.parts.len()).map(kind).collect();
        assert_eq!(
            tree,
            [
                "multipart/mixed",
                "multipart/alternative",
                "text/plain",
                "text/calendar",
                "application/ics",
            ],
            "{}",
            String::from_utf8_lossy(&raw)
        );
        let PartType::Multipart(children) = &mail.parts[1].body else {
            panic!("the alternative holds the text and the calendar");
        };
        assert_eq!(children, &[2, 3]);
        let calendar = &mail.parts[3];
        let kind = calendar.content_type().unwrap();
        assert_eq!(kind.attribute("method"), Some("REPLY"));
        assert_eq!(kind.attribute("charset"), Some("UTF-8"));
        assert!(calendar.content_disposition().is_none(), "a body part");
        let body = String::from_utf8_lossy(calendar.contents());
        assert!(body.contains("METHOD:REPLY"), "the same METHOD: {body}");
        let file = &mail.parts[4];
        assert_eq!(file.attachment_name(), Some("invite.ics"));
        assert_eq!(file.contents(), draft.attachments[0].data.as_slice());
    }
}
