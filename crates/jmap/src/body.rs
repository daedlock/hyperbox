//! Bodies and attachments: an Email's `blobId` is its raw RFC 5322 message (RFC 8621 §4.1.1),
//! read through the session's `downloadUrl` (RFC 8620 §6.2). So the engine's parser and reader
//! work as they do for IMAP. An attachment is one part of the same message, by the part path
//! that the parser gave it (`hyperbox_mime::part`), as for Graph.
//!
//! The read stops past [`MAX_MESSAGE`] bytes, so a large message is never held whole. The last
//! message read is kept for [`KEEP`], so the attachments of one message cost one download.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use hyperbox_core::contract::{Error, Result};
use hyperbox_net::Lane;
use reqwest::Url;
use serde::Deserialize;
use serde_json::json;

use crate::api::{Api, Call};
use crate::error;
use crate::session::is_id;

/// The most bytes of a message this reads, the same as Graph and the largest IMAP literal.
pub(crate) const MAX_MESSAGE: usize = 64 << 20;
/// How long the last message read is kept.
const KEEP: Duration = Duration::from_secs(60);

/// The raw message of the last Email read, by its id.
#[derive(Default)]
pub(crate) struct LastMessage(Mutex<Option<Read>>);

/// An Email's raw message and when it was read.
struct Read {
    id: String,
    at: Instant,
    raw: Arc<Vec<u8>>,
}

impl LastMessage {
    fn get(&self, id: &str) -> Option<Arc<Vec<u8>>> {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match last.as_ref() {
            Some(read) if read.at.elapsed() < KEEP && read.id == id => Some(Arc::clone(&read.raw)),
            Some(read) if read.at.elapsed() >= KEEP => {
                *last = None;
                None
            }
            _ => None,
        }
    }

    fn keep(&self, id: &str, raw: Arc<Vec<u8>>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(Read {
            id: id.to_owned(),
            at: Instant::now(),
            raw,
        });
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Got {
    list: Vec<Blob>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Blob {
    id: String,
    blob_id: String,
}

/// The raw message of the Email `id`; it becomes the last message read. `NotFound` only when
/// the server has no such Email.
pub(crate) async fn message(
    api: &Api,
    last: &LastMessage,
    id: &str,
    lane: Lane,
) -> Result<Vec<u8>> {
    let raw = download(api, id, lane).await?;
    last.keep(id, Arc::new(raw.clone()));
    Ok(raw)
}

/// The decoded bytes of the part at `part` of the Email `id`.
pub(crate) async fn part(
    api: &Api,
    last: &LastMessage,
    id: &str,
    part: &str,
    lane: Lane,
) -> Result<Vec<u8>> {
    let raw = match last.get(id) {
        Some(raw) => raw,
        None => {
            let raw = Arc::new(download(api, id, lane).await?);
            last.keep(id, Arc::clone(&raw));
            raw
        }
    };
    hyperbox_mime::part(&raw, part)
        .ok_or_else(|| Error::NotFound(format!("the message has no part {part}")))
}

async fn download(api: &Api, id: &str, lane: Lane) -> Result<Vec<u8>> {
    if !is_id(id) {
        return Err(gone());
    }
    let session = api.session_in(lane).await?;
    let call = Call {
        name: "Email/get",
        args: json!({ "accountId": session.account, "ids": [id], "properties": ["id", "blobId"] }),
    };
    let got: Got = serde_json::from_value(api.call_in(&[call], lane).await?.remove(0))
        .map_err(|_| error::unreadable())?;
    let blob = match got.list.as_slice() {
        [] => return Err(gone()),
        [blob] if blob.id == id && is_id(&blob.blob_id) => &blob.blob_id,
        _ => return Err(error::unreadable()),
    };
    let url = fill(
        &session.download,
        &[
            ("accountId", &session.account),
            ("blobId", blob),
            ("type", "message/rfc822"),
            ("name", "message.eml"),
        ],
    )?;
    api.download(&url, MAX_MESSAGE, lane).await
}

fn gone() -> Error {
    Error::NotFound("the message is gone".into())
}

/// A URL template (RFC 6570 level 1) with each `{name}` filled, the value percent-encoded
/// (all but the unreserved characters). A template that does not parse after the fill is
/// unreadable; `Api::download` checks the host again.
pub(crate) fn fill(template: &str, values: &[(&str, &str)]) -> Result<Url> {
    let mut out = template.to_owned();
    for (name, value) in values {
        let encoded: String = value
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                    char::from(b).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();
        out = out.replace(&format!("{{{name}}}"), &encoded);
    }
    Url::parse(&out).map_err(|_| error::unreadable())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_values_are_percent_encoded() {
        let url = fill(
            "https://jmap.example.com/download/{accountId}/{blobId}/{name}?accept={type}",
            &[
                ("accountId", "u1"),
                ("blobId", "b/../x?y#z"),
                ("type", "message/rfc822"),
                ("name", "a b.eml"),
            ],
        )
        .unwrap();
        assert_eq!(url.host_str(), Some("jmap.example.com"));
        assert_eq!(
            url.as_str(),
            "https://jmap.example.com/download/u1/b%2F..%2Fx%3Fy%23z/a%20b.eml?accept=message%2Frfc822"
        );
    }
}
