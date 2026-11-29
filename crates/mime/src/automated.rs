//! The Automated Message rule (CONTEXT.md): mail sent by a machine (receipts, notifications,
//! mailing lists) rather than written by a person.

/// True when the headers show a machine sent the Message. `headers` are the top-level header
/// fields as `(name, raw value)`; names match without case.
///
/// The rules, first match wins:
/// 1. `Auto-Submitted` with any value but `no` (RFC 3834).
/// 2. `Precedence: bulk` or `junk`, an auto-reply header (`X-Autoreply`, `X-Autorespond`), or
///    a delivery report (`Content-Type: multipart/report`).
/// 3. A no-reply sender: `noreply@`, `no-reply@`, `donotreply@`, `mailer-daemon@`, …
/// 4. A header that only bulk senders add: `Feedback-ID`, `X-Campaign`, `X-SES-Outgoing`, …
/// 5. A mailing list: `List-Id`, `List-Unsubscribe` or `Precedence: list`. A person's post to
///    a discussion list stays personal: the list has a `List-Post` mailto address and the
///    author is not the list. When the list rewrites `From` to its own address (DMARC, as
///    Google Groups and Mailman do), the author is in `X-Original-From`, `X-Original-Sender`,
///    `Reply-To`, or the name ("'Lina' via Team").
pub fn automated(headers: &[(&str, &str)]) -> bool {
    let headers = Headers(headers);
    if headers
        .get("auto-submitted")
        .is_some_and(|v| first_token(v) != "no")
    {
        return true;
    }
    let precedence = headers.get("precedence").map(first_token);
    if matches!(precedence.as_deref(), Some("bulk" | "junk" | "auto_reply"))
        || headers.has("x-autoreply")
        || headers.has("x-autorespond")
        || headers
            .get("content-type")
            .is_some_and(|v| first_token(v) == "multipart/report")
    {
        return true;
    }
    let from = headers.get("from").and_then(address);
    if from.as_deref().is_some_and(no_reply) {
        return true;
    }
    if headers.0.iter().any(|(name, _)| bulk_header(name)) {
        return true;
    }
    let list = headers.has("list-id")
        || headers.has("list-unsubscribe")
        || precedence.as_deref() == Some("list");
    list && !person_on_a_list(&headers, from.as_deref())
}

/// True for a header field that [`automated`] reads, besides `From` and `Reply-To`: a source
/// that copies only some headers into a summary copies these.
pub fn automated_header(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "auto-submitted",
        "precedence",
        "x-autoreply",
        "x-autorespond",
        "content-type",
        "list-id",
        "list-unsubscribe",
        "list-post",
        "x-original-from",
        "x-original-sender",
    ];
    let name = name.trim().to_ascii_lowercase();
    NAMES.contains(&name.as_str()) || bulk_header(&name)
}

struct Headers<'a>(&'a [(&'a str, &'a str)]);

impl Headers<'_> {
    fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(n, _)| n.trim().eq_ignore_ascii_case(name))
            .map(|(_, v)| *v)
    }

    fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
}

/// `auto-generated; foo` → `auto-generated`, lowercase.
fn first_token(value: &str) -> String {
    value
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

/// The address in a raw address header value: inside the last `<…>`, else the word with an
/// `@`.
fn address(value: &str) -> Option<String> {
    let inside = value.rfind('<').and_then(|start| {
        value[start + 1..]
            .find('>')
            .map(|len| &value[start + 1..start + 1 + len])
    });
    let found = inside.or_else(|| value.split_whitespace().find(|w| w.contains('@')))?;
    let found = found.trim().trim_matches(|c| c == '"' || c == ',');
    found.contains('@').then(|| found.to_ascii_lowercase())
}

/// Senders that never read replies.
fn no_reply(address: &str) -> bool {
    let local = address.split('@').next().unwrap_or_default();
    let local: String = local
        .split('+')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | '.'))
        .collect();
    local.starts_with("noreply")
        || local.starts_with("donotreply")
        || local.starts_with("dontreply")
        || matches!(
            local.as_str(),
            "mailerdaemon" | "postmaster" | "bounce" | "bounces" | "notification" | "notifications"
        )
}

/// Headers that bulk mail services add and people's mail programs do not.
fn bulk_header(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "feedback-id",
        "x-campaign",
        "x-campaignid",
        "x-mc-user",
        "x-mandrill-user",
        "x-sg-eid",
        "x-ses-outgoing",
        "x-msfbl",
        "x-sfmc-stack",
        "x-csa-complaints",
    ];
    let name = name.trim().to_ascii_lowercase();
    NAMES.contains(&name.as_str()) || name.starts_with("x-mailgun-")
}

/// A discussion list relayed a person's post: people can post to the list (`List-Post` has a
/// mailto address) and the author is someone other than the list.
fn person_on_a_list(headers: &Headers<'_>, from: Option<&str>) -> bool {
    let Some(from) = from else { return false };
    let lists = list_addresses(headers);
    if lists.is_empty() {
        return false;
    }
    let is_list = |address: &str| lists.iter().any(|list| list == address);
    if !is_list(from) {
        return true;
    }
    // The list wrote its own address in `From` (DMARC): find the author elsewhere.
    let author = ["x-original-from", "x-original-sender", "reply-to"]
        .into_iter()
        .filter_map(|name| headers.get(name).and_then(address))
        .any(|author| !is_list(&author) && !no_reply(&author));
    author || via_name(headers.get("from").unwrap_or_default())
}

/// The mailto addresses in `List-Post`, lowercase.
fn list_addresses(headers: &Headers<'_>) -> Vec<String> {
    let Some(post) = headers.get("list-post") else {
        return Vec::new();
    };
    post.split(['<', '>', ','])
        .filter_map(|url| url.trim().strip_prefix("mailto:"))
        .map(|addr| {
            addr.split('?')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
        })
        .filter(|addr| addr.contains('@'))
        .collect()
}

/// `"'Lina Haddad' via Team" <team@example.com>`: Google Groups and Mailman name the author
/// this way when they rewrite `From`.
fn via_name(from: &str) -> bool {
    let name = from.split('<').next().unwrap_or_default();
    name.to_ascii_lowercase().contains(" via ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERSON: (&str, &str) = ("From", " Lina Haddad <lina@example.com>");

    fn with(extra: &[(&'static str, &'static str)]) -> bool {
        let mut headers = vec![PERSON, ("Subject", " Lunch?")];
        headers.extend_from_slice(extra);
        automated(&headers)
    }

    /// Each header that decides a rule here is in the list a summary copies, and a header
    /// that decides nothing is not.
    #[test]
    fn the_headers_the_rule_reads() {
        for name in [
            "Auto-Submitted",
            "precedence",
            "X-Autoreply",
            "X-Autorespond",
            "Content-Type",
            "List-Id",
            "List-Unsubscribe",
            "List-Post",
            "X-Original-From",
            "X-Original-Sender",
            "Feedback-ID",
            "X-SES-Outgoing",
            "X-Mailgun-Sid",
        ] {
            assert!(automated_header(name), "{name}");
            let alone = [("From", " Sam <sam@example.com>"), (name, " bulk")];
            let without = [("From", " Sam <sam@example.com>")];
            let decides = automated(&alone) != automated(&without)
                || matches!(
                    name,
                    "Content-Type" | "List-Post" | "X-Original-From" | "X-Original-Sender"
                );
            assert!(decides, "{name} decides nothing");
        }
        for name in ["Subject", "Received", "X-Mailer", "Message-ID", "X-Mailgun"] {
            assert!(!automated_header(name), "{name}");
        }
    }

    #[test]
    fn personal_mail_is_not_automated() {
        assert!(!with(&[]));
        assert!(!with(&[("Auto-Submitted", " no")]));
        assert!(!with(&[("Precedence", " first-class")]));
    }

    #[test]
    fn auto_submitted() {
        assert!(with(&[("Auto-Submitted", " auto-generated")]));
        assert!(with(&[(
            "auto-submitted",
            " auto-replied; owner-email=\"a@example.com\""
        )]));
        assert!(!with(&[("Auto-Submitted", " No ; note")]));
    }

    #[test]
    fn precedence_and_auto_replies() {
        assert!(with(&[("Precedence", " bulk")]));
        assert!(with(&[("Precedence", " JUNK")]));
        assert!(with(&[("Precedence", " auto_reply")]));
        assert!(with(&[("X-Autoreply", " yes")]));
        assert!(with(&[("X-Autorespond", " 1")]));
    }

    #[test]
    fn delivery_reports() {
        assert!(with(&[(
            "Content-Type",
            " multipart/report; report-type=delivery-status;\r\n boundary=\"b\""
        )]));
        assert!(with(&[("Content-Type", " Multipart/Report")]));
        assert!(!with(&[(
            "Content-Type",
            " multipart/mixed; boundary=\"b\""
        )]));
    }

    #[test]
    fn proton_message_ids_are_personal() {
        // Proton Mail adds X-Pm-Message-Id to a person's mail too.
        assert!(!with(&[("X-Pm-Message-Id", " <abc@protonmail.example>")]));
    }

    #[test]
    fn no_reply_senders() {
        for from in [
            "noreply@example.com",
            "\"Shop\" <no-reply@shop.example.com>",
            "No Reply <no_reply+receipts@example.com>",
            "DoNotReply@example.org",
            "do-not-reply@example.org",
            "MAILER-DAEMON@mx.example.com",
            "postmaster@example.com",
            "Example <notifications@example.com>",
            "bounces@lists.example.org",
        ] {
            assert!(automated(&[("From", from)]), "{from}");
        }
        for from in [
            "replies@example.com",
            "Noreen <noreen@example.com>",
            "not-an-address",
        ] {
            assert!(!automated(&[("From", from)]), "{from}");
        }
    }

    #[test]
    fn bulk_sender_headers() {
        for name in [
            "Feedback-ID",
            "X-Campaign",
            "X-campaignid",
            "X-MC-User",
            "X-Mandrill-User",
            "X-SG-EID",
            "X-SES-Outgoing",
            "X-MSFBL",
            "x-sfmc-stack",
            "X-CSA-Complaints",
            "X-Mailgun-Sid",
        ] {
            assert!(with(&[(name, " abc")]), "{name}");
        }
    }

    #[test]
    fn mailing_lists() {
        assert!(with(&[("List-Id", " News <news.example.com>")]));
        assert!(with(&[("List-Unsubscribe", " <mailto:leave@example.com>")]));
        assert!(with(&[("Precedence", " list")]));
    }

    #[test]
    fn a_person_on_a_discussion_list_stays_personal() {
        let list = [
            ("List-Id", " Team <team.example.com>"),
            ("List-Post", " <mailto:team@example.com>"),
            ("List-Unsubscribe", " <mailto:team+leave@example.com>"),
            ("Precedence", " list"),
        ];
        assert!(!with(&list));
        // Google Groups style: a web link first, then the mailto.
        assert!(!with(&[
            ("List-Id", " <team.example.com>"),
            (
                "List-Post",
                " <https://groups.example.com/team>, <mailto:Team@example.com>"
            ),
        ]));
    }

    #[test]
    fn a_rewritten_from_still_shows_the_person() {
        let list = [
            ("List-Id", " <team.example.com>"),
            ("List-Post", " <mailto:team@example.com>"),
            ("Precedence", " list"),
        ];
        let post = |extra: &[(&'static str, &'static str)]| {
            let mut headers = vec![("From", " Team <team@example.com>")];
            headers.extend_from_slice(&list);
            headers.extend_from_slice(extra);
            automated(&headers)
        };
        // Google Groups names the author.
        let mut groups = vec![("From", " \"'Lina Haddad' via Team\" <team@example.com>")];
        groups.extend_from_slice(&list);
        assert!(!automated(&groups));
        assert!(!post(&[(
            "X-Original-From",
            " Lina Haddad <lina@example.com>"
        )]));
        assert!(!post(&[("X-Original-Sender", " lina@example.com")]));
        // Mailman puts the author in Reply-To.
        assert!(!post(&[("Reply-To", " Lina Haddad <lina@example.com>")]));
        // Headers that only name the list again, or a no-reply address, do not count.
        assert!(post(&[("Reply-To", " <team@example.com>")]));
        assert!(post(&[("X-Original-Sender", " noreply@example.com")]));
    }

    #[test]
    fn a_list_that_sends_as_itself_is_automated() {
        let headers = [
            ("From", " Team <team@example.com>"),
            ("List-Id", " <team.example.com>"),
            ("List-Post", " <mailto:team@example.com>"),
        ];
        assert!(automated(&headers));
        // An announce list: no one can post.
        assert!(with(&[
            ("List-Id", " <news.example.com>"),
            ("List-Post", " NO")
        ]));
        // A bulk signal wins over the person rule.
        assert!(with(&[
            ("List-Id", " <team.example.com>"),
            ("List-Post", " <mailto:team@example.com>"),
            ("Precedence", " bulk"),
        ]));
    }

    #[test]
    fn reads_folded_and_odd_values() {
        assert!(automated(&[(
            "From",
            " =?utf-8?q?Caf=C3=A9?=\r\n <noreply@example.com>"
        )]));
        assert!(!automated(&[("From", " <>"), ("From", "")]));
        assert!(!automated(&[]));
    }
}
