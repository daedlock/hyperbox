//! A message too large for `sendMail` (HB-247): a draft from the person's MIME, its largest
//! attachments added one by one, then `send`.
//!
//! - The draft is in a hidden folder, `Hyperbox outgoing` (made with `isHidden: true`). The
//!   folder list asks for no hidden folders, so the engine never syncs the draft and never shows
//!   it as the person's draft; Outlook does not show it either. `send` moves the draft to Sent
//!   Items: that is the one sent copy.
//! - Key for a retry: the Message-ID. Each try first removes (`permanentDelete`, not to Deleted
//!   Items) every draft in the folder with the same `internetMessageId`, then makes a new one: a
//!   draft that a cut try left (made, half uploaded) never stays and is never sent. Only an item
//!   that Graph says is a draft (`isDraft: true`) is removed: an item that `send` took can stay
//!   in the folder until Exchange moves it to Sent Items, and it is never removed. A try that
//!   fails before `send` also removes its own draft at once, when it can.
//! - `send` is the only request that can send: after it left, every unclear answer is
//!   `SendUnconfirmed` (`Asked::Send`), and nothing sends again.
//! - Every step before `send` fails as `Server` or `Offline` when a later try can work (5xx,
//!   429, a cut answer, the folder or the draft gone), and as `Rejected` when Graph refuses the
//!   message (413, a 4xx).
//! - Exchange makes the sent MIME again from the draft's stored parts: the boundaries, the
//!   transfer encodings and the order of the parts change, and `Date` is the send time. The
//!   Message-ID, In-Reply-To, References, addresses and Subject are kept.

use std::sync::atomic::Ordering;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::{Method, StatusCode, Url};
use serde_json::{Value, json};

use super::GraphMail;
use crate::api::{self, Body, Request};
use crate::error::{self, Asked, Error, Result};
use crate::send::{MAX_REQUEST, ServerKept};
use crate::split::{Part, Split};

/// The hidden folder of the drafts being sent.
const FOLDER: &str = "Hyperbox outgoing";
/// Its name before the rename (2026-11-28). A hidden folder of that name gets [`FOLDER`] as its
/// name, and the drafts in it stay: a rename keeps the folder's id.
const OLD_FOLDER: &str = "Hushbox outgoing";
/// Bytes per `PUT` of an upload session: under Microsoft's 4 MB per request
/// (outlook-large-attachments, checked 2026-11-20), and a multiple of 320 KiB, as Microsoft asks
/// for the upload sessions of OneDrive.
const CHUNK: usize = 10 * 320 * 1024;

impl GraphMail {
    /// Sends `split`, the person's message cut into a skeleton and attachments, through a
    /// draft. `message_id` is without angle brackets.
    pub(crate) async fn send_large(&self, split: &Split, message_id: &str) -> Result<ServerKept> {
        let folder = self.outgoing_folder().await?;
        let made = async {
            self.remove_drafts(&folder, message_id).await?;
            self.create_draft(&folder, &split.skeleton).await
        };
        // The folder may be gone: the next try looks for it again.
        let draft = made.await.inspect_err(|_| self.forget_folder())?;
        let mut sent = Ok(());
        for part in &split.parts {
            sent = self.attach(&draft, part).await;
            if sent.is_err() {
                break;
            }
        }
        let sent = match sent {
            Ok(()) => self.send_draft(&draft).await,
            Err(err) => Err(err),
        };
        // Graph may be sending it: only a clear "not sent" removes the draft. A later try
        // removes it too, if this request cannot.
        if sent.as_ref().is_err_and(|e| *e != Error::SendUnconfirmed) {
            let _ = self.remove(&draft).await;
        }
        sent
    }

    /// The id of the hidden folder, made when the mailbox has none. A make whose answer was
    /// lost made it: Graph then says 409 and a look finds it.
    async fn outgoing_folder(&self) -> Result<String> {
        if let Some(id) = self.outgoing.lock().unwrap().clone() {
            return Ok(id);
        }
        let found = match self.find_folder(FOLDER).await? {
            Some(id) => Some(id),
            None => self.renamed_folder().await?,
        };
        let id = match found {
            Some(id) => id,
            None => {
                let body = json!({ "displayName": FOLDER, "isHidden": true });
                let url = self.api.url(&["me", "mailFolders"]);
                let answer = self
                    .api
                    .send(&Request::write(Method::POST, url, Some(body)))
                    .await?;
                if answer.is_success() {
                    id_of(&answer.body)?
                } else if answer.status == StatusCode::CONFLICT && answer.busy.is_none() {
                    // Made by a try whose answer was lost, and not yet in the list: look again.
                    self.find_folder(FOLDER)
                        .await?
                        .ok_or_else(error::outgoing_folder_not_listed)?
                } else {
                    return Err(step(self.api.failure(&answer, Asked::Write).await));
                }
            }
        };
        *self.outgoing.lock().unwrap() = Some(id.clone());
        Ok(id)
    }

    fn forget_folder(&self) {
        *self.outgoing.lock().unwrap() = None;
    }

    /// Once a run, at the first folder list: the hidden folder of [`OLD_FOLDER`] gets the new
    /// name also when no large message is sent. A look that fails is made again at the next list.
    pub(super) async fn rename_old_outgoing(&self) {
        if self.old_outgoing_checked.load(Ordering::Relaxed) {
            return;
        }
        match self.renamed_folder().await {
            Ok(_) => self.old_outgoing_checked.store(true, Ordering::Relaxed),
            Err(e) => log::warn!("graph: the folder of large messages was not checked: {e}"),
        }
    }

    /// The hidden folder of [`OLD_FOLDER`], renamed to [`FOLDER`]. When Graph refuses the
    /// rename, the folder stays in use with its old name, and the next start tries again.
    async fn renamed_folder(&self) -> Result<Option<String>> {
        let id = match self.find_folder(OLD_FOLDER).await {
            Ok(Some(id)) => id,
            // A folder of the old name that is not hidden is the person's.
            Err(e) if e == error::outgoing_taken() => return Ok(None),
            other => return other,
        };
        let url = self.api.url(&["me", "mailFolders", &id]);
        let body = json!({ "displayName": FOLDER });
        let answer = self
            .api
            .send(&Request::write(Method::PATCH, url, Some(body)))
            .await?;
        if !answer.is_success() {
            log::warn!(
                "graph: the folder of large messages keeps its old name ({})",
                answer.status
            );
        }
        Ok(Some(id))
    }

    /// The hidden folder named `name` at the top of the mailbox. A folder of that name that
    /// is not hidden is the person's: it is never used.
    async fn find_folder(&self, name: &str) -> Result<Option<String>> {
        let mut url = self.api.url(&["me", "mailFolders"]);
        url.query_pairs_mut()
            .append_pair("includeHiddenFolders", "true")
            .append_pair("$filter", &format!("displayName eq {}", odata_text(name)))
            .append_pair("$select", "id,displayName,isHidden");
        let body = self
            .api
            .json(&Request::get(url, Asked::Read))
            .await
            .map_err(step)?;
        let items = body.get("value").and_then(Value::as_array);
        let found = items.ok_or_else(error::unreadable)?.iter().find(|f| {
            f.get("isHidden").and_then(Value::as_bool) == Some(true)
                && f.get("displayName")
                    .and_then(Value::as_str)
                    .is_some_and(|found| found.eq_ignore_ascii_case(name))
        });
        match found.and_then(|f| f.get("id")).map(Value::as_str) {
            Some(Some(id)) => Ok(Some(id.to_owned())),
            Some(None) => Err(error::unreadable()),
            None => {
                let taken = items.is_some_and(|items| !items.is_empty());
                if taken {
                    return Err(error::outgoing_taken());
                }
                Ok(None)
            }
        }
    }

    /// Removes every draft in `folder` with this Message-ID: what an earlier try left. An item
    /// that is not a draft (`isDraft` false or not given) may be a message that `send` took and
    /// Exchange did not move yet: it stays.
    async fn remove_drafts(&self, folder: &str, message_id: &str) -> Result<()> {
        let mut url = self.api.url(&["me", "mailFolders", folder, "messages"]);
        let filter = format!(
            "internetMessageId eq {}",
            odata_text(&format!("<{message_id}>"))
        );
        url.query_pairs_mut()
            .append_pair("$filter", &filter)
            .append_pair("$select", "id,isDraft");
        let body = self
            .api
            .json(&Request::get(url, Asked::Read))
            .await
            .map_err(step)?;
        let items = body.get("value").and_then(Value::as_array);
        let drafts = items
            .ok_or_else(error::unreadable)?
            .iter()
            .filter(|item| item.get("isDraft").and_then(Value::as_bool) == Some(true));
        for item in drafts {
            let id = item.get("id").and_then(Value::as_str);
            self.remove(id.ok_or_else(error::unreadable)?).await?;
        }
        Ok(())
    }

    /// `permanentDelete`: the draft goes to the purges folder, which no client shows.
    async fn remove(&self, draft: &str) -> Result<()> {
        let url = self.api.url(&["me", "messages", draft, "permanentDelete"]);
        let request = Request {
            body: Some(Body::Empty),
            ..Request::write(Method::POST, url, None)
        };
        let answer = self.api.send(&request).await?;
        if answer.is_success() || error::is_item_not_found(answer.status, &answer.body) {
            return Ok(());
        }
        Err(step(self.api.failure(&answer, Asked::Write).await))
    }

    /// A draft from the skeleton's MIME in `folder`; its id.
    async fn create_draft(&self, folder: &str, skeleton: &[u8]) -> Result<String> {
        let url = self.api.url(&["me", "mailFolders", folder, "messages"]);
        let request = Request {
            body: Some(Body::Mime(STANDARD.encode(skeleton))),
            ..Request::write(Method::POST, url, None)
        };
        let answer = self.api.send(&request).await?;
        if !answer.is_success() {
            return Err(step(self.api.failure(&answer, Asked::Write).await));
        }
        id_of(&answer.body)
    }

    /// One attachment: one request when it fits, else an upload session.
    async fn attach(&self, draft: &str, part: &Part) -> Result<()> {
        let mut file = json!({
            "@odata.type": "#microsoft.graph.fileAttachment",
            "name": part.name,
            "contentType": part.content_type,
            "isInline": part.inline,
            "contentBytes": STANDARD.encode(&part.bytes),
        });
        if let Some(id) = &part.content_id {
            file["contentId"] = id.as_str().into();
        }
        if file.to_string().len() <= MAX_REQUEST {
            let url = self.api.url(&["me", "messages", draft, "attachments"]);
            let request = Request::write(Method::POST, url, Some(file));
            let answer = self.api.send(&request).await?;
            if answer.is_success() {
                return Ok(());
            }
            return Err(step(self.api.failure(&answer, Asked::Write).await));
        }
        self.upload(draft, part).await
    }

    /// An upload session: `createUploadSession`, then the bytes in order, [`CHUNK`] per `PUT`,
    /// each from where the answer before says (`nextExpectedRanges`). The last one is answered
    /// 201.
    async fn upload(&self, draft: &str, part: &Part) -> Result<()> {
        let mut item = json!({
            "attachmentType": "file",
            "name": part.name,
            "size": part.bytes.len(),
            "contentType": part.content_type,
            "isInline": part.inline,
        });
        if let Some(id) = &part.content_id {
            item["contentId"] = id.as_str().into();
        }
        let url = self.api.url(&[
            "me",
            "messages",
            draft,
            "attachments",
            "createUploadSession",
        ]);
        let request = Request::write(Method::POST, url, Some(json!({ "AttachmentItem": item })));
        let answer = self.api.send(&request).await?;
        if !answer.is_success() {
            return Err(step(self.api.failure(&answer, Asked::Write).await));
        }
        let session: Value =
            serde_json::from_slice(&answer.body).map_err(|_| error::unreadable())?;
        let link = session.get("uploadUrl").and_then(Value::as_str);
        let link: Url = api::upload_link(link.ok_or_else(error::unreadable)?)
            .ok_or_else(error::foreign_upload_link)?;
        let total = part.bytes.len();
        // Each answer must move on; a short one may ask for the rest of a range again, but
        // never for more than twice the pieces of the file.
        let mut puts = 2 * total.div_ceil(CHUNK);
        let mut from = 0;
        while from < total && puts > 0 {
            puts -= 1;
            let chunk = &part.bytes[from..total.min(from + CHUNK)];
            let answer = self.api.upload(&link, from, total, chunk.to_vec()).await?;
            let last = from + chunk.len() == total;
            match answer.status {
                StatusCode::CREATED if last => return Ok(()),
                StatusCode::OK if answer.busy.is_none() => {
                    // Outlook says where the next range starts: all of this one, or a part.
                    let next = next_expected(&answer.body).unwrap_or(from + chunk.len());
                    if next <= from || next > total {
                        return Err(error::upload_failed(StatusCode::OK, None));
                    }
                    from = next;
                }
                status => return Err(error::upload_failed(status, answer.busy)),
            }
        }
        Err(error::upload_failed(StatusCode::OK, None))
    }

    /// `send`: from here on, Graph may have the message.
    async fn send_draft(&self, draft: &str) -> Result<ServerKept> {
        let url = self.api.url(&["me", "messages", draft, "send"]);
        let request = Request {
            body: Some(Body::Empty),
            asked: Asked::Send,
            ..Request::write(Method::POST, url, None)
        };
        let answer = self.api.send(&request).await?;
        if answer.status.is_success() {
            return Ok(ServerKept);
        }
        // A 404: the draft was gone, so Graph did not take it.
        Err(step(self.api.failure(&answer, Asked::Send).await))
    }
}

/// The start of the first range in an upload answer's `nextExpectedRanges` (`"3276800-"` or
/// `"3276800"`).
fn next_expected(body: &[u8]) -> Option<usize> {
    let body: Value = serde_json::from_slice(body).ok()?;
    let range = body.get("nextExpectedRanges")?.get(0)?.as_str()?;
    range.split('-').next()?.parse().ok()
}

/// A step before `send` whose folder or draft is gone: a new try makes them again.
fn step(err: Error) -> Error {
    match err {
        Error::NotFound(_) => error::outgoing_draft_missing(),
        other => other,
    }
}

/// The `id` of a created item.
fn id_of(body: &[u8]) -> Result<String> {
    let body: Value = serde_json::from_slice(body).map_err(|_| error::unreadable())?;
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty());
    Ok(id.ok_or_else(error::unreadable)?.to_owned())
}

/// An OData string literal: in single quotes, a quote doubled.
fn odata_text(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_cannot_end_the_filter_text() {
        assert_eq!(odata_text("<a'b@example.com>"), "'<a''b@example.com>'");
    }
}
