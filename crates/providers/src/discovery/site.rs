//! Sites: a host's registrable domain (eTLD+1, from the Public Suffix List). A server on the
//! site of the address domain is the domain owner's; one on another site needs the person's
//! yes before a password goes to it (RFC 6186 §6, Thunderbird).

/// The registrable domain of a host, lowercase (`mail.example.co.uk` → `example.co.uk`).
/// `None` for a public suffix itself or a name that is not a host.
pub fn site(host: &str) -> Option<String> {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if !crate::is_host(&host) {
        return None;
    }
    psl::domain_str(&host).map(str::to_owned)
}

/// Both hosts are on one site.
pub fn same_site(a: &str, b: &str) -> bool {
    matches!((site(a), site(b)), (Some(a), Some(b)) if a == b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_follow_the_public_suffix_list() {
        for (host, expected) in [
            ("mail.example.org", Some("example.org")),
            ("MAIL.Example.org.", Some("example.org")),
            ("example.org", Some("example.org")),
            ("in1-smtp.messagingengine.com", Some("messagingengine.com")),
            ("mx.example.co.uk", Some("example.co.uk")),
            ("lina.github.io", Some("lina.github.io")),
            ("co.uk", None),
            ("org", None),
            ("", None),
            ("exa mple.org", None),
        ] {
            assert_eq!(site(host).as_deref(), expected, "{host}");
        }
        assert!(same_site("imap.example.org", "example.org"));
        assert!(same_site("a.b.example.co.uk", "c.example.co.uk"));
        assert!(!same_site("imap.fastmail.com", "example.org"));
        assert!(!same_site("example.org.evil.test", "example.org"));
        assert!(!same_site("lina.github.io", "mallory.github.io"));
        assert!(!same_site("co.uk", "co.uk"));
    }
}
