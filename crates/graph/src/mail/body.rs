//! Bodies and attachments (P-26c): `GET /me/messages/{id}/$value` gives the whole message as
//! MIME (Microsoft: "Get MIME content of a message"), so the engine's parser and reader work
//! as they do for IMAP and Gmail. An attachment is one part of the same MIME, by the part path
//! that the parser gave it (`hyperbox_mime::part`).
//!
//! Microsoft names no size limit for `$value` and no range read; Exchange Online takes
//! messages up to 150 MB. This reads at most [`MAX_MIME`]: the transport stops reading a
//! longer answer, so a large message is never held whole, and it is `Rejected` (the same
//! request gives the same size again).
//!
//! The last message read is kept for [`KEEP`] ([`LastMime`]), so the attachments of one
//! message cost one download, not one each. Only one message is kept: at most [`MAX_MIME`].

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use hyperbox_core::contract;
use hyperbox_net::Lane;

use super::GraphMail;
use crate::api::Request;
use crate::error::{self, Asked, Result};

/// The most bytes of MIME this reads, the same as the largest IMAP literal (`hyperbox-imap`).
pub(crate) const MAX_MIME: usize = 64 << 20;
/// How long the last message read is kept.
const KEEP: Duration = Duration::from_secs(60);

/// The MIME of the last message read, by its id.
#[derive(Default)]
pub(crate) struct LastMime(Mutex<Option<Read>>);

/// A message's MIME and when it was read.
struct Read {
    remote_id: String,
    at: Instant,
    raw: Arc<Vec<u8>>,
}

impl LastMime {
    fn get(&self, remote_id: &str) -> Option<Arc<Vec<u8>>> {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let fresh = last.as_ref().filter(|read| read.at.elapsed() < KEEP);
        match fresh {
            Some(read) if read.remote_id == remote_id => Some(Arc::clone(&read.raw)),
            Some(_) => None,
            None => {
                *last = None;
                None
            }
        }
    }

    /// `raw` is now the last message read; the one before is dropped.
    fn keep(&self, remote_id: &str, raw: Arc<Vec<u8>>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(Read {
            remote_id: remote_id.to_owned(),
            at: Instant::now(),
            raw,
        });
    }
}

impl GraphMail {
    /// The whole message `remote_id` as MIME, read from Graph; it becomes the last message
    /// read.
    pub(crate) async fn mime(&self, remote_id: &str, lane: Lane) -> Result<Vec<u8>> {
        let raw = self.download(remote_id, lane).await?;
        self.last_mime.keep(remote_id, Arc::new(raw.clone()));
        Ok(raw)
    }

    /// `GET $value`. `NotFound` only when Graph has no such message.
    async fn download(&self, remote_id: &str, lane: Lane) -> Result<Vec<u8>> {
        let url = self.api.url(&["me", "messages", remote_id, "$value"]);
        let request = Request {
            max: MAX_MIME,
            lane,
            ..Request::get(url, Asked::Item)
        };
        let answer = self.api.send(&request).await?;
        if answer.too_large {
            return Err(error::rejected(
                "this message is larger than 64 MB, the most this app reads",
            ));
        }
        if answer.is_success() {
            return Ok(answer.body);
        }
        if error::is_item_not_found(answer.status, &answer.body) {
            return Err(contract::Error::NotFound("the message is gone".into()));
        }
        // Another 404 (a mailbox off REST, a passing fault) does not say the message is gone.
        if answer.status == reqwest::StatusCode::NOT_FOUND {
            return Err(error::message_missing());
        }
        Err(self.api.failure(&answer, Asked::Item).await)
    }

    /// The decoded bytes of the part at `part` (an IMAP part path) of `remote_id`, from the
    /// last message read when it is this one.
    pub(crate) async fn part(&self, remote_id: &str, part: &str, lane: Lane) -> Result<Vec<u8>> {
        let raw = match self.last_mime.get(remote_id) {
            Some(raw) => raw,
            None => {
                let raw = Arc::new(self.download(remote_id, lane).await?);
                self.last_mime.keep(remote_id, Arc::clone(&raw));
                raw
            }
        };
        hyperbox_mime::part(&raw, part)
            .ok_or_else(|| contract::Error::NotFound(format!("the message has no part {part}")))
    }
}
