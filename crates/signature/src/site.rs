//! The company behind a work address, for a first signature: the name and the logo its own
//! website gives (docs/adr/0025). Only a company's domain is read, never a mail provider's, and
//! only its home page and one icon: HTTPS, redirects inside its domain, small answers, a short
//! time.
//! Anything that fails gives nothing, and the signature starts from the name alone.

use std::time::Duration;

use reqwest::{Client, Url, redirect};
use resvg::{tiny_skia, usvg};

use crate::html::{self, Element};
use crate::upload::MAX_IMAGE_BYTES;

/// What the website gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Site {
    /// The company's name as the site writes it.
    pub company: Option<String>,
    /// The logo: PNG, JPEG or GIF bytes the image host takes, at least [`MIN_LOGO_PX`] a side.
    pub logo: Option<Vec<u8>>,
}

/// A smaller icon is a favicon, too blurred for a signature.
pub const MIN_LOGO_PX: u32 = 96;
/// The side an SVG icon is drawn at.
const SVG_PX: u32 = 256;
/// The most of a home page read when its head does not end sooner.
const MAX_PAGE: usize = 512 << 10;
/// The whole look, both pages and the icon.
const LIMIT: Duration = Duration::from_secs(8);

/// Mail providers and other shared domains: their website says nothing about the person.
const SHARED: &[&str] = &[
    "gmail",
    "googlemail",
    "outlook",
    "hotmail",
    "live",
    "msn",
    "yahoo",
    "ymail",
    "icloud",
    "me",
    "mac",
    "proton",
    "protonmail",
    "pm",
    "aol",
    "gmx",
    "mail",
    "yandex",
    "zoho",
    "fastmail",
    "hey",
    "tutanota",
    "tuta",
    "example",
    "qq",
    "163",
    "126",
    "naver",
    "web",
    "t-online",
    "orange",
    "free",
    "laposte",
    "libero",
    "comcast",
    "att",
    "verizon",
    "duck",
    "skiff",
    "mailbox",
    "posteo",
    "rediffmail",
];

/// The company domain of an address (its registrable part: `mail.acme.co.uk` gives
/// `acme.co.uk`), or `None` for a mail provider, a test name or anything that is not a plain host
/// name.
pub fn company_domain(address: &str) -> Option<String> {
    let (domain, name) = registrable(address.rsplit_once('@')?.1)?;
    (!SHARED.contains(&name.as_str())).then_some(domain)
}

/// The registrable part of a website's host name (`www.yahoo.com` gives `yahoo.com`), or `None`
/// for a test name or anything that is not a plain host name. Unlike [`company_domain`], a mail
/// provider's site counts: it is a website with a logo like any other.
pub fn site_domain(host: &str) -> Option<String> {
    registrable(host).map(|(domain, _)| domain)
}

/// The registrable part of a host name and its name label (`mail.acme.co.uk` gives
/// `acme.co.uk` and `acme`).
fn registrable(host: &str) -> Option<(String, String)> {
    let domain = host.trim().trim_end_matches('.').to_lowercase();
    let labels: Vec<&str> = domain.split('.').collect();
    let valid = labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
    if !valid {
        return None;
    }
    let tld = labels[labels.len() - 1];
    // A country's second level (`co.uk`, `com.au`) belongs to the suffix.
    let second = labels[labels.len() - 2];
    let suffix = if tld.len() == 2
        && ["co", "com", "org", "net", "ac", "gov", "edu", "ne", "or"].contains(&second)
    {
        2
    } else {
        1
    };
    if labels.len() <= suffix {
        return None;
    }
    let name = labels[labels.len() - suffix - 1];
    if name == "example"
        || [
            "test",
            "invalid",
            "localhost",
            "example",
            "local",
            "internal",
        ]
        .contains(&tld)
    {
        return None;
    }
    Some((
        labels[labels.len() - suffix - 1..].join("."),
        name.to_owned(),
    ))
}

/// Reads the company's website: `https://<domain>/`, then `https://www.<domain>/`.
pub async fn look(domain: &str) -> Site {
    let Some(client) = client(domain, true) else {
        return Site::default();
    };
    let bases = [
        format!("https://{domain}/"),
        format!("https://www.{domain}/"),
    ];
    tokio::time::timeout(LIMIT, look_at(&client, domain, &bases))
        .await
        .unwrap_or_default()
}

/// rustls, a short time limit, and redirects only inside the company's own domain (`acme.com`
/// to `www.acme.com`), never to another host's.
pub(crate) fn client(domain: &str, https_only: bool) -> Option<Client> {
    let domain = domain.to_owned();
    let redirect = redirect::Policy::custom(move |attempt| {
        let host = attempt.url().host_str().unwrap_or_default().to_owned();
        if attempt.previous().len() >= 3 {
            attempt.stop()
        } else if host == domain || host.ends_with(&format!(".{domain}")) {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    Client::builder()
        .use_rustls_tls()
        .https_only(https_only)
        .user_agent(format!("hyperbox/{}", hyperbox_core::version()))
        .redirect(redirect)
        .connect_timeout(Duration::from_secs(4))
        .timeout(LIMIT)
        .build()
        .ok()
}

async fn look_at(client: &Client, domain: &str, bases: &[String]) -> Site {
    for base in bases {
        let Ok(url) = Url::parse(base) else { continue };
        // Only the head matters: a large page is read up to its `</head>`.
        let Some((page, base)) = get(client, url, MAX_PAGE, true).await else {
            continue;
        };
        let page = String::from_utf8_lossy(&page);
        let found = read_page(&page, domain);
        let mut logo = None;
        let fallback = base.join("/apple-touch-icon.png").ok();
        for href in found.icons.iter().map(String::as_str) {
            let Ok(url) = base.join(href) else { continue };
            // An icon on another host is fetched too (a CDN), but only over HTTPS.
            if url.scheme() != "https" && base.scheme() == "https" {
                continue;
            }
            if let Some((bytes, _)) = get(client, url, MAX_IMAGE_BYTES, false).await
                && let Some(ok) = usable(bytes)
            {
                logo = Some(ok);
                break;
            }
        }
        if logo.is_none()
            && let Some(url) = fallback
            && let Some((bytes, _)) = get(client, url, MAX_IMAGE_BYTES, false).await
        {
            logo = usable(bytes);
        }
        return Site {
            company: found.company,
            logo,
        };
    }
    Site::default()
}

/// The answer's bytes and its address after redirects. A page (`head`) stops at its `</head>` or
/// at `max`; an image longer than `max` is no answer.
pub(crate) async fn get(
    client: &Client,
    url: Url,
    max: usize,
    head: bool,
) -> Option<(Vec<u8>, Url)> {
    fetch(client, url, max, head).await.ok()
}

/// As [`get`], with the reason when there is no answer, in words for the AI log (never the
/// address: the caller names it).
pub(crate) async fn fetch(
    client: &Client,
    url: Url,
    max: usize,
    head: bool,
) -> Result<(Vec<u8>, Url), String> {
    let mut resp = client.get(url).send().await.map_err(|e| {
        if e.is_redirect() {
            "it redirects to another host".to_owned()
        } else if e.is_timeout() {
            "it took too long".to_owned()
        } else {
            "the server could not be reached".to_owned()
        }
    })?;
    let status = resp.status();
    if status.is_redirection() {
        return Err("it redirects to another host".into());
    }
    if !status.is_success() {
        return Err(format!("the server answered {}", status.as_u16()));
    }
    let at = resp.url().clone();
    let mut body = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| "the download broke off".to_owned())?
    {
        body.extend_from_slice(&chunk);
        if body.len() > max {
            if !head {
                return Err(format!("it is larger than {} KB", max >> 10));
            }
            body.truncate(max);
            break;
        }
        if head && ends_head(&body) {
            break;
        }
    }
    if body.is_empty() {
        return Err("the answer was empty".into());
    }
    Ok((body, at))
}

fn ends_head(body: &[u8]) -> bool {
    body.windows(7).any(|w| w.eq_ignore_ascii_case(b"</head>"))
}

/// What a home page says: the company's name and its icons, best first.
#[derive(Debug, Default, PartialEq, Eq)]
struct Page {
    company: Option<String>,
    icons: Vec<String>,
}

fn read_page(page: &str, domain: &str) -> Page {
    let nodes = html::parse(page);
    let mut site_name = None;
    let mut app_name = None;
    // The parser skips a title's text (raw text, as a script's): it is read from the page.
    let title = title_of(page);
    // (rank, size, href): a touch icon first, then a large PNG, then an SVG icon.
    let mut icons: Vec<(u8, u32, String)> = Vec::new();
    html::walk(&nodes, &mut |e: &Element| match e.name.as_str() {
        "meta" => {
            let key = e
                .attr("property")
                .or_else(|| e.attr("name"))
                .unwrap_or_default()
                .to_ascii_lowercase();
            let content = e.attr("content").map(|c| c.trim().to_owned());
            match key.as_str() {
                "og:site_name" => site_name = site_name.take().or(content),
                "application-name" => app_name = app_name.take().or(content),
                _ => {}
            }
        }
        "link" => {
            let Some(href) = e.attr("href").map(|h| h.trim().to_owned()) else {
                return;
            };
            if href.is_empty() || href.starts_with("data:") {
                return;
            }
            let rel = e.attr("rel").unwrap_or_default().to_ascii_lowercase();
            let kind = e.attr("type").unwrap_or_default().to_ascii_lowercase();
            let size = e
                .attr("sizes")
                .and_then(|s| s.split_whitespace().filter_map(side).max())
                .unwrap_or(0);
            let svg = kind.contains("svg") || href.to_ascii_lowercase().ends_with(".svg");
            let rank = if rel.contains("apple-touch-icon") {
                0
            } else if rel.split_whitespace().any(|r| r == "icon") && svg {
                2
            } else if rel.split_whitespace().any(|r| r == "icon") && size >= MIN_LOGO_PX {
                1
            } else {
                return;
            };
            icons.push((rank, size, href));
        }
        _ => {}
    });
    icons.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    let mut seen = Vec::new();
    let icons = icons
        .into_iter()
        .map(|(_, _, href)| href)
        .filter(|h| {
            let new = !seen.contains(h);
            seen.push(h.clone());
            new
        })
        .take(4)
        .collect();
    let company = [site_name, app_name]
        .into_iter()
        .flatten()
        .find_map(|n| plain_name(&n))
        .or_else(|| title.as_deref().and_then(|t| from_title(t, domain)));
    Page { company, icons }
}

/// The text of the first `<title>`, entities decoded.
fn title_of(page: &str) -> Option<String> {
    let lower = page.to_ascii_lowercase();
    let open = lower.find("<title")?;
    let start = open + lower[open..].find('>')? + 1;
    let end = start + lower[start..].find("</title")?;
    let text = html::decode(page.get(start..end)?);
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// `"180x180"` → 180.
fn side(size: &str) -> Option<u32> {
    let (w, h) = size
        .to_ascii_lowercase()
        .split_once('x')
        .map(|(w, h)| (w.to_owned(), h.to_owned()))?;
    Some(w.parse::<u32>().ok()?.min(h.parse().ok()?))
}

/// A name a signature can show: short, one line, not a sentence.
fn plain_name(name: &str) -> Option<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let ok = !name.is_empty()
        && name.chars().count() <= 40
        && name.split(' ').count() <= 5
        && !name.chars().any(char::is_control)
        && !name.contains(['|', '<', '>']);
    ok.then_some(name)
}

/// The part of a page title that names the company: the one that matches the domain's name
/// ("Acme | Tools for teams" on acme.com gives "Acme").
fn from_title(title: &str, domain: &str) -> Option<String> {
    let key: String = domain
        .split('.')
        .next()?
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    title
        .split(['|', '·', '•', '—', '–', ':', '\\'])
        .flat_map(|p| p.split(" - "))
        .map(str::trim)
        .filter_map(plain_name)
        .find(|p| {
            let squeezed: String = p
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
                .to_lowercase();
            squeezed == key
                || (key.len() >= 4
                    && squeezed.starts_with(&key)
                    && squeezed.len() <= key.len() + 12)
        })
}

/// Icon bytes the image host takes, large enough for a signature: PNG, JPEG or GIF as they are,
/// an SVG drawn at [`SVG_PX`].
fn usable(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if let Some((w, h)) = raster_size(&bytes) {
        return (w.min(h) >= MIN_LOGO_PX && w.max(h) <= 2048).then_some(bytes);
    }
    let png = draw_svg(std::str::from_utf8(&bytes).ok()?, SVG_PX)?;
    let (w, h) = raster_size(&png)?;
    (w.min(h) >= MIN_LOGO_PX / 2).then_some(png)
}

/// An SVG drawn as PNG bytes, its longer side `side` px. Nothing outside the SVG is read: no
/// file, no address, no other image (an `<image>` that names one draws nothing). Text is not
/// drawn (no fonts are loaded). `None` for anything that is not a drawable SVG, or a PNG the
/// image host refuses.
pub(crate) fn draw_svg(text: &str, side: u32) -> Option<Vec<u8>> {
    if !text.contains("<svg") {
        return None;
    }
    let options = usvg::Options {
        resources_dir: None,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(text, &options).ok()?;
    let size = tree.size();
    let scale = side as f32 / size.width().max(size.height());
    let (w, h) = (
        (size.width() * scale).round().max(1.0) as u32,
        (size.height() * scale).round().max(1.0) as u32,
    );
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
        .encode_png()
        .ok()
        .filter(|p| p.len() <= MAX_IMAGE_BYTES)
}

/// The size of a PNG, GIF or JPEG from its header; `None` for anything else.
pub(crate) fn raster_size(b: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| Some(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]) as u32);
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        let be32 = |at: usize| Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?));
        return Some((be32(16)?, be32(20)?));
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        let le16 = |at: usize| Some(u16::from_le_bytes([*b.get(at)?, *b.get(at + 1)?]) as u32);
        return Some((le16(6)?, le16(8)?));
    }
    if b.starts_with(&[0xff, 0xd8]) {
        let mut at = 2;
        while at + 9 < b.len() {
            if b[at] != 0xff {
                return None;
            }
            let marker = b[at + 1];
            let len = be16(at + 2)? as usize;
            if (0xc0..=0xcf).contains(&marker) && ![0xc4, 0xc8, 0xcc].contains(&marker) {
                return Some((be16(at + 7)?, be16(at + 5)?));
            }
            at += 2 + len;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend([8, 6, 0, 0, 0]);
        b
    }

    #[test]
    fn only_company_domains() {
        assert_eq!(company_domain("lina@acme.io").as_deref(), Some("acme.io"));
        assert_eq!(
            company_domain("Lina@Mail.Acme.CO.uk").as_deref(),
            Some("acme.co.uk")
        );
        assert_eq!(
            company_domain("sam@eu.acme.com").as_deref(),
            Some("acme.com")
        );
        // A mail provider is no company of the person's, but its website has a logo.
        assert_eq!(site_domain("www.yahoo.com").as_deref(), Some("yahoo.com"));
        assert_eq!(site_domain("getnick.ai").as_deref(), Some("getnick.ai"));
        assert_eq!(site_domain("acme.test"), None);
        for shared in [
            "sam@gmail.com",
            "sam@outlook.com",
            "sam@proton.me",
            "sam@icloud.com",
            "sam@example.com",
            "sam@acme.test",
            "sam@localhost",
            "no address",
            "sam@-bad-.com",
            "sam@acme.com/x",
            "sam@co.uk",
        ] {
            assert_eq!(company_domain(shared), None, "{shared}");
        }
    }

    #[test]
    fn reads_the_name_and_the_icons_best_first() {
        let page = r#"<html><head><title>Home | Acme</title>
            <meta property="og:site_name" content="Acme &amp; Co">
            <link rel="icon" href="/favicon.ico">
            <link rel="icon" type="image/png" sizes="32x32" href="/f32.png">
            <link rel="icon" type="image/png" sizes="192x192" href="/f192.png">
            <link rel="icon" type="image/svg+xml" href="/logo.svg">
            <link rel="apple-touch-icon" sizes="180x180" href="/touch.png">
            </head><body>Hi</body></html>"#;
        let p = read_page(page, "acme.com");
        assert_eq!(p.company.as_deref(), Some("Acme & Co"));
        assert_eq!(p.icons, ["/touch.png", "/f192.png", "/logo.svg"]);
    }

    #[test]
    fn a_title_names_the_company_only_when_it_matches_the_domain() {
        assert_eq!(
            from_title("Acme — Tools for teams", "acme.com").as_deref(),
            Some("Acme")
        );
        assert_eq!(from_title("Welcome to our website", "acme.com"), None);
        assert_eq!(
            from_title("Home \\ Acme", "acme.com").as_deref(),
            Some("Acme")
        );
        assert_eq!(
            from_title("Linear: Plan and build products", "linear.app").as_deref(),
            Some("Linear")
        );
        assert_eq!(
            read_page("<title>Sign in</title>", "acme.com").company,
            None
        );
        // A sentence is no name.
        assert_eq!(
            plain_name("The best tools for every modern team on earth"),
            None
        );
    }

    #[test]
    fn only_large_raster_or_svg_icons() {
        assert!(usable(png(180, 180)).is_some());
        assert!(usable(png(32, 32)).is_none(), "a favicon");
        assert!(usable(png(4000, 4000)).is_none(), "the host refuses it");
        assert!(usable(b"<html>not an image</html>".to_vec()).is_none());
        assert!(usable(b"\0\0\x01\0 an ico".to_vec()).is_none());
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24" fill="#4f46e5"/></svg>"##;
        let drawn = usable(svg.to_vec()).expect("an SVG is drawn");
        // An image inside an SVG reads nothing: not a file, not a data address.
        let reads = br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 24 24"><image width="24" height="24" xlink:href="/etc/hostname"/><image width="24" height="24" href="file:///etc/passwd"/></svg>"##;
        let png = draw_svg(std::str::from_utf8(reads).unwrap(), 64).expect("drawn empty");
        let pixmap = tiny_skia::Pixmap::decode_png(&png).unwrap();
        assert!(
            pixmap.pixels().iter().all(|p| p.alpha() == 0),
            "nothing came from outside"
        );
        assert_eq!(raster_size(&drawn), Some((SVG_PX, SVG_PX)));
    }

    #[test]
    fn untrusted_pages_never_panic() {
        for page in [
            "",
            "<",
            "<link rel=icon sizes=x href=>",
            "<meta property=og:site_name>",
            "<title>",
            "\u{0}\u{ffff}<link rel=\"apple-touch-icon\" href=\"%%\">",
        ] {
            let _ = read_page(page, "acme.com");
        }
        for bytes in [
            vec![0xff, 0xd8],
            vec![0xff, 0xd8, 0xff, 0xc0, 0, 2],
            b"GIF89a".to_vec(),
            b"\x89PNG\r\n\x1a\n".to_vec(),
        ] {
            let _ = usable(bytes);
        }
    }

    #[tokio::test]
    async fn looks_at_the_home_page_and_its_touch_icon() {
        let server = MockServer::start().await;
        let page = r#"<title>Acme | Home</title><link rel="apple-touch-icon" href="/touch.png">"#;
        Mock::given(method("GET"))
            .and(path("/"))
            .respond_with(ResponseTemplate::new(200).set_body_string(page))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/touch.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png(180, 180)))
            .mount(&server)
            .await;
        let http = client("127.0.0.1", false).unwrap();
        let site = look_at(&http, "acme.com", &[format!("{}/", server.uri())]).await;
        assert_eq!(site.company.as_deref(), Some("Acme"));
        assert_eq!(site.logo, Some(png(180, 180)));
    }

    #[tokio::test]
    async fn a_small_icon_tries_the_usual_touch_icon_then_gives_no_logo() {
        let server = MockServer::start().await;
        let page = r#"<link rel="apple-touch-icon" href="/small.png">"#;
        Mock::given(method("GET"))
            .and(path("/"))
            .respond_with(ResponseTemplate::new(200).set_body_string(page))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/small.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png(16, 16)))
            .mount(&server)
            .await;
        let http = client("127.0.0.1", false).unwrap();
        let site = look_at(&http, "acme.com", &[format!("{}/", server.uri())]).await;
        assert_eq!(site, Site::default());
    }

    #[tokio::test]
    async fn a_site_that_fails_gives_nothing() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;
        let http = client("127.0.0.1", false).unwrap();
        let site = look_at(
            &http,
            "acme.com",
            &[format!("{}/", server.uri()), "not a url".into()],
        )
        .await;
        assert_eq!(site, Site::default());
    }
}
