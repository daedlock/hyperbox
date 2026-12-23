use crate::{MAX_BYTES, THUMB_SIZE};
use reqwest::{Client, StatusCode};
use std::{
    io,
    sync::atomic::{AtomicI64, Ordering},
    time::Duration,
};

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

    /// Downloads a site's favicon from Google's favicon service.
    pub async fn favicon(
        &self,
        client: &Client,
        site: &str,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> io::Result<Option<Vec<u8>>> {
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
                ("url", &format!("https://{site}")),
                ("size", "128"),
            ])
            .send()
            .await
            .map_err(|_| {
                self.retry_at.fetch_max(now + 30, Ordering::Relaxed);
                unavailable()
            })?;
        // Google answers a site with no icon with its default globe, which names no source.
        if !response
            .headers()
            .contains_key(reqwest::header::CONTENT_LOCATION)
            && response.status() == StatusCode::OK
        {
            return Ok(None);
        }
        let Some(bytes) = self.read_response(response, now).await? else {
            return Ok(None);
        };
        decode_on_pool(bytes, permit).await
    }

    /// Downloads a DiceBear face drawn from a salted hash of the sender address.
    pub async fn dicebear(
        &self,
        client: &Client,
        style: crate::FaceStyle,
        seed: &str,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> io::Result<Option<Vec<u8>>> {
        let now = crate::cache::now();
        let unavailable = || io::Error::other("avatar source temporarily unavailable");
        if self.retry_at.load(Ordering::Relaxed) > now {
            return Err(unavailable());
        }
        let size = THUMB_SIZE.to_string();
        let response = client
            .get(format!("{}/{}/png", self.base, style.as_str()))
            .query(&[("seed", seed), ("size", size.as_str())])
            .query(
                &style
                    .background()
                    .map(|color| ("backgroundColor", color))
                    .as_slice(),
            )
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

pub(super) fn client() -> io::Result<Client> {
    Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| io::Error::other("could not start avatar HTTP client"))
}
