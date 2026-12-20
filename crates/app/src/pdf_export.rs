//! Save as PDF: a thread, or one message, as the reader shows it, on white. Each message is its
//! reader page (`html::message_document`, long quotes open) under a header, its images fetched
//! under the reader's rules, and the file written off the GUI thread (`hyperbox_render::write_pdf`).

use std::future::Future;
use std::path::{Path, PathBuf};

use hyperbox_core::contract::model::{MessageMeta, ThreadId};
use hyperbox_render::Keep;
use serde::Deserialize;

const FILENAME_FALLBACK: &str = "message";
const FILENAME_MAX_LEN: usize = 80;

/// The reader's look with the colors of a white page (`html::head` reads them).
const PRINT_COLORS: &str = "--hb-surface:#fff;--hb-fg:#18181b;--hb-muted:#52525b;\
    --hb-subtle:#71717a;--hb-link:#4338ca;--hb-quote:#d4d4d8;--hb-hover:#f4f4f5;\
    --hb-pressed:#e4e4e7;--hb-scheme:light";

/// What `ThreadReader.savePdf` asks for (JSON from QML).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    /// The thread to save, or the thread of `message`.
    pub thread: i64,
    /// One message of the thread; below 0: the whole thread.
    pub message: i64,
    /// A local `file:` URL.
    pub file: String,
    /// The reader's look (`MessageStack.look`), and its body font.
    pub look: String,
    pub font: String,
    pub size: i32,
    /// The reader's remote image rule: blocked, but allowed for these senders
    /// (`html::images_from`) and these messages ("Show images" once).
    pub block_remote: bool,
    pub allowed: Vec<String>,
    pub once: Vec<i64>,
}

impl Request {
    /// Whether the reader shows the message's remote images (MessageStack's card `images`).
    pub fn remote_images(&self, meta: &MessageMeta) -> bool {
        !self.block_remote
            || self.once.contains(&meta.id.0)
            || self
                .allowed
                .contains(&crate::html::images_from(&meta.from.email))
    }

    fn wants(&self, meta: &MessageMeta) -> bool {
        self.message < 0 || meta.id.0 == self.message
    }
}

/// Why a PDF was not saved: `ThreadReader.pdfSaved` sends its name, QML words it.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// A message's body is not downloaded yet.
    NotDownloaded,
    /// The thread could not be read, or the file not written.
    Failed,
}

impl Failure {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::NotDownloaded => "notDownloaded",
            Self::Failed => "failed",
        }
    }
}

/// One page of the PDF, with the images it asked for.
struct Page {
    html: String,
    remote: bool,
    images: Vec<(String, Vec<u8>)>,
    keep: Keep,
}

/// Saves the PDF the request asks for and gives back the file's URL. `part` gives the bytes of a
/// part of a message (`cid:`).
pub async fn save<P, F>(
    s: &'static crate::service::Service,
    request: Request,
    part: P,
) -> Result<String, Failure>
where
    P: Fn(i64, String) -> F + Clone + Send + 'static,
    F: Future<Output = Option<Vec<u8>>> + Send,
{
    let thread = ThreadId(request.thread);
    let messages = s
        .read(move |store| store.thread(thread))
        .await
        .map_err(|_| Failure::Failed)?;
    let chosen: Vec<_> = messages
        .into_iter()
        .filter(|(meta, _)| request.wants(meta))
        .collect();
    if chosen.is_empty() {
        return Err(Failure::Failed);
    }
    if chosen.iter().any(|(_, body)| body.missing) {
        return Err(Failure::NotDownloaded);
    }
    let look = format!("{};{PRINT_COLORS}", request.look);
    let mut pages = Vec::with_capacity(chosen.len() * 2);
    let mut budget = Budget::new(MAX_FILE_BYTES);
    for (index, (meta, body)) in chosen.iter().enumerate() {
        pages.push(Page {
            html: crate::html::document(&header(meta, index == 0), false, &look, true),
            remote: false,
            images: Vec::new(),
            keep: Keep::WithNext,
        });
        let remote = request.remote_images(meta);
        let html = open_quotes(&crate::html::message_document(body, remote, &look, false));
        let id = meta.id.0;
        let part = part.clone();
        let images = images(&html, remote, move |key| part(id, key), &mut budget).await;
        pages.push(Page {
            html,
            remote,
            images,
            keep: Keep::Alone,
        });
    }
    let path = crate::file_url::local_path(&request.file);
    let (font, size) = (request.font, request.size);
    let written = path.clone();
    tokio::task::spawn_blocking(move || write(&pages, &font, size, &written))
        .await
        .map_err(|_| Failure::Failed)??;
    Ok(url::Url::from_file_path(&path).map_or(request.file, |url| url.to_string()))
}

/// Writes the PDF next to `path` and moves it there when it is whole: a failed write leaves no
/// cut file, and the old file stays.
fn write(pages: &[Page], font: &str, size: i32, path: &Path) -> Result<(), Failure> {
    let parts: Vec<_> = pages
        .iter()
        .map(|page| hyperbox_render::PdfPart {
            html: &page.html,
            remote: page.remote,
            images: &page.images,
            keep: page.keep,
        })
        .collect();
    let partial = partial_path(path).ok_or(Failure::Failed)?;
    let written = hyperbox_render::write_pdf(&parts, font, size, &partial)
        .map_err(|e| log::warn!("the PDF was not written: {e:?}"))
        .and_then(|()| {
            std::fs::rename(&partial, path)
                .map_err(|e| log::warn!("the PDF was not moved in place: {}", e.kind()))
        })
        .map_err(|()| Failure::Failed);
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written
}

fn partial_path(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy();
    Some(path.with_file_name(format!(".{name}.{}.part", std::process::id())))
}

/// The page with its long quotes open (`html::fold_quotes` folds them for the reader).
fn open_quotes(page: &str) -> String {
    page.replace(
        "<details class=\"hb-quote\" id=",
        "<details class=\"hb-quote\" open id=",
    )
}

/// Turns a message subject into a safe `.pdf` filename.
pub fn pdf_filename(subject: &str) -> String {
    let mut cleaned: String = subject
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\n' | '\r' | '\t' => '-',
            _ => c,
        })
        .collect();

    cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        cleaned = FILENAME_FALLBACK.to_string();
    }
    if cleaned.chars().count() > FILENAME_MAX_LEN {
        cleaned = cleaned
            .chars()
            .take(FILENAME_MAX_LEN)
            .collect::<String>()
            .trim()
            .to_string();
        if cleaned.is_empty() {
            cleaned = FILENAME_FALLBACK.to_string();
        }
    }
    format!("{cleaned}.pdf")
}

mod header;
mod images;
use header::header;
use images::{Budget, MAX_FILE_BYTES, images};

#[cfg(test)]
mod tests;
