//! The sent-mail finder: the signature a person already uses, found in their last sent mail.
//!
//! The caller reads the text bodies of the last sent messages from the store. The finder cuts
//! each one at its quote (a `>` line, a reply header, a forward), takes the end of what the
//! person wrote (after a `-- ` line when there is one), and looks for a block of lines that
//! ends most of them. A block is refused when it is a list footer or a device line, or when it
//! is only a sign-off. The fields are then guessed from the block, where that is safe.

use crate::model::{Fields, Link};

/// The most lines a signature block has.
const MAX_LINES: usize = 12;
/// The longest block, in characters.
const MAX_CHARS: usize = 800;

/// The signature found in sent mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The block, one line per line, as the person wrote it.
    pub block: String,
    pub fields: Fields,
}

/// The signature block that ends most of `bodies` (the text bodies of the person's last sent
/// messages), or `None`.
pub fn find(bodies: &[&str]) -> Option<Found> {
    let tails: Vec<Vec<String>> = bodies
        .iter()
        .map(|b| tail(b))
        .filter(|t| !t.is_empty())
        .collect();
    let n = tails.len();
    if n < 2 {
        return None;
    }
    let mut block = None;
    'size: for k in (1..=MAX_LINES).rev() {
        let mut counts: Vec<(&[String], usize)> = Vec::new();
        for t in tails.iter().filter(|t| t.len() >= k) {
            let suffix = &t[t.len() - k..];
            match counts.iter_mut().find(|(s, _)| *s == suffix) {
                Some((_, c)) => *c += 1,
                None => counts.push((suffix, 1)),
            }
        }
        if let Some((suffix, _)) = counts.into_iter().find(|(_, c)| *c >= 2 && c * 2 > n) {
            block = Some(suffix.to_vec());
            break 'size;
        }
    }
    let mut lines = block?;
    // A sign-off and a first name above the signature are not part of it.
    while lines.first().is_some_and(|l| is_sign_off(l)) {
        lines.remove(0);
    }
    if lines.len() >= 2
        && !lines[0].contains(' ')
        && lines[1].starts_with(&format!("{} ", lines[0]))
    {
        lines.remove(0);
    }
    lines.retain(|l| !is_device_line(l));
    let joined = lines.join("\n");
    let lower = joined.to_lowercase();
    if lines.is_empty()
        || joined.chars().count() > MAX_CHARS
        || LIST_FOOTER.iter().any(|w| lower.contains(w))
    {
        return None;
    }
    let fields = guess_fields(&joined);
    // One line with no link and no phone is a name under a sign-off, not a signature.
    if lines.len() < 2 && fields.links.is_empty() && fields.phone.is_empty() {
        return None;
    }
    Some(Found {
        block: joined,
        fields,
    })
}

/// Words of a mailing list's footer.
const LIST_FOOTER: &[&str] = &[
    "unsubscribe",
    "mailing list",
    "google groups",
    "to post to this group",
    "view in browser",
    "view this email",
    "manage your preferences",
    "email preferences",
    "you are receiving",
    "you received this",
    "this message was sent to",
    "list-help",
];

fn is_device_line(line: &str) -> bool {
    let l = line.to_lowercase();
    [
        "sent from my ",
        "sent from mail for",
        "get outlook for",
        "sent with ",
        "sent via ",
    ]
    .iter()
    .any(|p| l.starts_with(p))
}

fn is_sign_off(line: &str) -> bool {
    let l = line
        .trim()
        .trim_end_matches([',', '!', '.', ' '])
        .to_lowercase();
    matches!(
        l.as_str(),
        "thanks"
            | "thank you"
            | "many thanks"
            | "thanks a lot"
            | "thx"
            | "best"
            | "all the best"
            | "best regards"
            | "best wishes"
            | "kind regards"
            | "warm regards"
            | "warmly"
            | "regards"
            | "cheers"
            | "sincerely"
            | "yours"
            | "speak soon"
            | "talk soon"
            | "take care"
    )
}

/// The last lines of what the person wrote: no quote, no blank lines, after the last `-- `
/// line when there is one.
fn tail(body: &str) -> Vec<String> {
    let all: Vec<&str> = body.lines().collect();
    let mut own: Vec<&str> = Vec::new();
    for (i, line) in all.iter().enumerate() {
        if quote_starts(line, &all[i + 1..]) {
            break;
        }
        own.push(line);
    }
    let start = own
        .iter()
        .rposition(|l| l.trim_end() == "--")
        .map_or(0, |i| i + 1);
    let lines: Vec<String> = own[start..]
        .iter()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect();
    lines[lines.len().saturating_sub(MAX_LINES)..].to_vec()
}

/// True when `line` starts the quoted or forwarded part.
fn quote_starts(line: &str, next: &[&str]) -> bool {
    let t = line.trim();
    let l = t.to_lowercase();
    if t.starts_with('>') {
        return true;
    }
    let wrote = |s: &str| {
        let s = s.trim().to_lowercase();
        s.ends_with("wrote:")
            || s.ends_with("a écrit :")
            || s.ends_with("a écrit:")
            || s.ends_with("schrieb:")
            || s.ends_with("escribió:")
            || s.ends_with("scritto:")
    };
    if wrote(t) && (l.starts_with("on ") || l.contains('@') || l.contains(',')) {
        return true;
    }
    // "On Mon, 1 Dec 2026 … Lina <lina@example.com>" with "wrote:" on the next line.
    if l.starts_with("on ") && next.first().is_some_and(|n| wrote(n)) {
        return true;
    }
    if (t.starts_with('-') && (l.contains("original message") || l.contains("forwarded message")))
        || l.starts_with("begin forwarded message")
    {
        return true;
    }
    if t.len() >= 10 && t.chars().all(|c| c == '_') {
        return true;
    }
    // An Outlook header block: "From:" and then "Sent:", "Date:", "To:" or "Subject:".
    if l.starts_with("from:") {
        return next.iter().take(4).any(|n| {
            let n = n.trim().to_lowercase();
            ["sent:", "date:", "to:", "subject:"]
                .iter()
                .any(|h| n.starts_with(h))
        });
    }
    false
}

/// Guesses the fields from a signature's text. Only what is clear: a name that looks like a
/// name, a phone with 7 to 15 digits, addresses that look like web addresses, and a title and
/// company from the line under the name.
pub fn guess_fields(block: &str) -> Fields {
    let mut fields = Fields::default();
    let mut texts: Vec<String> = Vec::new();
    for line in block.lines().map(str::trim).filter(|l| !l.is_empty()) {
        for segment in line
            .split(['|', '•'])
            .flat_map(|s| s.split(" · "))
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Some(phone) = phone(segment) {
                if fields.phone.is_empty() {
                    fields.phone = phone;
                }
                continue;
            }
            let urls = urls(segment);
            if !urls.is_empty() {
                for url in urls {
                    if !fields.links.iter().any(|l| l.url == url) {
                        fields.links.push(Link { url, label: None });
                    }
                }
                continue;
            }
            if segment.contains('@') || segment.chars().filter(char::is_ascii_digit).count() > 3 {
                continue;
            }
            texts.push(segment.to_owned());
        }
    }
    let mut texts = texts.into_iter();
    if let Some(first) = texts.next() {
        if looks_like_name(&first) {
            fields.name = first;
        } else {
            texts = std::iter::once(first)
                .chain(texts)
                .collect::<Vec<_>>()
                .into_iter();
        }
    }
    let rest: Vec<String> = texts.take(2).collect();
    match rest.as_slice() {
        [one] => (fields.title, fields.company) = split_role(one),
        [title, company] => {
            let (t, c) = split_role(title);
            if c.is_empty() {
                fields.title = t;
                fields.company = company.clone();
            } else {
                (fields.title, fields.company) = (t, c);
            }
        }
        _ => {}
    }
    fields
}

/// "Head of Design at Acme", "Head of Design, Acme": the title and the company.
fn split_role(s: &str) -> (String, String) {
    if let Some((t, c)) = s.split_once(" at ") {
        return (t.trim().to_owned(), c.trim().to_owned());
    }
    let parts: Vec<&str> = s.split(", ").collect();
    if parts.len() == 2 {
        return (parts[0].trim().to_owned(), parts[1].trim().to_owned());
    }
    (s.trim().to_owned(), String::new())
}

fn looks_like_name(s: &str) -> bool {
    const PARTICLES: &[&str] = &[
        "de", "da", "van", "von", "der", "al", "el", "bin", "la", "le", "di",
    ];
    let words: Vec<&str> = s.split_whitespace().collect();
    (1..=4).contains(&words.len())
        && s.chars().count() <= 40
        && words.iter().all(|w| {
            PARTICLES.contains(&w.to_lowercase().as_str())
                || (w.chars().next().is_some_and(char::is_uppercase)
                    && w.chars().all(|c| c.is_alphabetic() || "'-.".contains(c)))
        })
}

/// A phone number, with its label ("Tel:", "M:") cut off.
fn phone(segment: &str) -> Option<String> {
    let lower = segment.to_ascii_lowercase();
    let mut s = segment;
    for label in [
        "phone", "mobile", "mob", "cell", "tel", "office", "direct", "fax", "m", "t", "p",
    ] {
        if let Some(rest) = lower.strip_prefix(label)
            && let Some(rest) = rest.trim_start().strip_prefix([':', '.'])
        {
            s = segment[segment.len() - rest.len()..].trim();
            break;
        }
    }
    let digits = s.chars().filter(char::is_ascii_digit).count();
    let plain = s
        .chars()
        .all(|c| c.is_ascii_digit() || " +-().".contains(c));
    (plain
        && (7..=15).contains(&digits)
        && s.chars()
            .next()
            .is_some_and(|c| c == '+' || c == '(' || c.is_ascii_digit()))
    .then(|| s.to_owned())
}

/// The web addresses in a segment: `https://…`, `www.…`, or a bare `host.tld/path`.
fn urls(segment: &str) -> Vec<String> {
    segment
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| "<>()[],;\"'".contains(c))
                .trim_end_matches('.')
        })
        .filter(|w| !w.contains('@') || w.contains("/@"))
        .filter(|w| {
            let l = w.to_ascii_lowercase();
            if l.starts_with("https://") || l.starts_with("http://") {
                return l.len() > 10;
            }
            let host = l.split('/').next().unwrap_or("");
            let labels: Vec<&str> = host.split('.').collect();
            labels.len() >= 2
                && labels.iter().all(|p| {
                    !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
                && labels.last().is_some_and(|tld| {
                    tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic())
                })
        })
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIG: &str = "Lina Haddad\nHead of Design · Acme\n+1 555 0100\nhttps://acme.example.com | linkedin.com/in/linahaddad";

    fn mail(text: &str, sign_off: &str) -> String {
        format!("{text}\n\n{sign_off}\nLina\n\n{SIG}\n")
    }

    #[test]
    fn finds_a_personal_signature() {
        let bodies = [
            mail(
                "Hi Sam,\n\nThe files are ready. I put them in the shared folder.",
                "Thanks,",
            ),
            mail("Can we move the call to Thursday?", "Best,"),
            format!(
                "Sounds good.\n\n-- \n{SIG}\n\nOn Mon, 1 Dec 2026 at 10:00, Sam Lee <sam@example.com> wrote:\n> Shall we?\n> Sam"
            ),
            mail("Here is the draft.", "Cheers,"),
            "Quick one: yes.\nSent from my iPhone".to_owned(),
        ];
        let bodies: Vec<&str> = bodies.iter().map(String::as_str).collect();
        let found = find(&bodies).expect("a signature");
        assert_eq!(found.block, SIG);
        let f = found.fields;
        assert_eq!(f.name, "Lina Haddad");
        assert_eq!(f.title, "Head of Design");
        assert_eq!(f.company, "Acme");
        assert_eq!(f.phone, "+1 555 0100");
        assert_eq!(
            f.links.iter().map(|l| l.url.as_str()).collect::<Vec<_>>(),
            ["https://acme.example.com", "linkedin.com/in/linahaddad"]
        );
    }

    #[test]
    fn the_dash_line_is_not_part_of_the_signature() {
        let bodies: Vec<String> = ["Yes.", "No.", "Maybe."]
            .iter()
            .map(|t| format!("{t}\n\n-- \n{SIG}"))
            .collect();
        let bodies: Vec<&str> = bodies.iter().map(String::as_str).collect();
        assert_eq!(find(&bodies).unwrap().block, SIG);
    }

    #[test]
    fn finds_an_outlook_signature_above_the_quote() {
        let sig = "Sam Lee\nCTO at Example Corp\nMobile: (555) 010-0199";
        let bodies: Vec<String> = ["Approved.", "Please send the invoice.", "Noted, thanks."]
            .iter()
            .map(|t| format!("{t}\n\n{sig}\n\n________________________________\nFrom: Lina <lina@example.com>\nSent: Monday\nTo: Sam\n\nLina Haddad\nHead of Design · Acme"))
            .collect();
        let bodies: Vec<&str> = bodies.iter().map(String::as_str).collect();
        let found = find(&bodies).expect("a signature");
        assert_eq!(found.block, sig);
        assert_eq!(found.fields.name, "Sam Lee");
        assert_eq!(found.fields.title, "CTO");
        assert_eq!(found.fields.company, "Example Corp");
        assert_eq!(found.fields.phone, "(555) 010-0199");
    }

    #[test]
    fn no_repeated_block_gives_nothing() {
        let bodies = [
            "Hi, the meeting is at 3.\n\nLina",
            "Thanks for the notes. I will read them tonight.",
            "Can you send me the address?\n\nThanks,\nLina",
            "Yes, that works for me.",
        ];
        assert_eq!(find(&bodies), None);
        // A sign-off and a first name are not a signature.
        let bodies = [
            "Yes.\n\nThanks,\nLina",
            "No.\n\nThanks,\nLina",
            "Maybe.\n\nBest,\nLina",
        ];
        assert_eq!(find(&bodies), None);
        assert_eq!(find(&["Only one mail\n\nLina Haddad\nAcme"]), None);
        // A block that ends only a few of the mails is not the signature.
        let bodies = [
            "One.\n\nLina Haddad\nAcme",
            "Two.\n\nLina Haddad\nAcme",
            "Three.",
            "Four.",
            "Five.",
        ];
        assert_eq!(find(&bodies), None);
        assert_eq!(find(&[]), None);
    }

    #[test]
    fn list_mail_gives_nothing() {
        let footer = "--\nYou received this message because you are subscribed to the Google Groups \"design\" group.\nTo unsubscribe from this group, send an email to design+unsubscribe@example.com.";
        let bodies: Vec<String> = ["First post", "Second post", "Third post"]
            .iter()
            .map(|t| format!("{t}\n\n{footer}"))
            .collect();
        let bodies: Vec<&str> = bodies.iter().map(String::as_str).collect();
        assert_eq!(find(&bodies), None);
        // A device line only.
        let bodies = [
            "Yes.\n\nSent from my iPhone",
            "No.\n\nSent from my iPhone",
            "Ok\n\nSent from my iPhone",
        ];
        assert_eq!(find(&bodies), None);
    }

    #[test]
    fn quoted_replies_give_nothing() {
        // Every mail quotes the same signature of someone else; the person's own text differs.
        let theirs = "> Sam Lee\n> CTO at Example Corp\n> +1 555 0199";
        let bodies: Vec<String> = ["Sure.", "I will check.", "Done, see the link."]
            .iter()
            .map(|t| format!("{t}\n\nOn Tue, 2 Dec 2026 at 09:00, Sam Lee <sam@example.com> wrote:\n> Can you?\n>\n{theirs}"))
            .collect();
        let bodies: Vec<&str> = bodies.iter().map(String::as_str).collect();
        assert_eq!(find(&bodies), None);
        let forwarded: Vec<String> = ["See below.", "FYI", "For you."]
            .iter()
            .map(|t| format!("{t}\n\n---------- Forwarded message ---------\nFrom: Sam\nSam Lee\nCTO at Example Corp\n+1 555 0199"))
            .collect();
        let forwarded: Vec<&str> = forwarded.iter().map(String::as_str).collect();
        assert_eq!(find(&forwarded), None);
    }

    #[test]
    fn guesses_only_what_is_clear() {
        let f = guess_fields("ACME support team\nwww.acme.example.com\nsupport@acme.example.com");
        assert_eq!(f.name, "");
        assert_eq!(f.title, "ACME support team");
        assert_eq!(f.links[0].url, "www.acme.example.com");
        assert_eq!(f.phone, "");
        let f =
            guess_fields("Lina van der Berg\nTel. +31 20 555 0100\nhttps://mastodon.example/@lina");
        assert_eq!(f.name, "Lina van der Berg");
        assert_eq!(f.phone, "+31 20 555 0100");
        assert_eq!(f.links[0].url, "https://mastodon.example/@lina");
        // A date or an order number is not a phone.
        assert_eq!(guess_fields("Order 2026-12-07").phone, "");
        assert_eq!(guess_fields("Lina\n12345").phone, "");
    }
}
