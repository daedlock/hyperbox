//! The checks before a send: what the person may have missed. The composer shows them in one
//! dialog with "Send anyway" and "Go back"; none of them stops a send.
//!
//! - A forgotten file: the person's own text (not a quote, not the signature) says a file is
//!   attached, and none is. English, with the common phrases in German, French and Spanish. A
//!   word right after a negation ("no attachment needed", "without attachments") or after
//!   someone else's ("your attachment") does not count.
//! - No subject on a new message (a reply or a forward has one from the original).
//! - Reply all to a message you got in Bcc: you are not in its To or Cc.
//! - More than [`MANY_PEOPLE`] people in To and Cc.
//! - With Settings › Compose › "Mark addresses outside my domains" on: the people whose
//!   address is outside those domains ([`internal_domains`]).
//! - A snippet's variable that had no value is still in the person's own text (`{first_name}`).

use serde::Deserialize;

use super::snippets::placeholders;
use super::{Field, Kind, Request};

/// More people than this in To and Cc asks first.
pub const MANY_PEOPLE: usize = 25;

/// Words and phrases that say a file is attached, lowercase, as whole words.
const ATTACHED: &[&str] = &[
    // English
    "attached",
    "attachment",
    "attachments",
    "attaching",
    "i attach",
    "enclosed",
    "pfa",
    // German
    "anbei",
    "angehängt",
    "im anhang",
    "siehe anhang",
    // French
    "ci-joint",
    "ci-jointe",
    "ci-joints",
    "ci-jointes",
    "pièce jointe",
    "pièces jointes",
    // Spanish
    "adjunto",
    "adjunta",
    "adjuntos",
    "adjuntas",
    "adjuntado",
];

/// A word before the phrase that turns it around: a negation, or someone else's file.
const NOT_MINE: &[&str] = &[
    "no", "not", "without", "nothing", "never", "your", "their", "his", "her", "kein", "keine",
    "keinen", "ohne", "nicht", "ihr", "ihre", "ihren", "dein", "deine", "deinen", "sans", "pas",
    "aucun", "aucune", "votre", "vos", "ta", "tes", "sin", "ningún", "ninguna", "ningun", "su",
    "sus", "tu", "tus",
];

/// How many words before a phrase a negation reaches ("I have not attached").
const REACH: usize = 3;

/// What the check needs: the send's fields, the number of files, and whether the person was
/// in Bcc of the original (`compose::Start::in_bcc`).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    #[serde(flatten)]
    pub request: Request,
    #[serde(default)]
    pub files: usize,
    #[serde(default)]
    pub in_bcc: bool,
    /// The person's own domains while "Mark addresses outside my domains" is on; empty when
    /// it is off.
    #[serde(default)]
    pub internal: Vec<String>,
}

/// Public mail services: a domain that many strangers share says nothing about who is inside.
const PUBLIC_DOMAINS: &[&str] = &[
    "aol.com",
    "fastmail.com",
    "fastmail.fm",
    "gmail.com",
    "gmx.com",
    "gmx.de",
    "gmx.net",
    "googlemail.com",
    "hotmail.com",
    "icloud.com",
    "live.com",
    "mac.com",
    "mail.com",
    "me.com",
    "msn.com",
    "outlook.com",
    "pm.me",
    "proton.me",
    "protonmail.com",
    "web.de",
    "yahoo.com",
    "yandex.com",
    "yandex.ru",
    "ymail.com",
    "zoho.com",
];

/// The domain of an address, lower case; empty without one.
fn domain(email: &str) -> String {
    email
        .trim()
        .rsplit_once('@')
        .map_or(String::new(), |(_, d)| {
            d.trim_end_matches('>').trim().to_lowercase()
        })
}

/// The domains of "Mark addresses outside my domains": the ones `typed` names (commas or
/// spaces between them, an `@` before one is fine), else the domains of the person's own
/// addresses (`own`) that are not public mail services.
pub fn internal_domains(typed: &str, own: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let typed: Vec<String> = typed
        .split([',', ' ', ';', '\n'])
        .map(|d| d.trim().trim_start_matches('@').to_lowercase())
        .filter(|d| !d.is_empty())
        .collect();
    let all = if typed.is_empty() {
        own.iter()
            .map(|e| domain(e))
            .filter(|d| !d.is_empty() && !PUBLIC_DOMAINS.contains(&d.as_str()))
            .collect()
    } else {
        typed
    };
    for d in all {
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

/// Whether `email` is outside `internal` (a domain there, or one of its subdomains). False
/// when `internal` is empty: the marking is off.
pub fn is_external(email: &str, internal: &[String]) -> bool {
    let d = domain(email);
    !internal.is_empty()
        && !d.is_empty()
        && !internal
            .iter()
            .any(|i| d == *i || d.strip_suffix(i.as_str()).is_some_and(|s| s.ends_with('.')))
}

/// "outside example.com", "outside example.com or example.org", "outside a.com, b.com or c.com".
fn outside(internal: &[String]) -> String {
    match internal {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// What may be wrong, as sentences for people, in the dialog's order.
pub fn problems(check: &Check) -> Vec<String> {
    let request = &check.request;
    let mut out = Vec::new();
    let written = request.written();
    if check.files == 0 && mentions_attachment(&written) {
        out.push("Your text mentions a file, but nothing is attached.".to_string());
    }
    if request.kind == Kind::New && request.subject.trim().is_empty() {
        out.push("This message has no subject.".to_string());
    }
    if request.kind == Kind::ReplyAll && check.in_bcc {
        out.push("You were in Bcc. Replying to all tells everyone you got it.".to_string());
    }
    let people = request
        .recipients
        .iter()
        .filter(|r| r.field != Field::Bcc)
        .count();
    if people > MANY_PEOPLE {
        out.push(format!("This goes to {people} people."));
    }
    let external = request
        .recipients
        .iter()
        .filter(|r| !r.invalid && is_external(&r.email, &check.internal))
        .count();
    match external {
        0 => {}
        1 => out.push(format!("1 person is outside {}.", outside(&check.internal))),
        n => out.push(format!(
            "{n} people are outside {}.",
            outside(&check.internal)
        )),
    }
    match placeholders(&own_text(&written)).as_slice() {
        [] => {}
        [one] => out.push(format!("A placeholder is still in the text: {one}")),
        many => out.push(format!(
            "Placeholders are still in the text: {}",
            many.join(", ")
        )),
    }
    out
}

/// Whether `text` (the person's own text) says a file is attached. Quoted lines ("> "), and
/// everything after a signature line ("-- ") or a forwarded or original message header, are
/// someone else's words.
pub fn mentions_attachment(text: &str) -> bool {
    own_text(text)
        .split(['.', '!', '?', ';', '\n'])
        .any(|sentence| sentence_mentions(&words(sentence)))
}

/// The lines of `text` that are the person's own words: not quoted, and before a signature line
/// or a forwarded or original message header.
fn own_text(text: &str) -> String {
    let mut own = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "--"
            || line.trim_end() == "-- "
            || trimmed.starts_with("---------- Forwarded message")
            || trimmed.starts_with("-----Original Message-----")
        {
            break;
        }
        if !trimmed.starts_with('>') {
            own.push(line);
        }
    }
    own.join("\n")
}

/// The lowercase words of `text`: letters and digits, with ' and - inside a word.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('’', "'")
        .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '-'))
        .map(|w| w.trim_matches(['\'', '-']))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn sentence_mentions(words: &[String]) -> bool {
    ATTACHED.iter().any(|phrase| {
        let phrase: Vec<&str> = phrase.split(' ').collect();
        words.windows(phrase.len()).enumerate().any(|(at, window)| {
            window.iter().zip(&phrase).all(|(w, p)| w == p)
                && !words[at.saturating_sub(REACH)..at]
                    .iter()
                    .any(|w| NOT_MINE.contains(&w.as_str()) || w.ends_with("n't"))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::{Recipient, SignatureUse};

    fn check(kind: Kind, subject: &str, text: &str) -> Check {
        Check {
            request: Request {
                quote_in_text: false,
                inline_files: vec![],
                kind,
                account: 1,
                recipients: vec![Recipient::typed("lina@example.com")],
                subject: subject.into(),
                text: text.into(),
                html: None,
                plain: true,
                message: if kind == Kind::New { -1 } else { 7 },
                at: None,
                from: None,
                signature: None,
            },
            files: 0,
            in_bcc: false,
            internal: Vec::new(),
        }
    }

    #[test]
    fn phrases_that_say_a_file_is_attached_are_caught() {
        for text in [
            "I've attached the report.",
            "Please see attached",
            "See the attached file for details",
            "Please find attached the invoice",
            "The attachment has the numbers",
            "Two attachments: the plan and the budget",
            "I'm attaching the slides now",
            "I attach my CV",
            "Enclosed is the signed form",
            "PFA",
            "Anbei die Rechnung",
            "Die Folien sind im Anhang",
            "Veuillez trouver ci-joint le contrat",
            "Voici la pièce jointe",
            "Te envío el archivo adjunto",
            "Hi Lina,\n\nI’ve ATTACHED it.\n\nThanks",
        ] {
            assert!(mentions_attachment(text), "{text}");
        }
    }

    #[test]
    fn other_words_negations_and_someone_elses_files_are_not() {
        for text in [
            "",
            "See you at lunch.",
            "The unattached garage is for sale",
            "No attachment needed, the link works",
            "I have not attached it yet",
            "I haven't attached the file, it is too big",
            "Sent without attachments on purpose",
            "Thanks for your attachment!",
            "Their attachments did not open",
            "Ohne Anhang, bitte",
            "Merci, sans pièce jointe",
            "Sin adjunto por ahora",
            "Detached house, enclosure, attach-free",
        ] {
            assert!(!mentions_attachment(text), "{text}");
        }
    }

    #[test]
    fn quotes_signatures_and_forwarded_text_are_not_the_persons_words() {
        assert!(!mentions_attachment(
            "Sounds good.\n\n> I attached the plan."
        ));
        assert!(!mentions_attachment(
            "Thanks!\n\n-- \nLina\nAttachments are scanned for viruses."
        ));
        assert!(!mentions_attachment(
            "FYI\n\n---------- Forwarded message ---------\nFrom: Omar\nSee attached."
        ));
        assert!(!mentions_attachment(
            "OK\n-----Original Message-----\nThe attachment is here"
        ));
        // The person's own line above a quote still counts.
        assert!(mentions_attachment("See attached.\n\n> Can you send it?"));
    }

    #[test]
    fn a_mention_without_files_asks_and_with_files_does_not() {
        let mut c = check(Kind::Reply, "Re: Plan", "I attached the plan.");
        assert_eq!(
            problems(&c),
            vec!["Your text mentions a file, but nothing is attached."]
        );
        c.files = 1;
        assert!(problems(&c).is_empty());
    }

    #[test]
    fn a_signature_the_composer_added_is_not_the_persons_text() {
        let mut c = check(
            Kind::New,
            "Plan",
            "Here it is.\n\nLina\nAttachments are scanned.",
        );
        c.request.signature = Some(SignatureUse {
            html: "<p>Lina</p><p>Attachments are scanned.</p>".into(),
            below: false,
            stored: None,
        });
        assert!(problems(&c).is_empty(), "{:?}", problems(&c));
        // The same words typed by the person count.
        c.request.signature = None;
        assert_eq!(problems(&c).len(), 1);
    }

    #[test]
    fn the_formatted_text_is_read_with_its_quotes() {
        let mut c = check(Kind::New, "Plan", "");
        c.request.plain = false;
        c.request.html = Some("<p>Thanks</p><blockquote><p>I attached it</p></blockquote>".into());
        assert!(problems(&c).is_empty(), "{:?}", problems(&c));
        c.request.html = Some("<p>Find <b>attached</b> the plan</p>".into());
        assert_eq!(problems(&c).len(), 1);
    }

    #[test]
    fn only_a_new_message_needs_a_subject() {
        assert_eq!(
            problems(&check(Kind::New, "  ", "Hi")),
            vec!["This message has no subject."]
        );
        assert!(problems(&check(Kind::New, "Lunch", "Hi")).is_empty());
        for kind in [Kind::Reply, Kind::ReplyAll, Kind::Forward] {
            assert!(problems(&check(kind, "", "Hi")).is_empty(), "{kind:?}");
        }
    }

    #[test]
    fn reply_all_after_bcc_asks_and_a_reply_does_not() {
        let mut c = check(Kind::ReplyAll, "Re: x", "Hi");
        c.in_bcc = true;
        assert_eq!(
            problems(&c),
            vec!["You were in Bcc. Replying to all tells everyone you got it."]
        );
        c.request.kind = Kind::Reply;
        assert!(problems(&c).is_empty());
        c.request.kind = Kind::ReplyList;
        assert!(problems(&c).is_empty());
        c.request.kind = Kind::ReplyAll;
        c.in_bcc = false;
        assert!(problems(&c).is_empty());
    }

    #[test]
    fn more_than_25_people_in_to_and_cc_asks_and_bcc_does_not_count() {
        let mut c = check(Kind::New, "All hands", "Hi");
        c.request.recipients = (0..MANY_PEOPLE)
            .map(|i| Recipient::typed(&format!("p{i}@example.com")))
            .collect();
        assert!(problems(&c).is_empty());
        let mut bcc = Recipient::typed("hidden@example.com");
        bcc.field = Field::Bcc;
        c.request.recipients.push(bcc);
        assert!(problems(&c).is_empty(), "Bcc is not counted");
        let mut cc = Recipient::typed("cc@example.com");
        cc.field = Field::Cc;
        c.request.recipients.push(cc);
        assert_eq!(problems(&c), vec!["This goes to 26 people."]);
    }

    #[test]
    fn people_outside_the_domains_are_counted_only_while_marking_is_on() {
        let mut c = check(Kind::New, "Plan", "Hi");
        c.request.recipients = [
            "Lina <lina@Example.com>",
            "ops@eu.example.com",
            "omar@partner.example",
            "sam@gmail.com",
        ]
        .into_iter()
        .map(Recipient::typed)
        .collect();
        assert!(problems(&c).is_empty(), "off: no marking");
        c.internal = vec!["example.com".into()];
        assert_eq!(problems(&c), ["2 people are outside example.com."]);
        c.internal = vec!["example.com".into(), "gmail.com".into()];
        assert_eq!(
            problems(&c),
            ["1 person is outside example.com or gmail.com."]
        );
        // A look-alike is outside; an invalid chip is the invalid check's.
        assert!(is_external("x@badexample.com", &["example.com".into()]));
        assert!(is_external(
            "x@example.com.evil.example",
            &["example.com".into()]
        ));
        assert!(!is_external("x@EXAMPLE.COM", &["example.com".into()]));
        let mut invalid = Recipient::typed("not an address@");
        invalid.invalid = true;
        c.request.recipients = vec![invalid];
        assert!(problems(&c).is_empty());
    }

    #[test]
    fn the_default_domains_are_the_own_ones_without_public_services() {
        let own = [
            "omar@example.org",
            "help@Example.org",
            "omar@gmail.com",
            "o@proton.me",
            "omar@team.example.net",
        ]
        .map(String::from);
        assert_eq!(
            internal_domains("", &own),
            ["example.org", "team.example.net"]
        );
        assert_eq!(
            internal_domains(" @Example.com, example.org;example.com\n", &own),
            ["example.com", "example.org"]
        );
        assert!(internal_domains("", &["omar@gmail.com".into()]).is_empty());
    }

    #[test]
    fn checks_parse_from_qml_json_and_bad_input_never_panics() {
        let json = r#"{"kind":"replyAll","account":2,"subject":"","text":"see attached","message":9,
            "recipients":[],"files":0,"inBcc":true}"#;
        let c: Check = serde_json::from_str(json).unwrap();
        assert_eq!(problems(&c).len(), 2);
        assert!(serde_json::from_str::<Check>(r#"{"kind":"new","files":-1}"#).is_err());
        for text in [
            "\u{0}>\u{2029}--",
            "'''---",
            "- - -",
            "ñ’’attached’",
            "\r\n> \r\n",
        ] {
            mentions_attachment(text);
        }
    }

    /// A snippet variable that had no value is still in the text: ask before it goes. One in a
    /// quote, or after the signature line, is someone else's text.
    #[test]
    fn a_placeholder_left_in_the_text_asks_first() {
        let left = check(
            Kind::Reply,
            "Re: Dinner",
            "Hi {first_name},\n\nSee you {date}.\n\n-- \n{my_name}",
        );
        assert!(
            problems(&left)
                .contains(&"Placeholders are still in the text: {first_name}, {date}".to_string()),
            "{:?}",
            problems(&left)
        );
        let one = check(Kind::Reply, "Re: Dinner", "Hi {first_name}, see you.");
        assert_eq!(
            problems(&one),
            vec!["A placeholder is still in the text: {first_name}".to_string()]
        );
        let quoted = check(
            Kind::Reply,
            "Re: Dinner",
            "Hi Lina.\n\nOn Tue, Lina wrote:\n> Use {name} here",
        );
        assert!(problems(&quoted).is_empty(), "{:?}", problems(&quoted));
        let filled = check(
            Kind::Reply,
            "Re: Dinner",
            "Hi Lina, {not a variable} and {Name}.",
        );
        assert!(problems(&filled).is_empty(), "{:?}", problems(&filled));
    }
}
