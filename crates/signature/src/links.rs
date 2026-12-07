//! Link kinds, found from the address, and their glyphs.

use crate::brands;

/// What a link points at. The kind gives the icon and the default words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LinkKind {
    Website,
    Booking,
    LinkedIn,
    X,
    GitHub,
    Instagram,
    YouTube,
    Facebook,
    Dribbble,
    Mastodon,
    /// A mail or phone link, or an address Hyperbox cannot read.
    Other,
}

/// How a glyph is drawn.
pub enum Glyph {
    /// One filled path (Simple Icons).
    Brand(&'static str),
    /// Line paths, stroked 2 px with round ends.
    Line(&'static [&'static str]),
}

impl LinkKind {
    pub const ALL: [LinkKind; 11] = [
        LinkKind::Website,
        LinkKind::Booking,
        LinkKind::LinkedIn,
        LinkKind::X,
        LinkKind::GitHub,
        LinkKind::Instagram,
        LinkKind::YouTube,
        LinkKind::Facebook,
        LinkKind::Dribbble,
        LinkKind::Mastodon,
        LinkKind::Other,
    ];

    /// The name people see (an icon's `alt`, the default words of a brand link).
    pub fn name(self) -> &'static str {
        match self {
            LinkKind::Website => "Website",
            LinkKind::Booking => "Book a time",
            LinkKind::LinkedIn => "LinkedIn",
            LinkKind::X => "X",
            LinkKind::GitHub => "GitHub",
            LinkKind::Instagram => "Instagram",
            LinkKind::YouTube => "YouTube",
            LinkKind::Facebook => "Facebook",
            LinkKind::Dribbble => "Dribbble",
            LinkKind::Mastodon => "Mastodon",
            LinkKind::Other => "Link",
        }
    }

    /// A short id for file names and logs.
    pub fn id(self) -> &'static str {
        match self {
            LinkKind::Website => "website",
            LinkKind::Booking => "booking",
            LinkKind::LinkedIn => "linkedin",
            LinkKind::X => "x",
            LinkKind::GitHub => "github",
            LinkKind::Instagram => "instagram",
            LinkKind::YouTube => "youtube",
            LinkKind::Facebook => "facebook",
            LinkKind::Dribbble => "dribbble",
            LinkKind::Mastodon => "mastodon",
            LinkKind::Other => "link",
        }
    }

    pub fn glyph(self) -> Glyph {
        match self {
            LinkKind::Website => Glyph::Line(&[
                "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20z",
                "M2 12h20",
                "M12 2a15 15 0 0 1 4 10 15 15 0 0 1-4 10 15 15 0 0 1-4-10 15 15 0 0 1 4-10z",
            ]),
            LinkKind::Booking => Glyph::Line(&[
                "M8 2v4",
                "M16 2v4",
                "M3 10h18",
                "M5 4h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z",
            ]),
            LinkKind::Other => Glyph::Line(&[
                "M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71",
                "M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71",
            ]),
            LinkKind::LinkedIn => Glyph::Brand(brands::LINKEDIN),
            LinkKind::X => Glyph::Brand(brands::X),
            LinkKind::GitHub => Glyph::Brand(brands::GITHUB),
            LinkKind::Instagram => Glyph::Brand(brands::INSTAGRAM),
            LinkKind::YouTube => Glyph::Brand(brands::YOUTUBE),
            LinkKind::Facebook => Glyph::Brand(brands::FACEBOOK),
            LinkKind::Dribbble => Glyph::Brand(brands::DRIBBBLE),
            LinkKind::Mastodon => Glyph::Brand(brands::MASTODON),
        }
    }
}

/// Mastodon servers that do not say "mastodon" in their name.
const MASTODON_HOSTS: &[&str] = &[
    "fosstodon.org",
    "hachyderm.io",
    "infosec.exchange",
    "mas.to",
    "mstdn.social",
    "social.coop",
    "techhub.social",
];

/// The kind of a link, from its address as the person typed it (with or without `https://`).
pub fn kind_of(address: &str) -> LinkKind {
    let a = address.trim().to_ascii_lowercase();
    if a.starts_with("mailto:") || a.starts_with("tel:") {
        return LinkKind::Other;
    }
    // `@name@server.social`: a Mastodon handle.
    if a.starts_with('@') && a[1..].contains('@') {
        return LinkKind::Mastodon;
    }
    let rest = a
        .strip_prefix("https://")
        .or_else(|| a.strip_prefix("http://"))
        .unwrap_or(&a);
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host.is_empty() || !host.contains('.') {
        return LinkKind::Other;
    }
    let is = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
    if is("linkedin.com") || is("lnkd.in") {
        LinkKind::LinkedIn
    } else if is("x.com") || is("twitter.com") {
        LinkKind::X
    } else if is("github.com") || is("github.io") {
        LinkKind::GitHub
    } else if is("instagram.com") {
        LinkKind::Instagram
    } else if is("youtube.com") || is("youtu.be") {
        LinkKind::YouTube
    } else if is("facebook.com") || is("fb.com") || is("fb.me") {
        LinkKind::Facebook
    } else if is("dribbble.com") {
        LinkKind::Dribbble
    } else if host.contains("mastodon") || MASTODON_HOSTS.iter().any(|h| is(h)) {
        LinkKind::Mastodon
    } else if is("cal.com")
        || is("calendly.com")
        || is("savvycal.com")
        || host.starts_with("cal.")
        || host.starts_with("book.")
        || (is("hyperbox.email") && path.starts_with("/b/"))
    {
        LinkKind::Booking
    } else {
        LinkKind::Website
    }
}

/// The address a link goes to: the person's own when it starts with `https://`, `http://`,
/// `mailto:` or `tel:`; `https://` added to an address with no scheme. `None` for any other
/// scheme (`javascript:`, `data:`).
pub fn href(address: &str) -> Option<String> {
    let a: String = address
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect();
    if a.is_empty() {
        return None;
    }
    if let Some(handle) = a.strip_prefix('@')
        && let Some((user, server)) = handle.split_once('@')
    {
        return Some(format!("https://{server}/@{user}"));
    }
    let lower = a.to_ascii_lowercase();
    for scheme in ["https://", "http://", "mailto:", "tel:"] {
        if lower.starts_with(scheme) {
            return (a.len() > scheme.len()).then_some(a);
        }
    }
    // Any other `scheme:` before the first slash is refused; `host:port/…` is not a scheme.
    if let Some(colon) = a.find(':') {
        let before = &a[..colon];
        let port = a[colon + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        if !before.contains(['/', '.']) || port == 0 {
            return None;
        }
    }
    Some(format!("https://{a}"))
}

/// The words a link shows when the person wrote none: the address for a website or another
/// link, the brand's name for a brand.
pub fn default_words(address: &str) -> String {
    match kind_of(address) {
        LinkKind::Website | LinkKind::Other => {
            let a = address.trim();
            let lower = a.to_ascii_lowercase();
            let cut = ["https://", "http://", "mailto:", "tel:"]
                .iter()
                .find(|s| lower.starts_with(*s))
                .map_or(0, |s| s.len());
            a[cut..].trim_end_matches('/').to_owned()
        }
        kind => kind.name().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_kind() {
        for (a, k) in [
            ("linkedin.com/in/lina", LinkKind::LinkedIn),
            ("https://www.linkedin.com/in/lina", LinkKind::LinkedIn),
            ("https://x.com/lina", LinkKind::X),
            ("twitter.com/lina", LinkKind::X),
            ("github.com/lina", LinkKind::GitHub),
            ("instagram.com/lina", LinkKind::Instagram),
            ("https://youtu.be/abc", LinkKind::YouTube),
            ("facebook.com/lina", LinkKind::Facebook),
            ("dribbble.com/lina", LinkKind::Dribbble),
            ("https://mastodon.social/@lina", LinkKind::Mastodon),
            ("https://hachyderm.io/@lina", LinkKind::Mastodon),
            ("@lina@fosstodon.org", LinkKind::Mastodon),
            ("cal.com/lina", LinkKind::Booking),
            ("calendly.com/lina/30min", LinkKind::Booking),
            ("hyperbox.email/b/lina", LinkKind::Booking),
            ("acme.example.com", LinkKind::Website),
            ("https://example.com/about", LinkKind::Website),
            ("mailto:lina@example.com", LinkKind::Other),
            ("tel:+15550100", LinkKind::Other),
        ] {
            assert_eq!(kind_of(a), k, "{a}");
        }
        // Lookalikes are websites.
        for a in [
            "notlinkedin.com",
            "max.com",
            "local.example.com",
            "githubusercontent.example.com",
            "example.com/linkedin.com",
        ] {
            assert_eq!(kind_of(a), LinkKind::Website, "{a}");
        }
    }

    #[test]
    fn makes_safe_addresses() {
        assert_eq!(
            href("acme.example.com").unwrap(),
            "https://acme.example.com"
        );
        assert_eq!(
            href("HTTPS://example.com/x").unwrap(),
            "HTTPS://example.com/x"
        );
        assert_eq!(
            href("mailto:lina@example.com").unwrap(),
            "mailto:lina@example.com"
        );
        assert_eq!(
            href("example.com:8080/x").unwrap(),
            "https://example.com:8080/x"
        );
        assert_eq!(
            href("@lina@fosstodon.org").unwrap(),
            "https://fosstodon.org/@lina"
        );
        for bad in [
            "javascript:alert(1)",
            " JaVaScRiPt:x",
            "data:text/html,x",
            "vbscript:x",
            "",
            "https://",
        ] {
            assert_eq!(href(bad), None, "{bad}");
        }
    }

    #[test]
    fn default_words() {
        assert_eq!(
            super::default_words("https://acme.example.com/"),
            "acme.example.com"
        );
        assert_eq!(super::default_words("linkedin.com/in/lina"), "LinkedIn");
        assert_eq!(super::default_words("cal.com/lina"), "Book a time");
    }
}
