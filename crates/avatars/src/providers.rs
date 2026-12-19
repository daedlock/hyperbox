use crate::{MAX_BYTES, THUMB_SIZE};
use reqwest::{Client, StatusCode};
use serde_json::Value;
use std::{
    io,
    sync::atomic::{AtomicI64, Ordering},
    time::Duration,
};
use url::Url;

pub(super) struct Provider {
    base: String,
    retry_at: AtomicI64,
}

impl Provider {
    pub fn new(base: &str) -> Self {
        Self {
            base: base.into(),
            retry_at: AtomicI64::new(0),
        }
    }

    pub fn enabled(&self) -> bool {
        !self.base.is_empty()
    }

    pub async fn photo(
        &self,
        client: &Client,
        id: &str,
        token: Option<&str>,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> io::Result<Option<Vec<u8>>> {
        let Some(bytes) = self.download(client, id, token).await? else {
            return Ok(None);
        };
        decode_on_pool(bytes, permit).await
    }

    async fn download(
        &self,
        client: &Client,
        id: &str,
        token: Option<&str>,
    ) -> io::Result<Option<Vec<u8>>> {
        if !self.enabled() {
            return Ok(None);
        }
        let now = crate::cache::now();
        let unavailable = || io::Error::other("avatar source temporarily unavailable");
        if self.retry_at.load(Ordering::Relaxed) > now {
            return Err(unavailable());
        }
        // The hosts are fixed. id is a validated DNS name or a hex digest.
        let request = client.get(format!("{}/{id}", self.base));
        let size = THUMB_SIZE.to_string();
        let request = match token {
            Some(token) => request.query(&[
                ("token", token),
                ("size", &size),
                ("format", "png"),
                ("fallback", "404"),
            ]),
            None => request.query(&[("s", size.as_str()), ("r", "g"), ("d", "404")]),
        };
        let response = request.send().await.map_err(|_| {
            self.retry_at.fetch_max(now + 30, Ordering::Relaxed);
            unavailable()
        })?;
        self.read_response(response, now).await
    }

    /// Resolves `default._bimi.<apex>` TXT record via DNS-over-HTTPS and downloads the `l=` logo.
    pub async fn bimi_photo(
        &self,
        client: &Client,
        apex: &str,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> io::Result<Option<Vec<u8>>> {
        if !self.enabled() {
            return Ok(None);
        }
        let now = crate::cache::now();
        let unavailable = || io::Error::other("avatar source temporarily unavailable");
        if self.retry_at.load(Ordering::Relaxed) > now {
            return Err(unavailable());
        }
        let response = client
            .get(&self.base)
            .query(&[
                ("name", format!("default._bimi.{apex}")),
                ("type", "TXT".into()),
            ])
            .send()
            .await
            .map_err(|_| {
                self.retry_at.fetch_max(now + 30, Ordering::Relaxed);
                unavailable()
            })?;
        let Some(json_bytes) = self.read_response(response, now).await? else {
            return Ok(None);
        };
        let Some(logo_url) = parse_bimi_logo_url(&json_bytes) else {
            return Ok(None);
        };
        let Some(img_bytes) = download_url(client, logo_url).await? else {
            return Ok(None);
        };
        Ok(tokio::task::spawn_blocking(move || {
            let _permit = permit;
            crate::bimi_thumbnail(&img_bytes)
        })
        .await?)
    }

    /// Downloads `https://<apex>/apple-touch-icon.png` (or `<base>/<apex>/apple-touch-icon.png` in tests).
    pub async fn apple_touch_icon(
        &self,
        client: &Client,
        apex: &str,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> io::Result<Option<Vec<u8>>> {
        if !self.enabled() {
            return Ok(None);
        }
        let url_str = if self.base == "https://" {
            format!("https://{apex}/apple-touch-icon.png")
        } else {
            format!("{}/{apex}/apple-touch-icon.png", self.base)
        };
        let Ok(url) = Url::parse(&url_str) else {
            return Ok(None);
        };
        let Some(bytes) = download_url(client, url).await? else {
            return Ok(None);
        };
        decode_on_pool(bytes, permit).await
    }

    /// Downloads a domain favicon from Google's favicon service.
    pub async fn favicon(
        &self,
        client: &Client,
        apex: &str,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> io::Result<Option<Vec<u8>>> {
        if !self.enabled() {
            return Ok(None);
        }
        let now = crate::cache::now();
        let unavailable = || io::Error::other("avatar source temporarily unavailable");
        if self.retry_at.load(Ordering::Relaxed) > now {
            return Err(unavailable());
        }
        let response = client
            .get(&self.base)
            .query(&[
                ("client", "SOCIAL"),
                ("type", "FAVICON"),
                ("fallback_opts", "TYPE,SIZE,URL"),
                ("url", &format!("https://{apex}")),
                ("size", "128"),
            ])
            .send()
            .await
            .map_err(|_| {
                self.retry_at.fetch_max(now + 30, Ordering::Relaxed);
                unavailable()
            })?;
        let Some(bytes) = self.read_response(response, now).await? else {
            return Ok(None);
        };
        decode_on_pool(bytes, permit).await
    }

    /// Downloads a deterministic DiceBear avatar seeded by the hashed sender address.
    pub async fn dicebear(
        &self,
        client: &Client,
        seed: &str,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> io::Result<Option<Vec<u8>>> {
        if !self.enabled() {
            return Ok(None);
        }
        let now = crate::cache::now();
        let unavailable = || io::Error::other("avatar source temporarily unavailable");
        if self.retry_at.load(Ordering::Relaxed) > now {
            return Err(unavailable());
        }
        let size = THUMB_SIZE.to_string();
        let response = client
            .get(&self.base)
            .query(&[("seed", seed), ("size", size.as_str())])
            .send()
            .await
            .map_err(|_| {
                self.retry_at.fetch_max(now + 30, Ordering::Relaxed);
                unavailable()
            })?;
        let Some(bytes) = self.read_response(response, now).await? else {
            return Ok(None);
        };
        decode_on_pool(bytes, permit).await
    }

    async fn read_response(
        &self,
        mut response: reqwest::Response,
        now: i64,
    ) -> io::Result<Option<Vec<u8>>> {
        let unavailable = || io::Error::other("avatar source temporarily unavailable");
        match response.status() {
            StatusCode::OK => {}
            StatusCode::NOT_FOUND => return Ok(None),
            status => {
                let delay = if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
                    3600
                } else {
                    60
                };
                let delay = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|s| s.to_str().ok())
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(delay)
                    .clamp(delay, 86_400);
                self.retry_at.fetch_max(now + delay, Ordering::Relaxed);
                return Err(unavailable());
            }
        }
        read_bounded(&mut response).await
    }
}

async fn download_url(client: &Client, url: Url) -> io::Result<Option<Vec<u8>>> {
    let Ok(mut response) = client.get(url).send().await else {
        return Ok(None);
    };
    if response.status() != StatusCode::OK {
        return Ok(None);
    }
    read_bounded(&mut response).await
}

async fn read_bounded(response: &mut reqwest::Response) -> io::Result<Option<Vec<u8>>> {
    let unavailable = || io::Error::other("avatar source temporarily unavailable");
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return Ok(None);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if chunk.len() > MAX_BYTES - body.len() {
            return Ok(None);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Some(body))
}

async fn decode_on_pool(
    bytes: Vec<u8>,
    permit: tokio::sync::OwnedSemaphorePermit,
) -> io::Result<Option<Vec<u8>>> {
    Ok(tokio::task::spawn_blocking(move || {
        let _permit = permit;
        crate::thumbnail(&bytes)
    })
    .await?)
}

pub(super) fn parse_bimi_logo_url(json_bytes: &[u8]) -> Option<Url> {
    let value: Value = serde_json::from_slice(json_bytes).ok()?;
    let answers = value.get("Answer")?.as_array()?;
    for answer in answers {
        let Some(data) = answer.get("data").and_then(Value::as_str) else {
            continue;
        };
        let cleaned = data.trim().trim_matches('"');
        for part in cleaned.split(';') {
            let part = part.trim();
            let Some(raw_url) = part.strip_prefix("l=") else {
                continue;
            };
            let raw_url = raw_url.trim();
            if raw_url.is_empty() {
                continue;
            }
            let Ok(url) = Url::parse(raw_url) else {
                continue;
            };
            if matches!(url.scheme(), "https" | "http") {
                return Some(url);
            }
        }
    }
    None
}

pub(super) fn client() -> io::Result<Client> {
    Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| io::Error::other("could not start avatar HTTP client"))
}
