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
const MAX_ACCOUNT_IMAGE_BYTES: usize = 10 * 1024 * 1024;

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

/// A DiceBear style that Hyperbox offers for a sender with no photo. All of them are CC0
/// (dicebear.com/licenses), so a drawn face needs no credit beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceStyle {
    Notionists,
    Lorelei,
    OpenPeeps,
    Thumbs,
    PixelArt,
    Shapes,
    Glass,
}

impl FaceStyle {
    pub const ALL: [Self; 7] = [
        Self::Notionists,
        Self::Lorelei,
        Self::OpenPeeps,
        Self::Thumbs,
        Self::PixelArt,
        Self::Shapes,
        Self::Glass,
    ];

    /// The style's name in DiceBear's API, which the settings store too.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Notionists => "notionists-neutral",
            Self::Lorelei => "lorelei-neutral",
            Self::OpenPeeps => "open-peeps",
            Self::Thumbs => "thumbs",
            Self::PixelArt => "pixel-art-neutral",
            Self::Shapes => "shapes",
            Self::Glass => "glass",
        }
    }

    /// None for "initials" and for any text that is not a style, so no other text gets into a URL.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.as_str() == text)
    }

    /// The ground for a style that DiceBear draws on white or on nothing: a light gray, so the
    /// circle shows on a white list too.
    fn background(self) -> Option<&'static str> {
        matches!(self, Self::Notionists | Self::Lorelei | Self::OpenPeeps).then_some("e4e4e9")
    }
}

/// Each external source requires opt-in, even to show a previously cached image.
#[derive(Clone, Copy, Debug, Default)]
pub struct Policy {
    pub logos: bool,
    pub gravatar: bool,
    /// The drawn face for a sender with no photo; None leaves the initials.
    pub faces: Option<FaceStyle>,
    pub offline: bool,
}

pub struct Resolver {
    cache: Cache,
    contacts: Arc<dyn ContactPhotos>,
    client: reqwest::Client,
    logo: Provider,
    logo_token: Option<String>,
    gravatar: Provider,
    // None turns a source off.
    favicon: Option<Provider>,
    dicebear: Option<Provider>,
    // Seeds DiceBear, so its hash differs from the one Gravatar gets.
    salt: [u8; 32],
    // Fixed-size lock stripes coalesce requests without retaining sender identities.
    locks: [Mutex<()>; 32],
    workers: Arc<Semaphore>,
    contacts_retry_at: Arc<AtomicI64>,
}

#[derive(Clone, Copy)]
enum Source<'a> {
    Contact { account: &'a str, email: &'a str },
    Logo(&'a str),
    Gravatar(&'a str),
    Favicon(&'a str),
    Dicebear { style: FaceStyle, seed: &'a str },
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
            Self::Gravatar(digest) => {
                hash.update(b"gravatar");
                hash.update(digest);
            }
            Self::Favicon(apex) => {
                hash.update(b"favicon");
                hash.update(apex);
            }
            Self::Dicebear { style, seed } => {
                hash.update(b"dicebear");
                hash.update(style.as_str());
                hash.update(seed);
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
        let cache = Cache::open(cache_dir)?;
        Ok(Self {
            salt: cache.salt()?,
            cache,
            contacts,
            client: providers::client()?,
            logo: Provider::new("https://img.logo.dev"),
            logo_token: logo_dev_token.filter(|s| !s.trim().is_empty()),
            gravatar: Provider::new("https://gravatar.com/avatar"),
            favicon: Some(Provider::new("https://t1.gstatic.com/faviconV2")),
            dicebear: Some(Provider::new("https://api.dicebear.com/9.x")),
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
        if is_company {
            let cache_only = policy.offline || self.logo_token.is_none();
            if let Some(photo) = self.lookup(Source::Logo(&domain), cache_only).await? {
                return Ok(Some(photo));
            }
        }
        if policy.gravatar {
            let digest = hex::encode(Sha256::digest(email.to_lowercase()));
            if let Some(photo) = self
                .lookup(Source::Gravatar(&digest), policy.offline)
                .await?
            {
                return Ok(Some(photo));
            }
        }
        // A suffix that anyone can register under (github.io) is never a company's site.
        let site = psl::domain_str(&domain).filter(|_| is_company && self.favicon.is_some());
        if let Some(site) = site
            && let Some(photo) = self.lookup(Source::Favicon(site), policy.offline).await?
        {
            return Ok(Some(photo));
        }
        if let Some(style) = policy.faces.filter(|_| self.dicebear.is_some()) {
            let mut seed = Sha256::new();
            seed.update(self.salt);
            seed.update(email.to_lowercase());
            let seed = hex::encode(seed.finalize());
            let face = Source::Dicebear { style, seed: &seed };
            if let Some(photo) = self.lookup(face, policy.offline).await? {
                return Ok(Some(photo));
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
            Source::Gravatar(digest) => {
                self.gravatar
                    .photo(&self.client, digest, None, permit)
                    .await
            }
            Source::Favicon(site) => match &self.favicon {
                Some(favicon) => favicon.favicon(&self.client, site, permit).await,
                None => Ok(None),
            },
            Source::Dicebear { style, seed } => match &self.dicebear {
                Some(dicebear) => dicebear.dicebear(&self.client, style, seed, permit).await,
                None => Ok(None),
            },
        };
        let Ok(image) = image else {
            return Ok(cached.and_then(|e| e.image));
        };
        let ttl = match (source, &image) {
            (Source::Contact { .. }, None) => 300,
            (Source::Contact { .. }, Some(_)) => 3600,
            (_, None) => 12 * 3600,
            (Source::Logo(_) | Source::Favicon(_), Some(_)) => 24 * 3600,
            (Source::Gravatar(_) | Source::Dicebear { .. }, Some(_)) => 7 * 24 * 3600,
        };
        self.cache.put(key, image.clone(), ttl).await?;
        Ok(image)
    }
}

fn decode_thumbnail(
    bytes: &[u8],
    max_bytes: usize,
    max_dim: u32,
    max_alloc: u64,
    square_crop: bool,
) -> Option<Vec<u8>> {
    if bytes.is_empty() || bytes.len() > max_bytes {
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
    limits.max_image_width = Some(max_dim);
    limits.max_image_height = Some(max_dim);
    limits.max_alloc = Some(max_alloc);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    if image.width() == 0 || image.height() == 0 {
        return None;
    }
    let thumb = if square_crop {
        let side = image.width().min(image.height());
        let x = (image.width() - side) / 2;
        let y = (image.height() - side) / 2;
        image
            .crop_imm(x, y, side, side)
            .resize_exact(
                THUMB_SIZE,
                THUMB_SIZE,
                image::imageops::FilterType::Lanczos3,
            )
            .to_rgba8()
    } else {
        image.thumbnail(THUMB_SIZE, THUMB_SIZE).to_rgba8()
    };
    let mut output = Cursor::new(Vec::new());
    thumb.write_to(&mut output, ImageFormat::Png).ok()?;
    Some(output.into_inner())
}

fn thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    decode_thumbnail(bytes, MAX_BYTES, 2048, 32 * 1024 * 1024, false)
}

/// Center-crops and scales a user-chosen or fetched account photo to a 96 px square PNG.
pub fn account_thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    decode_thumbnail(bytes, MAX_ACCOUNT_IMAGE_BYTES, 8192, 64 * 1024 * 1024, true)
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
