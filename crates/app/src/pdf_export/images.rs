//! The images of a PDF page: its `cid:` parts from the mail, its remote images through the
//! reader's fetch only when the reader's image rule allows them.

use std::future::Future;

/// The images the page asks for, with their bytes (empty: it did not load).
pub(super) async fn images<P, F>(html: &str, remote: bool, part: P) -> Vec<(String, Vec<u8>)>
where
    P: Fn(String) -> F + Clone + Send + 'static,
    F: Future<Output = Option<Vec<u8>>> + Send,
{
    let page = html.to_owned();
    let keys = tokio::task::spawn_blocking(move || hyperbox_render::pdf_images(&page, remote))
        .await
        .unwrap_or_default();
    fetch(keys, remote, part, web_image).await
}

/// The reader's fetch of a remote image: https and public addresses only.
pub(super) async fn web_image(url: String) -> Option<Vec<u8>> {
    crate::thread_reader::remote_image(&url).await
}

/// The bytes of each image: a part of the mail from `part`, a remote one from `web` only when
/// `remote`.
pub(super) async fn fetch<P, F, W, G>(
    keys: Vec<String>,
    remote: bool,
    part: P,
    web: W,
) -> Vec<(String, Vec<u8>)>
where
    P: Fn(String) -> F + Clone + Send + 'static,
    F: Future<Output = Option<Vec<u8>>> + Send,
    W: Fn(String) -> G + Clone + Send + 'static,
    G: Future<Output = Option<Vec<u8>>> + Send,
{
    let mut set = tokio::task::JoinSet::new();
    for key in keys {
        let (part, web) = (part.clone(), web.clone());
        set.spawn(async move {
            let scheme = key
                .split(':')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let bytes = match scheme.as_str() {
                "cid" => part(key.clone()).await,
                "http" | "https" if remote => web(key.clone()).await,
                _ => None,
            };
            (key, bytes.unwrap_or_default())
        });
    }
    let mut out = Vec::new();
    while let Some(joined) = set.join_next().await {
        if let Ok(image) = joined {
            out.push(image);
        }
    }
    out
}
