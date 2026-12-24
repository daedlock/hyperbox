//! A mailbox of Hyperbox in the person's own Cloudflare account (docs/adr/0031). It has no profile: the
//! address says nothing of it, and only the JMAP session of the Account does.
//!
//! Source: <https://developers.cloudflare.com/email-service/api/route-emails/email-handler/#authentication-results>.

/// The start of the name of each mailbox, and the hex digits after it.
pub const NAME: &str = "hyperbox-mail-";
pub const DIGITS: usize = 12;
/// Of the JMAP session (RFC 8620 §2.2).
pub const SESSION_PATH: &str = "/.well-known/jmap";
/// The authserv-id of the Authentication-Results header that Email Routing puts on top of each mail
/// before the mailbox gets it. No mail comes to a mailbox in another way.
pub const AUTHSERV_ID: &str = "mx.cloudflare.net";

/// The host of a mailbox of Hyperbox, from the URL of its JMAP session. `None` for each other
/// server, and for a URL with anything more in it.
pub fn mailbox_host(session: &str) -> Option<&str> {
    let host = session
        .strip_prefix("https://")?
        .strip_suffix(SESSION_PATH)?;
    let (name, dev) = host.strip_suffix(".workers.dev")?.split_once('.')?;
    let digits = name.strip_prefix(NAME)?;
    let is_name = digits.len() == DIGITS
        && digits
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    (is_name && is_label(dev)).then_some(host)
}

/// One label of a host name (RFC 1123).
pub fn is_label(text: &str) -> bool {
    (1..=63).contains(&text.len())
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !text.starts_with('-')
        && !text.ends_with('-')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hyperbox sends the password of an account there without a token to look the host up.
    #[test]
    fn only_a_mailbox_of_hyperbox_has_a_host() {
        let host = "hyperbox-mail-b729c95a123c.lina.workers.dev";
        assert_eq!(
            mailbox_host(&format!("https://{host}/.well-known/jmap")),
            Some(host)
        );
        for other in [
            "https://api.fastmail.com/jmap/session",
            "http://hyperbox-mail-b729c95a123c.lina.workers.dev/.well-known/jmap",
            "https://hyperbox-mail-b729c95a123.lina.workers.dev/.well-known/jmap",
            "https://hyperbox-mail-B729C95A123C.lina.workers.dev/.well-known/jmap",
            "https://hyperbox-mail-b729c95a123c.workers.dev/.well-known/jmap",
            "https://hyperbox-mail-b729c95a123c.a.b.workers.dev/.well-known/jmap",
            "https://hyperbox-mail-b729c95a123c.a@b.workers.dev/.well-known/jmap",
            "https://hyperbox-mail-b729c95a123c.lina.workers.dev:8443/.well-known/jmap",
            "https://hyperbox-mail-b729c95a123c.lina.workers.dev.example.com/.well-known/jmap",
            "https://example.com/hyperbox-mail-b729c95a123c.lina.workers.dev/.well-known/jmap",
            "https://hyperbox-mail-b729c95a123c.lina.workers.dev/.well-known/jmap?x",
            "",
        ] {
            assert_eq!(mailbox_host(other), None, "{other}");
        }
    }
}
