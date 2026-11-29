//! Import desktop files on the ordered draft writer. The editor holds metadata only;
//! the same SQLite transaction saves the selected bytes for autosave, mirror and send.
use super::*;
use base64::Engine;
use cxx_qt_lib::QUrl;
use hyperbox_core::contract::{Result, model::DraftAttachment};
use serde_json::Value;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use uuid::Uuid;

pub(super) fn position(id: &str) -> Result<i64> {
    id.strip_prefix("stored:")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|p| *p >= 0)
        .ok_or_else(|| Error::Invalid("Unknown draft attachment.".into()))
}

pub(super) struct Selection {
    pub positions: Vec<i64>,
    pub additions: Vec<(i64, DraftAttachment)>,
    pub metadata: Vec<Value>,
    pub notices: Vec<String>,
}

enum Import {
    File(DraftAttachment, Option<String>),
    Folder,
}

fn import(url: &str) -> std::io::Result<Import> {
    let path = QUrl::from(url)
        .to_local_file()
        .ok_or_else(|| std::io::Error::other("Choose a local file."))?;
    let local = PathBuf::from(path.to_string());
    let metadata = std::fs::metadata(&local)?;
    if metadata.is_dir() {
        return Ok(Import::Folder);
    }
    if !metadata.is_file() {
        return Err(std::io::Error::other("Choose a regular file."));
    }
    let mut input = File::open(&local)?;
    let mut data = Vec::new();
    input.read_to_end(&mut data)?;
    let mime_type = qobject::hyperbox_app_file_mime(&path).to_string();
    let name = local
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let thumb = match crate::attachment_kind::declared(&name, &mime_type) {
        kind @ (crate::attachment_kind::Kind::Image | crate::attachment_kind::Kind::Pdf) => {
            let bytes = crate::attachment_files::qobject::hyperbox_app_thumbnail(
                &path,
                kind == crate::attachment_kind::Kind::Pdf,
            );
            (!bytes.is_empty()).then(|| {
                format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(bytes)
                )
            })
        }
        _ => None,
    };
    Ok(Import::File(
        DraftAttachment {
            name,
            mime_type,
            content_id: None,
            data,
        },
        thumb,
    ))
}

pub(super) async fn selection(
    s: &Service,
    key: &str,
    state: &mut Value,
    discarded: Option<&hyperbox_sync::DiscardedEditor>,
) -> Result<Option<Selection>> {
    // The chips, then the inline images of a quoted HTML original (HB-161): those keep their
    // Content-ID and have no chip.
    let chips = state["attachments"].as_array().cloned();
    let inline = state["inlineFiles"].as_array().cloned();
    if chips.is_none() && inline.is_none() {
        return Ok(None);
    }
    let entries = chips.into_iter().flatten().map(|e| (e, false));
    let entries: Vec<_> = entries
        .chain(inline.into_iter().flatten().map(|e| (e, true)))
        .collect();
    let mut stored = s.engine.editor_file_metadata(key.to_owned()).await?;
    if let Some(undo) = discarded {
        stored.extend(undo.file_metadata());
    }
    let mut selection = Selection {
        positions: Vec::new(),
        additions: Vec::new(),
        metadata: Vec::new(),
        notices: Vec::new(),
    };
    let mut inline_metadata = Vec::new();
    for (index, (mut entry, inline)) in entries.into_iter().enumerate() {
        let pos = match entry["fileId"].as_str() {
            Some(id) => position(id)?,
            None => index as i64, // Draft imported before file chips had stable IDs.
        };
        entry["fileId"] = json!(format!("stored:{pos}"));
        entry["state"] = json!("ready");
        let (name, mime, size) =
            if let Some((_, name, mime, size)) = stored.iter().find(|f| f.0 == pos) {
                (name.clone(), mime.clone(), *size)
            } else if let Some(url) = entry["sourceUrl"].as_str() {
                let url = url.to_owned();
                let result = tokio::task::spawn_blocking(move || import(&url))
                    .await
                    .map_err(|_| Error::Storage("Could not read the attachment.".into()))?;
                match result {
                    Ok(Import::Folder) => {
                        selection.notices.push(format!(
                            "Skipped folder {}.",
                            entry["name"].as_str().unwrap_or_default()
                        ));
                        continue;
                    }
                    Ok(Import::File(mut file, thumb)) => {
                        if let Some(url) = thumb {
                            entry["thumbnailUrl"] = json!(url);
                        }
                        if inline {
                            file.content_id = entry["contentId"].as_str().map(str::to_owned);
                        }
                        let meta = (
                            file.name.clone(),
                            file.mime_type.clone(),
                            file.data.len() as u64,
                        );
                        selection.additions.push((pos, file));
                        meta
                    }
                    // A missing inline image leaves a broken image, not a draft that cannot send.
                    Err(_) if inline => continue,
                    Err(_) => {
                        entry["state"] = json!("unreadable");
                        selection.metadata.push(entry);
                        continue;
                    }
                }
            } else {
                return Err(Error::Storage(
                    "The saved attachment could not be found.".into(),
                ));
            };
        entry["name"] = json!(name);
        entry["mimeType"] = json!(mime);
        entry["size"] = json!(size);
        selection.positions.push(pos);
        if inline {
            inline_metadata.push(entry);
        } else {
            selection.metadata.push(entry);
        }
    }
    state["attachments"] = json!(&selection.metadata);
    state["inlineFiles"] = json!(inline_metadata);
    Ok(Some(selection))
}

impl qobject::Composer {
    pub(super) fn clipboard_attachments(&self) -> QString {
        qobject::hyperbox_app_clipboard_attachments()
    }

    pub(super) fn prepare_draft_file(&self, draft: &QString, file: &QString, _name: &QString) {
        let key = draft.to_string();
        let id = file.to_string();
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let result = async {
                let attachment = s.engine.editor_file(key.clone(), position(&id)?).await?;
                tokio::task::spawn_blocking(move || {
                    let root = crate::attachment_files::open_root();
                    let dir = hyperbox_sync::private_dir(&root, &Uuid::new_v4().to_string())?;
                    let path = dir.join(hyperbox_sync::safe_name(&attachment.name));
                    let mut output = OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .mode(0o600)
                        .open(&path)?;
                    output.write_all(&attachment.data)?;
                    Ok::<_, std::io::Error>(path)
                })
                .await
                .map_err(|_| Error::Storage("Could not open the attachment.".into()))?
                .map_err(|e| Error::Storage(e.to_string()))
            }
            .await;
            let (path, error) = match result {
                Ok(path) => (path.to_string_lossy().into_owned(), String::new()),
                Err(e) => (String::new(), e.to_string()),
            };
            let _ = qt.queue(move |c| {
                c.draft_file_prepared(
                    QString::from(&key),
                    QString::from(&id),
                    QString::from(&path),
                    QString::from(&error),
                )
            });
        });
    }
}
