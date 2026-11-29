//! The LIST answer as Folders: SPECIAL-USE roles (RFC 6154), common names when the server
//! gives none, and names people can read (modified UTF-7, RFC 3501 5.1.3).

use hyperbox_core::contract::model::FolderRole;
use hyperbox_core::contract::source::RemoteFolder;
use imap_proto::NameAttribute;

use crate::session::Listed;

/// The selectable mailboxes, INBOX first, then in the server's order. `\Noselect` and
/// `\NonExistent` mailboxes hold no mail and are skipped.
pub(crate) fn folders(listed: Vec<Listed>) -> Vec<RemoteFolder> {
    let mut folders = server_folders(listed);
    // Common names give a role only when no mailbox has that role from the server.
    for i in 0..folders.len() {
        if folders[i].role.is_none()
            && let Some(role) = role_by_name(&folders[i].name)
            && !folders.iter().any(|f| f.role == Some(role))
        {
            folders[i].role = Some(role);
        }
    }
    folders
}

pub(crate) fn server_folders(listed: Vec<Listed>) -> Vec<RemoteFolder> {
    let mut folders: Vec<RemoteFolder> = listed
        .into_iter()
        .filter(|l| !l.attributes.iter().any(no_mail))
        .map(|l| {
            let special = l.attributes.iter().find_map(special_use);
            let role = special.or_else(|| {
                l.path
                    .eq_ignore_ascii_case("INBOX")
                    .then_some(FolderRole::Inbox)
            });
            let name = display_name(&l.path, l.delimiter.as_deref());
            RemoteFolder {
                remote_id: l.path,
                name,
                role,
            }
        })
        .collect();
    folders.sort_by_key(|f| f.role != Some(FolderRole::Inbox));
    folders
}

fn no_mail(attribute: &NameAttribute<'_>) -> bool {
    match attribute {
        NameAttribute::NoSelect => true,
        NameAttribute::Extension(e) => e.eq_ignore_ascii_case("\\NonExistent"),
        _ => false,
    }
}

fn special_use(attribute: &NameAttribute<'_>) -> Option<FolderRole> {
    Some(match attribute {
        NameAttribute::All => FolderRole::All,
        NameAttribute::Archive => FolderRole::Archive,
        NameAttribute::Drafts => FolderRole::Drafts,
        NameAttribute::Flagged => FolderRole::Starred,
        NameAttribute::Junk => FolderRole::Spam,
        NameAttribute::Sent => FolderRole::Sent,
        NameAttribute::Trash => FolderRole::Trash,
        NameAttribute::Extension(e) if e.eq_ignore_ascii_case("\\Important") => {
            FolderRole::Important
        }
        _ => return None,
    })
}

/// Names that common servers and clients use (Dovecot, Courier, Exchange, Thunderbird).
fn role_by_name(name: &str) -> Option<FolderRole> {
    let name = name.to_lowercase();
    Some(match name.as_str() {
        "sent" | "sent items" | "sent messages" | "sent mail" => FolderRole::Sent,
        "drafts" | "draft" => FolderRole::Drafts,
        "trash" | "deleted items" | "deleted messages" | "bin" => FolderRole::Trash,
        "junk" | "spam" | "junk e-mail" | "junk email" | "bulk mail" => FolderRole::Spam,
        "archive" | "archives" => FolderRole::Archive,
        "all mail" => FolderRole::All,
        "starred" | "flagged" => FolderRole::Starred,
        _ => return None,
    })
}

/// The last level of the path, decoded; INBOX shows as "Inbox".
fn display_name(path: &str, delimiter: Option<&str>) -> String {
    if path.eq_ignore_ascii_case("INBOX") {
        return "Inbox".into();
    }
    let leaf = match delimiter.filter(|d| !d.is_empty()) {
        Some(d) => path.rsplit(d).next().unwrap_or(path),
        None => path,
    };
    decode_utf7(leaf).unwrap_or_else(|| leaf.to_owned())
}

/// Modified UTF-7: `&` starts base64 of UTF-16BE (with `,` for `/`), `-` ends it, `&-` is `&`.
/// `None` when the text is not valid modified UTF-7.
pub(crate) fn decode_utf7(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after.find('-')?;
        let encoded = &after[..end];
        if encoded.is_empty() {
            out.push('&');
        } else {
            let bytes = decode_base64_unpadded(&encoded.replace(',', "/"))?;
            let (pairs, remainder) = bytes.as_chunks::<2>();
            if !remainder.is_empty() {
                return None;
            }
            let units: Vec<u16> = pairs.iter().copied().map(u16::from_be_bytes).collect();
            out.push_str(&String::from_utf16(&units).ok()?);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn decode_base64_unpadded(text: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD_NO_PAD;
    STANDARD_NO_PAD.decode(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(path: &str, attributes: Vec<NameAttribute<'static>>) -> Listed {
        Listed {
            path: path.into(),
            delimiter: Some("/".into()),
            attributes,
        }
    }

    #[test]
    fn maps_special_use_then_common_names() {
        let list = vec![
            listed("Archive", vec![]),
            listed("INBOX", vec![]),
            listed("Sent Items", vec![]),
            listed("Mail Sent", vec![NameAttribute::Sent]),
            listed("Trash", vec![]),
            listed("[Gmail]", vec![NameAttribute::NoSelect]),
            listed("Work/Travel", vec![]),
            listed(
                "Junk",
                vec![NameAttribute::Extension("\\HasNoChildren".into())],
            ),
        ];
        let folders = folders(list);
        let roles: Vec<_> = folders
            .iter()
            .map(|f| (f.remote_id.as_str(), f.name.as_str(), f.role))
            .collect();
        assert_eq!(
            roles,
            [
                ("INBOX", "Inbox", Some(FolderRole::Inbox)),
                ("Archive", "Archive", Some(FolderRole::Archive)),
                // The server named "Mail Sent" as \Sent, so "Sent Items" is a plain Folder.
                ("Sent Items", "Sent Items", None),
                ("Mail Sent", "Mail Sent", Some(FolderRole::Sent)),
                ("Trash", "Trash", Some(FolderRole::Trash)),
                ("Work/Travel", "Travel", None),
                ("Junk", "Junk", Some(FolderRole::Spam)),
            ]
        );
    }

    #[test]
    fn survives_garbage_names() {
        for input in crate::fuzz::inputs(b"&-,+/AZaz09 \xc3\xa9", 5000) {
            let _ = decode_utf7(&String::from_utf8_lossy(&input));
        }
    }

    #[test]
    fn decodes_modified_utf7() {
        assert_eq!(decode_utf7("Entw&APw-rfe").as_deref(), Some("Entwürfe"));
        assert_eq!(decode_utf7("&ZeVnLIqe-").as_deref(), Some("日本語"));
        assert_eq!(decode_utf7("Tom &- Jerry").as_deref(), Some("Tom & Jerry"));
        assert_eq!(decode_utf7("bad &AP"), None);
    }
}
