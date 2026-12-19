//! Sender photos for the mail list and reader. Reuse one resolver in both views.
//! A missing photo leaves the caller's initials in place. Construct the resolver on a
//! blocking worker and share it across views. Its cache directory must belong to the
//! current user. Pass a stable account identity and the sender address shown in the UI.
//!
//! ```no_run
//! # use std::{io, path::Path, sync::Arc};
//! # use hyperbox_avatars::{DesktopContacts, Policy, Resolver};
//! # async fn example(private_cache: &Path) -> io::Result<()> {
//! let resolver = Resolver::new(private_cache, Arc::new(DesktopContacts), None)?;
//! let photo = resolver.resolve("work", "sender@example.com", Policy::default()).await?;
//! // A hit contains a PNG thumbnail. None leaves the sender's initials visible.
//! # Ok(())
//! # }
//! ```
mod cache;
mod contacts;
pub use contacts::{BookAddress, DesktopContacts};
mod providers;

use cache::{Cache, now};
use image::{ImageFormat, ImageReader, Limits};
use providers::Provider;
use sha2::{Digest, Sha256};
use std::{
    io::{self, Cursor},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
};
use tokio::sync::{Mutex, Semaphore};

const THUMB_SIZE: u32 = 96;
const MAX_BYTES: usize = 1024 * 1024;

/// A local address book. Return bytes only for a contact with this exact address.
/// The resolver calls this on its blocking pool, including in offline mode.
pub trait ContactPhotos: Send + Sync {
    fn photo(&self, account: &str, email: &str) -> io::Result<Option<Vec<u8>>>;
}

impl ContactPhotos for () {
    fn photo(&self, _: &str, _: &str) -> io::Result<Option<Vec<u8>>> {
        Ok(None)
    }
}

/// Both external sources require opt-in, even to show a previously cached image.
#[derive(Clone, Copy, Debug, Default)]
pub struct Policy {
    pub logos: bool,
    pub gravatar: bool,
    pub offline: bool,
}

pub struct Resolver {
    cache: Cache,
    contacts: Arc<dyn ContactPhotos>,
    client: reqwest::Client,
    logo: Provider,
    logo_token: Option<String>,
    bimi: Provider,
    gravatar: Provider,
    apple_touch_icon: Provider,
    favicon: Provider,
    dicebear: Provider,
    // Fixed-size lock stripes coalesce requests without retaining sender identities.
    locks: [Mutex<()>; 32],
    workers: Arc<Semaphore>,
    contacts_retry_at: Arc<AtomicI64>,
}

#[derive(Clone, Copy)]
enum Source<'a> {
    Contact { account: &'a str, email: &'a str },
    Logo(&'a str),
    Bimi(&'a str),
    Gravatar(&'a str),
    AppleTouchIcon(&'a str),
    Favicon(&'a str),
    Dicebear(&'a str),
}

impl Source<'_> {
    fn cache_key(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        match self {
            Self::Contact { account, email } => {
                hash.update(b"contact");
                hash.update((account.len() as u64).to_be_bytes());
                hash.update(account);
                hash.update(email);
            }
            Self::Logo(domain) => {
                hash.update(b"logo");
                hash.update(domain);
            }
            Self::Bimi(apex) => {
                hash.update(b"bimi");
                hash.update(apex);
            }
            Self::Gravatar(digest) => {
                hash.update(b"gravatar");
                hash.update(digest);
            }
            Self::AppleTouchIcon(apex) => {
                hash.update(b"apple-touch-icon");
                hash.update(apex);
            }
            Self::Favicon(apex) => {
                hash.update(b"favicon");
                hash.update(apex);
            }
            Self::Dicebear(digest) => {
                hash.update(b"dicebear");
                hash.update(digest);
            }
        }
        hash.finalize().into()
    }
}

impl Resolver {
    /// Open a dedicated private cache directory. Construct off the GUI thread.
    pub fn new(
        cache_dir: &Path,
        contacts: Arc<dyn ContactPhotos>,
        logo_dev_token: Option<String>,
    ) -> io::Result<Self> {
        Ok(Self {
            cache: Cache::open(cache_dir)?,
            contacts,
            client: providers::client()?,
            logo: Provider::new("https://img.logo.dev"),
            logo_token: logo_dev_token.filter(|s| !s.trim().is_empty()),
            bimi: Provider::new("https://dns.google/resolve"),
            gravatar: Provider::new("https://gravatar.com/avatar"),
            apple_touch_icon: Provider::new("https://"),
            favicon: Provider::new("https://t1.gstatic.com/faviconV2"),
            dicebear: Provider::new("https://api.dicebear.com/9.x/notionists-neutral/png"),
            locks: std::array::from_fn(|_| Mutex::new(())),
            workers: Arc::new(Semaphore::new(4)),
            contacts_retry_at: Arc::new(AtomicI64::new(0)),
        })
    }

    /// Return a normalized PNG thumbnail. Offline requests can use expired remote images.
    /// Remote failures leave initials visible and do not create a durable miss.
    pub async fn resolve(
        &self,
        account: &str,
        email: &str,
        policy: Policy,
    ) -> io::Result<Option<Vec<u8>>> {
        let email = email.trim();
        if email.len() > 254 || email.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Ok(None);
        }
        let Some((local, domain)) = email.split_once('@') else {
            return Ok(None);
        };
        if local.is_empty() || domain.is_empty() || domain.contains('@') {
            return Ok(None);
        }
        let contact = Source::Contact { account, email };
        if let Some(photo) = self.lookup(contact, false).await? {
            return Ok(Some(photo));
        }
        let domain = domain.to_ascii_lowercase();
        let is_company = policy.logos && company_domain(&domain);
        let apex = apex_domain(&domain);
        if is_company {
            let cache_only = policy.offline || self.logo_token.is_none();
            if let Some(photo) = self.lookup(Source::Logo(&domain), cache_only).await? {
                return Ok(Some(photo));
            }
            if self.bimi.enabled() {
                if let Some(photo) = self.lookup(Source::Bimi(apex), policy.offline).await? {
                    return Ok(Some(photo));
                }
            }
        }
        let digest = if policy.gravatar {
            Some(hex::encode(Sha256::digest(email.to_lowercase())))
        } else {
            None
        };
        if let Some(digest) = &digest {
            if let Some(photo) = self
                .lookup(Source::Gravatar(digest), policy.offline)
                .await?
            {
                return Ok(Some(photo));
            }
        }
        if is_company {
            if self.apple_touch_icon.enabled() {
                if let Some(photo) = self
                    .lookup(Source::AppleTouchIcon(apex), policy.offline)
                    .await?
                {
                    return Ok(Some(photo));
                }
            }
            if self.favicon.enabled() {
                if let Some(photo) = self.lookup(Source::Favicon(apex), policy.offline).await? {
                    return Ok(Some(photo));
                }
            }
        }
        if let Some(digest) = &digest {
            if self.dicebear.enabled() {
                if let Some(photo) = self
                    .lookup(Source::Dicebear(digest), policy.offline)
                    .await?
                {
                    return Ok(Some(photo));
                }
            }
        }
        Ok(None)
    }

    async fn lookup(&self, source: Source<'_>, cache_only: bool) -> io::Result<Option<Vec<u8>>> {
        let key = source.cache_key();
        let _lock = self.locks[key[0] as usize % self.locks.len()].lock().await;
        let cached = self.cache.get(key).await?;
        if cache_only || cached.as_ref().is_some_and(|e| e.expires > now()) {
            return Ok(cached.and_then(|e| e.image));
        }

        if matches!(source, Source::Contact { .. })
            && self.contacts_retry_at.load(Ordering::Relaxed) > now()
        {
            return Ok(cached.and_then(|e| e.image));
        }
        let permit = self
            .workers
            .clone()
            .acquire_owned()
            .await
            .expect("resolver owns the semaphore");
        let image = match source {
            Source::Contact { account, email } => {
                let contacts = self.contacts.clone();
                let retry_at = self.contacts_retry_at.clone();
                let (account, email) = (account.to_owned(), email.to_owned());
                tokio::task::spawn_blocking(move || {
                    // A recycled row can cancel its future while the native call continues.
                    let _permit = permit;
                    if retry_at.load(Ordering::Relaxed) > now() {
                        return Err(io::Error::other("address book temporarily unavailable"));
                    }
                    let bytes = contacts.photo(&account, &email).inspect_err(|_| {
                        retry_at.fetch_max(now() + 60, Ordering::Relaxed);
                    })?;
                    Ok(bytes.and_then(|bytes| thumbnail(&bytes)))
                })
                .await?
            }
            Source::Logo(domain) => {
                self.logo
                    .photo(&self.client, domain, self.logo_token.as_deref(), permit)
                    .await
            }
            Source::Bimi(apex) => self.bimi.bimi_photo(&self.client, apex, permit).await,
            Source::Gravatar(digest) => {
                self.gravatar
                    .photo(&self.client, digest, None, permit)
                    .await
            }
            Source::AppleTouchIcon(apex) => {
                self.apple_touch_icon
                    .apple_touch_icon(&self.client, apex, permit)
                    .await
            }
            Source::Favicon(apex) => self.favicon.favicon(&self.client, apex, permit).await,
            Source::Dicebear(digest) => self.dicebear.dicebear(&self.client, digest, permit).await,
        };
        let Ok(image) = image else {
            return Ok(cached.and_then(|e| e.image));
        };
        let ttl = match (source, &image) {
            (Source::Contact { .. }, None) => 300,
            (Source::Contact { .. }, Some(_)) => 3600,
            (_, None) => 12 * 3600,
            (
                Source::Logo(_) | Source::Bimi(_) | Source::AppleTouchIcon(_) | Source::Favicon(_),
                Some(_),
            ) => 24 * 3600,
            (Source::Gravatar(_) | Source::Dicebear(_), Some(_)) => 7 * 24 * 3600,
        };
        self.cache.put(key, image.clone(), ttl).await?;
        Ok(image)
    }
}

fn thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    ) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let thumb = image.thumbnail(THUMB_SIZE, THUMB_SIZE).to_rgba8();
    let mut output = Cursor::new(Vec::new());
    thumb.write_to(&mut output, ImageFormat::Png).ok()?;
    Some(output.into_inner())
}

pub(crate) fn bimi_thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    if looks_like_svg(bytes) {
        return svg_thumbnail(bytes);
    }
    thumbnail(bytes)
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = std::str::from_utf8(&bytes[..bytes.len().min(512)]).unwrap_or("");
    let trimmed = head.trim_start();
    trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
}

fn svg_thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(bytes, &options).ok()?;
    let size = tree.size();
    if size.width() <= 0.0 || size.height() <= 0.0 {
        return None;
    }
    let mut pixmap = resvg::tiny_skia::Pixmap::new(THUMB_SIZE, THUMB_SIZE)?;
    let scale = (THUMB_SIZE as f32 / size.width()).min(THUMB_SIZE as f32 / size.height());
    let dx = (THUMB_SIZE as f32 - size.width() * scale) * 0.5;
    let dy = (THUMB_SIZE as f32 - size.height() * scale) * 0.5;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(dx, dy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    pixmap.encode_png().ok()
}

fn apex_domain(domain: &str) -> &str {
    const TWO_PART_TLDS: &[&str] = &[
        "co.uk", "com.au", "co.jp", "co.nz", "com.br", "com.mx", "com.cn", "com.in", "net.au",
        "org.uk", "me.uk", "ac.uk", "co.kr", "com.sg", "com.hk", "com.tw", "com.ar", "com.co",
        "com.pe", "com.za", "com.ua", "co.il", "com.tr", "com.pl", "com.eg", "com.sa", "com.ae",
        "com.ph", "com.my", "com.vn", "com.th",
    ];
    let parts: Vec<&str> = domain.split('.').collect();
    if parts.len() <= 2 {
        return domain;
    }
    let last_two_len = parts[parts.len() - 2].len() + 1 + parts[parts.len() - 1].len();
    let last_two = &domain[domain.len() - last_two_len..];
    if TWO_PART_TLDS.contains(&last_two) && parts.len() >= 3 {
        let last_three_len = parts[parts.len() - 3].len() + 1 + last_two_len;
        &domain[domain.len() - last_three_len..]
    } else {
        last_two
    }
}

fn company_domain(domain: &str) -> bool {
    let Some((_, tld)) = domain.rsplit_once('.') else {
        return false;
    };
    if domain.len() > 253
        || tld.len() < 2
        || !tld.bytes().any(|c| c.is_ascii_alphabetic())
        || domain.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
    {
        return false;
    }

    // Shared mailbox and relay logos would identify the mail host as the sender.
    const SHARED: &[&str] = &[
        "aol.com",
        "privaterelay.appleid.com",
        "comcast.net",
        "fastmail.com",
        "fastmail.fm",
        "gmail.com",
        "gmx.com",
        "gmx.de",
        "gmx.net",
        "googlemail.com",
        "hey.com",
        "hotmail.co.uk",
        "hotmail.com",
        "icloud.com",
        "live.com",
        "mac.com",
        "mail.com",
        "mail.ru",
        "me.com",
        "mozmail.com",
        "msn.com",
        "outlook.com",
        "pm.me",
        "proton.me",
        "protonmail.ch",
        "protonmail.com",
        "qq.com",
        "rocketmail.com",
        "simplelogin.com",
        "simplelogin.co",
        "slmail.me",
        "tuta.com",
        "tuta.io",
        "tutanota.com",
        "tutanota.de",
        "web.de",
        "yahoo.ca",
        "yahoo.co.in",
        "yahoo.co.jp",
        "yahoo.co.uk",
        "yahoo.com",
        "yahoo.de",
        "yahoo.fr",
        "yandex.com",
        "yandex.ru",
        "ymail.com",
        "zoho.com",
        "internal",
        "invalid",
        "lan",
        "local",
        "localhost",
        "localdomain",
        "onion",
        "test",
        "example",
        "home.arpa",
    ];
    !SHARED.iter().any(|s| {
        domain == *s
            || domain
                .strip_suffix(s)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

#[cfg(test)]
mod tests;
