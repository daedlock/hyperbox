//! Reconcile only the copies we created. A retry discovers them again in the current
//! mailbox generation, including after the server saved an APPEND but the reply was lost.
use hyperbox_core::contract::model::{Flags, FolderRole};
use hyperbox_core::contract::source::DraftMirror;
use hyperbox_core::contract::{Error, Result};

use crate::headers;
use crate::session::{Budget, Command, Session};
use crate::uidset::UidSet;

pub(crate) async fn mirror(
    session: &mut Session,
    draft: &DraftMirror,
    raw: Option<&[u8]>,
) -> Result<Option<String>> {
    let folder = session
        .list()
        .await?
        .into_iter()
        .find(|folder| folder.role == Some(FolderRole::Drafts))
        .ok_or_else(|| Error::Rejected("The account has no Drafts folder.".into()))?;
    let epoch = session.select(&folder.remote_id).await?.uidvalidity;
    let mut accepted = None;
    let (hits, copies) = owned(session, draft, &folder.remote_id, epoch).await?;
    let mut superseded = Vec::new();
    let mut present = false;
    for (uid, rev, location) in copies {
        if rev == draft.revision() && raw.is_some() && !present {
            accepted = Some(location);
            present = true;
        } else if rev <= draft.revision() {
            superseded.push(uid);
        } else {
            // A newer revision already exists. A delayed save must never overwrite it.
            present = true;
        }
    }
    // Copies saved before the rename (2026-11-28): this save replaces them.
    let mut renamed = Vec::new();
    for (uid, rev, _) in owned(session, &draft.previous(), &folder.remote_id, epoch)
        .await?
        .1
    {
        if rev <= draft.revision() {
            renamed.push(uid);
        } else {
            present = true;
        }
    }

    if let Some(bytes) = raw
        && !present
    {
        let appended = session
            .append_uid(
                &folder.remote_id,
                bytes,
                Flags {
                    draft: true,
                    seen: true,
                    ..Default::default()
                },
            )
            .await?;
        if let Some((validity, uid)) = appended {
            accepted = Some(crate::cursor::remote_id_of(
                &folder.remote_id,
                validity,
                uid,
            ));
            if session.gmail() && validity == epoch {
                let details = session
                    .uid_fetch(&uid.to_string(), "(UID X-GM-MSGID)", None, Budget::Listing)
                    .await?;
                if let Some(id) = details
                    .messages
                    .iter()
                    .find(|m| m.uid == uid)
                    .and_then(|m| m.gmail_id)
                {
                    accepted = Some(crate::gmail::remote_id(id));
                }
            }
        } else {
            // APPENDUID is optional. Discover only new UIDs in this same selection and
            // verify the signed contents before using one as the immutable location.
            let search = Command::new("UID SEARCH")
                .raw("HEADER Message-ID")
                .string(draft.message_id());
            for uid in session
                .uid_search(search)
                .await?
                .into_iter()
                .filter(|id| !hits.contains(*id))
            {
                let fields = if session.gmail() {
                    "(UID X-GM-MSGID BODY.PEEK[])"
                } else {
                    "(UID BODY.PEEK[])"
                };
                let result = session
                    .uid_fetch(&uid.to_string(), fields, None, Budget::Bodies)
                    .await?;
                if let Some(row) = result.messages.into_iter().find(|m| m.uid == uid)
                    && row
                        .body
                        .as_deref()
                        .is_some_and(|bytes| draft.matches_bytes(draft.revision(), bytes))
                {
                    accepted = Some(row.gmail_id.map(crate::gmail::remote_id).unwrap_or_else(
                        || crate::cursor::remote_id_of(&folder.remote_id, epoch, uid),
                    ));
                    break;
                }
            }
        }
    }
    // An old-name copy goes only once a copy of the new name holds its content.
    if raw.is_none() || present || accepted.is_some() {
        superseded.extend(renamed);
    }
    if !superseded.is_empty() {
        let uids = superseded.into_iter().collect();
        if session.has("UIDPLUS") {
            session.delete(&uids).await?;
        } else {
            // Only the selected messages are marked. A global EXPUNGE would remove other mail.
            session
                .uid_store(&uids, "+FLAGS.SILENT", &["\\Deleted"])
                .await?;
        }
    }
    Ok(accepted)
}

/// The copies of `draft` in the selected Drafts folder (UIDVALIDITY `epoch`) that it proves
/// its own, in UID order: UID, revision and location; and every UID the search found.
async fn owned(
    session: &mut Session,
    draft: &DraftMirror,
    folder: &str,
    epoch: u32,
) -> Result<(UidSet, Vec<(u32, i64, String)>)> {
    let search = Command::new("UID SEARCH")
        .raw("HEADER Message-ID")
        .string(draft.message_id());
    let hits: UidSet = session.uid_search(search).await?.into_iter().collect();
    let mut copies = Vec::new();
    if hits.is_empty() {
        return Ok((hits, copies));
    }
    let header = draft.revision_header().to_ascii_uppercase();
    let fields = if session.gmail() {
        format!("(UID X-GM-MSGID FLAGS BODY.PEEK[HEADER.FIELDS (MESSAGE-ID {header})])")
    } else {
        format!("(UID FLAGS BODY.PEEK[HEADER.FIELDS (MESSAGE-ID {header})])")
    };
    let result = session
        .uid_fetch(&hits.to_string(), &fields, None, Budget::Listing)
        .await?;
    for row in result.messages {
        let Some(header) = row.header.as_deref() else {
            continue;
        };
        if !row.flags.is_some_and(|flags| flags.draft) {
            continue;
        }
        let ids = headers::values(header, "Message-ID");
        let revisions = headers::values(header, draft.revision_header());
        let Some(rev) = draft.owned_revision(
            ids.iter().map(String::as_str),
            revisions.iter().map(String::as_str),
        ) else {
            continue;
        };
        let location = row
            .gmail_id
            .map(crate::gmail::remote_id)
            .unwrap_or_else(|| crate::cursor::remote_id_of(folder, epoch, row.uid));
        if let Some((known_revision, known)) = &draft.confirmed
            && *known_revision == rev
            && *known != location
            && (session.gmail()
                || crate::cursor::parse_remote_id(known)
                    .is_some_and(|(path, validity, _)| path == folder && validity == epoch))
        {
            // A second UID in the same generation is a different physical draft,
            // even if another client copied our MIME verbatim.
            continue;
        }
        if !draft.known_location(rev, &location) {
            // After an ambiguous APPEND or a UIDVALIDITY change, a marker alone
            // can also belong to a draft another client edited and re-saved.
            let body = session
                .uid_fetch(
                    &row.uid.to_string(),
                    "(UID BODY.PEEK[])",
                    None,
                    Budget::Bodies,
                )
                .await?;
            let Some(bytes) = body
                .messages
                .into_iter()
                .find(|m| m.uid == row.uid)
                .and_then(|m| m.body)
            else {
                continue;
            };
            if !draft.matches_bytes(rev, &bytes) {
                continue;
            }
        }
        copies.push((row.uid, rev, location));
    }
    Ok((hits, copies))
}
