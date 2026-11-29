//! The files a reply or forward carries from its original (HB-161): the attachments, which a
//! forward offers as file chips, and the images its HTML shows by `cid:`, which go with the
//! quoted HTML. The bytes come from the server once and wait in private files until the draft
//! writer imports them like any added file.
use super::*;
use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::{DraftAttachment, MessageBody, MessageMeta};
use serde_json::Value;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use uuid::Uuid;

pub(super) async fn read(
    s: &Service,
    meta: &MessageMeta,
    body: &MessageBody,
) -> Result<Vec<Value>> {
    let original = s
        .engine
        .server_draft(meta.account, meta.remote_id.clone())
        .await?;
    let html = body.html.clone().unwrap_or_default();
    tokio::task::spawn_blocking(move || {
        let root = crate::attachment_files::open_root();
        original
            .attachments
            .into_iter()
            .map(|file| entry(&root, file, &html))
            .collect::<std::io::Result<Vec<_>>>()
    })
    .await
    .map_err(|_| Error::Storage("Could not read the files.".into()))?
    .map_err(|e| Error::Storage(e.to_string()))
}

fn entry(root: &std::path::Path, file: DraftAttachment, html: &str) -> std::io::Result<Value> {
    let dir = hyperbox_sync::private_dir(root, &Uuid::new_v4().to_string())?;
    let path = dir.join(hyperbox_sync::safe_name(&file.name));
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?
        .write_all(&file.data)?;
    let mut entry = json!({
        "name": file.name,
        "mimeType": file.mime_type,
        "size": file.data.len(),
        "sourceUrl": file_url(&path.to_string_lossy()),
    });
    if let Some(id) = file.content_id.filter(|id| shown_inline(id, html)) {
        entry["contentId"] = json!(id);
    }
    Ok(entry)
}

/// Whether the HTML shows the part as `cid:<id>`, and the id can go in a Content-ID header.
fn shown_inline(id: &str, html: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_graphic() && c != '<' && c != '>')
        && html.contains(&format!("cid:{id}"))
}

/// A `file://` URL of a local path, as QML's file dialogs give.
fn file_url(path: &str) -> String {
    let mut url = String::from("file://");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_means_shown_by_the_html_with_a_header_safe_id() {
        let html = "<img src=\"cid:logo@example.com\">";
        assert!(shown_inline("logo@example.com", html));
        assert!(!shown_inline("other@example.com", html));
        assert!(!shown_inline("bad id", "cid:bad id"));
        assert_eq!(file_url("/run/a b/é.png"), "file:///run/a%20b/%C3%A9.png");
    }
}
