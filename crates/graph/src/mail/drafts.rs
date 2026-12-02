//! Server copies of local drafts (`MailSource::mirror_draft`), with the same rules as IMAP's:
//! a copy is a new message in Drafts made from the signed MIME (`POST
//! /me/mailFolders/drafts/messages`, Graph's MIME create, checked 2026-12-02); a new revision
//! makes its copy first and then removes the older ones; a retry after a lost answer finds the
//! copy that the lost request made and makes no second one.
//!
//! - A copy is found by its Message-ID (`$filter=internetMessageId eq '…'`, a property
//!   filter: a copy made a moment ago is found at once). Hyperbox calls a copy its own only
//!   when Graph says it is a draft, its Message-ID is the draft's and it has one revision
//!   header ([`DraftMirror::owned_revision`]).
//! - Exchange stores a MIME draft as parts and makes new MIME from them, so the signature
//!   ([`DraftMirror::matches_bytes`]) cannot be checked again on Graph. A copy that another
//!   client edited keeps its id and its headers (Outlook saves a draft in place), so a copy is
//!   also Hyperbox's own only while Graph's `lastModifiedDateTime` is at most [`EDIT_GRACE`]
//!   after its `createdDateTime`: Hyperbox never changes a copy after it made it. A copy that a
//!   person changed is theirs and stays.
//! - ASSUMPTION (for the real-account probe): Graph gives the custom `X-` headers of a MIME
//!   draft in `internetMessageHeaders`, or else as named properties of the internet headers
//!   (`PS_INTERNET_HEADERS`, MS-OXCMAIL), which this asks for too; and the two times of a copy
//!   that nobody changed are at most [`EDIT_GRACE`] apart. When a part of this is wrong,
//!   Hyperbox does not find its copies: old revisions stay in Drafts, and no draft is lost.
//! - A draft over Graph's request limit is made in the hidden folder of large sends
//!   (`outgoing.rs`), with its attachments added one by one, and then copied to Drafts whole
//!   (`copy`): Drafts never holds a copy without all its attachments. The hidden draft is then
//!   removed; one that a cut try left goes at the next large save of the draft, or when the
//!   draft is sent or deleted.
//! - Hyperbox's old copies go with `permanentDelete`, as the hidden drafts of large sends do:
//!   they are not the person's mail, and Deleted Items would fill with every revision.

use std::collections::HashSet;

use jiff::Timestamp;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use super::GraphMail;
use super::outgoing::{id_of, odata_text, step};
use crate::api::{self, Request};
use crate::error::{self, Asked, Result};
use crate::send::fits;
use crate::split;
use hyperbox_core::contract::source::DraftMirror;

/// Graph's well-known name of the Drafts folder.
const DRAFTS: &str = "drafts";
/// The most seconds between a copy's create and its last change while nobody changed it.
const EDIT_GRACE: i64 = 10;
/// The internet-header property set (MS-OXPROPS `PS_INTERNET_HEADERS`).
const INTERNET_HEADERS: &str = "{00020386-0000-0000-C000-000000000046}";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Copy {
    id: String,
    #[serde(default)]
    internet_message_id: Option<String>,
    #[serde(default)]
    is_draft: Option<bool>,
    #[serde(default)]
    created_date_time: Option<String>,
    #[serde(default)]
    last_modified_date_time: Option<String>,
    #[serde(default)]
    internet_message_headers: Option<Vec<Field>>,
    #[serde(default)]
    single_value_extended_properties: Option<Vec<Property>>,
}

#[derive(Debug, Deserialize)]
struct Field {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    value: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Property {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    value: Option<String>,
}

impl Copy {
    /// The values of the revision header: from the header list, else from the properties.
    fn revisions(&self) -> Vec<&str> {
        let wanted = DraftMirror::REVISION_HEADER;
        let fields: Vec<&str> = self
            .internet_message_headers
            .iter()
            .flatten()
            .filter(|f| {
                f.name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(wanted))
            })
            .filter_map(|f| f.value.as_deref())
            .collect();
        if !fields.is_empty() {
            return fields;
        }
        self.single_value_extended_properties
            .iter()
            .flatten()
            .filter(|p| p.id.as_deref().is_some_and(|id| is_property(id, wanted)))
            .filter_map(|p| p.value.as_deref())
            .collect()
    }

    /// Nobody changed the copy after it was made.
    fn untouched(&self) -> bool {
        let time = |t: &Option<String>| t.as_deref()?.parse::<Timestamp>().ok();
        match (
            time(&self.created_date_time),
            time(&self.last_modified_date_time),
        ) {
            (Some(made), Some(changed)) => changed.as_second() - made.as_second() <= EDIT_GRACE,
            _ => false,
        }
    }

    /// The revision of `draft` this copy holds, when it is Hyperbox's own copy of it.
    fn owned(&self, draft: &DraftMirror) -> Option<i64> {
        if self.is_draft != Some(true) || !self.untouched() {
            return None;
        }
        let revisions = self.revisions();
        let revision = draft.owned_revision(
            self.internet_message_id.as_deref().into_iter(),
            revisions.into_iter(),
        )?;
        if let Some((known_revision, known)) = &draft.confirmed
            && *known_revision == revision
            && *known != self.id
        {
            // Another item holds the same revision: a copy of our copy, not ours.
            return None;
        }
        Some(revision)
    }
}

/// The id of the internet-header property named `name` (MS-OXCMAIL: names are not
/// case-sensitive).
fn is_property(id: &str, name: &str) -> bool {
    let Some(rest) = id.strip_prefix("String ") else {
        return false;
    };
    let Some((set, named)) = rest.split_once(" Name ") else {
        return false;
    };
    set.eq_ignore_ascii_case(INTERNET_HEADERS) && named.eq_ignore_ascii_case(name)
}

impl GraphMail {
    /// See the module text. The location of a copy is its immutable message id.
    pub(crate) async fn mirror(
        &self,
        draft: &DraftMirror,
        raw: Option<&[u8]>,
    ) -> Result<Option<String>> {
        let mut copies = self.owned_copies(draft).await?;
        copies.sort_unstable();
        let mut accepted = None;
        let mut present = false;
        let mut superseded = Vec::new();
        for (revision, id) in copies {
            if revision == draft.revision() && raw.is_some() && !present {
                accepted = Some(id);
                present = true;
            } else if revision <= draft.revision() {
                superseded.push(id);
            } else {
                // A newer revision is there: a late save never replaces it.
                present = true;
            }
        }
        if let Some(bytes) = raw
            && !present
        {
            accepted = Some(self.save_copy(bytes, draft.message_id()).await?);
        }
        for id in superseded {
            self.remove(&id).await?;
        }
        if raw.is_none() {
            self.remove_hidden_leftovers(draft.message_id()).await?;
        }
        Ok(accepted)
    }

    /// Every copy in Drafts that is Hyperbox's own copy of `draft`: its revision and id.
    async fn owned_copies(&self, draft: &DraftMirror) -> Result<Vec<(i64, String)>> {
        let mut url = self.api.url(&["me", "mailFolders", DRAFTS, "messages"]);
        let property = |name: &str| {
            format!(
                "id eq {}",
                odata_text(&format!("String {INTERNET_HEADERS} Name {name}"))
            )
        };
        url.query_pairs_mut()
            .append_pair(
                "$filter",
                &format!(
                    "internetMessageId eq {}",
                    odata_text(&format!("<{}>", draft.message_id()))
                ),
            )
            .append_pair(
                "$select",
                "id,internetMessageId,isDraft,createdDateTime,lastModifiedDateTime,\
                 internetMessageHeaders",
            )
            .append_pair(
                "$expand",
                &format!(
                    "singleValueExtendedProperties($filter={})",
                    property(DraftMirror::REVISION_HEADER)
                ),
            )
            .append_pair("$top", "50");
        let mut owned = Vec::new();
        let mut links = HashSet::new();
        let mut next = Some(url);
        while let Some(url) = next.take() {
            let body = self
                .api
                .json(&Request::get(url, Asked::Read))
                .await
                .map_err(step)?;
            let items = body.get("value").and_then(Value::as_array);
            for item in items.ok_or_else(error::unreadable)? {
                let copy = Copy::deserialize(item).map_err(|_| error::unreadable())?;
                if let Some(revision) = copy.owned(draft) {
                    owned.push((revision, copy.id));
                }
            }
            if let Some(link) = body.get("@odata.nextLink") {
                let link = link.as_str().ok_or_else(error::unreadable)?;
                let url = api::graph_link(link).ok_or_else(error::foreign_link)?;
                if !links.insert(url.to_string()) {
                    return Err(error::link_loop());
                }
                next = Some(url);
            }
        }
        Ok(owned)
    }

    /// A new copy of `raw` in Drafts; its id. `message_id` is without angle brackets.
    async fn save_copy(&self, raw: &[u8], message_id: &str) -> Result<String> {
        if fits(raw.len()) {
            return self.create_draft(DRAFTS, raw).await;
        }
        let split = split::split(raw, fits).ok_or_else(error::draft_too_large)?;
        let hidden = self.build_hidden(&split, message_id).await?;
        let copied = self.copy_to_drafts(&hidden).await;
        // A copy whose answer was lost is found by the next try; the hidden draft is not
        // needed either way.
        let _ = self.remove(&hidden).await;
        copied
    }

    /// `copy` of a whole hidden draft to Drafts: a new item there; its id.
    async fn copy_to_drafts(&self, hidden: &str) -> Result<String> {
        let url = self.api.url(&["me", "messages", hidden, "copy"]);
        let request = Request::write(Method::POST, url, Some(json!({ "destinationId": DRAFTS })));
        let answer = self.api.send(&request).await?;
        if !answer.is_success() {
            return Err(step(self.api.failure(&answer, Asked::Write).await));
        }
        id_of(&answer.body)
    }

    /// The hidden drafts of large saves of this draft that a cut try left. A mailbox without
    /// the hidden folder has none; a folder of the person's with its name is never looked in.
    async fn remove_hidden_leftovers(&self, message_id: &str) -> Result<()> {
        let folder = match self.find_folder().await {
            Ok(folder) => folder,
            Err(err) if err == error::outgoing_taken() => None,
            Err(err) => return Err(err),
        };
        match folder {
            Some(folder) => self.remove_drafts(&folder, message_id).await,
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "01234567-89ab-4cde-8fab-0123456789ab";

    fn copy(value: Value) -> Copy {
        Copy::deserialize(value).unwrap()
    }

    fn ours(revision: &str, created: &str, changed: &str) -> Value {
        json!({
            "id": "d1",
            "internetMessageId": format!("<{}>", DraftMirror::message_id_of(KEY)),
            "isDraft": true,
            "createdDateTime": created,
            "lastModifiedDateTime": changed,
            "internetMessageHeaders": [
                { "name": "X-Hyperbox-Draft-Revision", "value": revision },
            ],
        })
    }

    #[test]
    fn a_copy_nobody_changed_is_ours() {
        let draft = DraftMirror::new(KEY, 3, [1; 32]).unwrap();
        let made = copy(ours("2", "2026-12-02T09:00:00Z", "2026-12-02T09:00:01Z"));
        assert_eq!(made.owned(&draft), Some(2));
    }

    /// Outlook saves an edit in place: same id, same headers, a later change time.
    #[test]
    fn a_copy_changed_after_it_was_made_is_not_ours() {
        let draft = DraftMirror::new(KEY, 3, [1; 32]).unwrap();
        let edited = copy(ours("2", "2026-12-02T09:00:00Z", "2026-12-02T09:05:00Z"));
        assert_eq!(edited.owned(&draft), None);
        let mut no_times = ours("2", "", "");
        no_times["createdDateTime"] = Value::Null;
        assert_eq!(copy(no_times).owned(&draft), None);
    }

    #[test]
    fn a_sent_item_or_another_draft_is_not_ours() {
        let draft = DraftMirror::new(KEY, 3, [1; 32]).unwrap();
        let mut sent = ours("2", "2026-12-02T09:00:00Z", "2026-12-02T09:00:00Z");
        sent["isDraft"] = false.into();
        assert_eq!(copy(sent).owned(&draft), None);
        let mut other = ours("2", "2026-12-02T09:00:00Z", "2026-12-02T09:00:00Z");
        other["internetMessageId"] = "<hyperbox-draft-x@hyperbox.invalid>".into();
        assert_eq!(copy(other).owned(&draft), None);
        let mut two = ours("2", "2026-12-02T09:00:00Z", "2026-12-02T09:00:00Z");
        two["internetMessageHeaders"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "name": "x-hyperbox-draft-revision", "value": "4" }));
        assert_eq!(copy(two).owned(&draft), None);
    }

    #[test]
    fn the_revision_can_come_as_an_internet_header_property() {
        let draft = DraftMirror::new(KEY, 3, [1; 32]).unwrap();
        let mut made = ours("2", "2026-12-02T09:00:00Z", "2026-12-02T09:00:00Z");
        made["internetMessageHeaders"] = Value::Null;
        made["singleValueExtendedProperties"] = json!([{
            "id": "String {00020386-0000-0000-c000-000000000046} Name x-hyperbox-draft-revision",
            "value": "2",
        }]);
        assert_eq!(copy(made).owned(&draft), Some(2));
        assert!(!is_property(
            "String {00062008-0000-0000-C000-000000000046} Name X-Hyperbox-Draft-Revision",
            DraftMirror::REVISION_HEADER
        ));
    }

    #[test]
    fn a_second_item_with_a_confirmed_revision_is_a_copy_of_ours() {
        let mut draft = DraftMirror::new(KEY, 3, [1; 32]).unwrap();
        draft.confirmed = Some((2, "d0".into()));
        let made = copy(ours("2", "2026-12-02T09:00:00Z", "2026-12-02T09:00:00Z"));
        assert_eq!(made.owned(&draft), None);
        draft.confirmed = Some((2, "d1".into()));
        assert_eq!(made.owned(&draft), Some(2));
    }
}
