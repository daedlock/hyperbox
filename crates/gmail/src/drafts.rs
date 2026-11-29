//! Use Gmail's draft resource for accounts created before the IMAP migration.
use std::collections::HashSet;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE;
use hyperbox_core::contract::source::DraftMirror;
use hyperbox_core::contract::{Error, Result};
use serde::Deserialize;

use crate::http::Api;
use crate::wire::{Message, MessageRef};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    #[serde(default)]
    drafts: Vec<MessageRef>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    message: Message,
}

pub async fn mirror(api: &Api, draft: &DraftMirror, raw: Option<&[u8]>) -> Result<Option<String>> {
    let query = format!("rfc822msgid:{}", draft.message_id());
    let mut tokens = HashSet::new();
    let mut indexed = true;
    let mut next = None;
    let mut copies = Vec::new();
    loop {
        let mut args = vec![("maxResults", "100")];
        if indexed {
            args.push(("q", query.as_str()));
        }
        if let Some(token) = next.as_deref() {
            args.push(("pageToken", token));
        }
        let found: Page = api.get(&["drafts"], &args).await?;
        for item in found.drafts {
            let entry: Entry = match api
                .get(&["drafts", &item.id], &[("format", "metadata")])
                .await
            {
                Ok(entry) => entry,
                Err(Error::NotFound(_)) => continue,
                Err(error) => return Err(error),
            };
            let Some(payload) = entry.message.payload else {
                continue;
            };
            if entry.id != item.id
                || !entry
                    .message
                    .label_ids
                    .is_some_and(|labels| labels.iter().any(|label| label == "DRAFT"))
            {
                continue;
            }
            let headers = |name: &'static str| {
                payload
                    .headers
                    .iter()
                    .filter(move |header| header.name.eq_ignore_ascii_case(name))
                    .map(|header| header.value.as_str())
            };
            if let Some(revision) =
                draft.owned_revision(headers("Message-ID"), headers(DraftMirror::REVISION_HEADER))
            {
                if let Some((known_revision, known)) = &draft.confirmed
                    && *known_revision == revision
                    && *known != entry.message.id
                {
                    continue; // Another resource copied our signed mail.
                }
                if !draft.known_location(revision, &entry.message.id) {
                    let fetched: Message = match api
                        .get(&["messages", &entry.message.id], &[("format", "raw")])
                        .await
                    {
                        Ok(fetched) => fetched,
                        Err(Error::NotFound(_)) => continue,
                        Err(error) => return Err(error),
                    };
                    let Some(raw) = fetched.raw else { continue };
                    if fetched.id != entry.message.id
                        || !draft.matches_bytes(
                            revision,
                            &super::decode(&raw).map_err(|_| {
                                Error::Parse("Gmail returned invalid draft bytes.".into())
                            })?,
                        )
                    {
                        continue;
                    }
                }
                copies.push((revision, entry.id, entry.message.id));
            }
        }
        next = found.next_page_token;
        let Some(token) = next.as_ref() else {
            if indexed && copies.is_empty() && draft.attempted {
                // The previous create/update may have succeeded before Gmail indexed
                // its headers. Enumerate drafts once before creating another copy.
                indexed = false;
                tokens.clear();
                continue;
            }
            break;
        };
        if !tokens.insert(token.clone()) {
            return Err(Error::Server {
                message: "Gmail repeated a draft page.".into(),
                retry_after: None,
            });
        }
    }
    // The draft id stays stable across edits. A newer revision takes precedence
    // if a local request survived a restart. Delete duplicates only after success.
    copies.sort_unstable();
    copies.dedup();
    let mut accepted = None;
    if let Some(bytes) = raw {
        let body = serde_json::json!({"message": {"raw": URL_SAFE.encode(bytes)}});
        match copies.pop() {
            Some((revision, id, _)) if revision < draft.revision() => {
                let saved: Entry = api.put_draft(&id, &body).await?;
                accepted = Some(saved.message.id);
            }
            Some((_, _, id)) => accepted = Some(id),
            None => {
                let saved: Entry = api.post(&["drafts"], &[], &body).await?;
                accepted = Some(saved.message.id);
            }
        }
    }
    for (revision, id, _) in copies {
        if revision <= draft.revision() {
            match api.delete_draft(&id).await {
                Ok(()) | Err(Error::NotFound(_)) => {}
                Err(error) => return Err(error),
            }
        }
    }
    Ok(accepted)
}
