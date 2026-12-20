//! The images of a PDF page: its `cid:` parts from the mail, its remote images through the
//! reader's fetch only when the reader's image rule allows them. A long thread or a mail with
//! thousands of images stays bounded: a few fetches at once, a cap per message and per file.

use std::future::Future;
use std::sync::Arc;

/// The most images fetched for one message; the rest draw as not loaded.
pub(super) const MAX_IMAGES: usize = 64;
/// The most image bytes one file keeps.
pub(super) const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;
/// The most fetches that run at once.
pub(super) const MAX_FETCHES: usize = 6;

/// The image bytes a file can still take.
pub(super) struct Budget(usize);

impl Budget {
    pub(super) fn new(bytes: usize) -> Self {
        Self(bytes)
    }

    fn spent(&self) -> bool {
        self.0 == 0
    }

    /// `bytes` when they fit in what is left, else none.
    fn take(&mut self, bytes: Vec<u8>) -> Vec<u8> {
        if bytes.len() > self.0 {
            return Vec::new();
        }
        self.0 -= bytes.len();
        bytes
    }
}

/// Where an image's bytes come from.
#[derive(Clone, Copy)]
enum Source {
    Part,
    Web,
}

fn source(key: &str, remote: bool) -> Option<Source> {
    let scheme = key
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match scheme.as_str() {
        "cid" => Some(Source::Part),
        "http" | "https" if remote => Some(Source::Web),
        _ => None,
    }
}

/// The images the page asks for, with their bytes (empty: it did not load).
pub(super) async fn images<P, F>(
    html: &str,
    remote: bool,
    part: P,
    budget: &mut Budget,
) -> Vec<(String, Vec<u8>)>
where
    P: Fn(String) -> F + Clone + Send + 'static,
    F: Future<Output = Option<Vec<u8>>> + Send,
{
    let page = html.to_owned();
    let keys = tokio::task::spawn_blocking(move || hyperbox_render::pdf_images(&page, remote))
        .await
        .unwrap_or_default();
    fetch(keys, remote, part, web_image, budget).await
}

/// The reader's fetch of a remote image: https and public addresses only.
pub(super) async fn web_image(url: String) -> Option<Vec<u8>> {
    crate::thread_reader::remote_image(&url).await
}

/// The bytes of each image: a part of the mail from `part`, a remote one from `web` only when
/// `remote`. The first [`MAX_IMAGES`] that can load are fetched, [`MAX_FETCHES`] at a time, and
/// kept while `budget` has room; none is fetched once it is spent. Every key comes back.
pub(super) async fn fetch<P, F, W, G>(
    keys: Vec<String>,
    remote: bool,
    part: P,
    web: W,
    budget: &mut Budget,
) -> Vec<(String, Vec<u8>)>
where
    P: Fn(String) -> F + Clone + Send + 'static,
    F: Future<Output = Option<Vec<u8>>> + Send,
    W: Fn(String) -> G + Clone + Send + 'static,
    G: Future<Output = Option<Vec<u8>>> + Send,
{
    let gate = Arc::new(tokio::sync::Semaphore::new(MAX_FETCHES));
    let mut set = tokio::task::JoinSet::new();
    let mut out = Vec::new();
    let limit = if budget.spent() { 0 } else { MAX_IMAGES };
    let mut fetched = 0;
    for key in keys {
        let Some(from) = source(&key, remote).filter(|_| fetched < limit) else {
            out.push((key, Vec::new()));
            continue;
        };
        fetched += 1;
        let (part, web, gate) = (part.clone(), web.clone(), Arc::clone(&gate));
        set.spawn(async move {
            let _permit = gate.acquire_owned().await;
            let bytes = match from {
                Source::Part => part(key.clone()).await,
                Source::Web => web(key.clone()).await,
            };
            (key, bytes.unwrap_or_default())
        });
    }
    while let Some(joined) = set.join_next().await {
        if let Ok((key, bytes)) = joined {
            out.push((key, budget.take(bytes)));
        }
    }
    out
}
