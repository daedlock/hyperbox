//! The LIST answer as Folders: SPECIAL-USE roles (RFC 6154), common and localized names when
//! the server gives none, and names people can read (modified UTF-7, RFC 3501 5.1.3).

use std::collections::HashSet;

use hyperbox_core::contract::model::FolderRole;
use hyperbox_core::contract::source::RemoteFolder;
use hyperbox_core::folder_names;
use imap_proto::NameAttribute;

use crate::session::Listed;

/// The selectable mailboxes, INBOX first, then in the server's order. `\Noselect` and
/// `\NonExistent` mailboxes hold no mail and are skipped. Names give a role only when no
/// mailbox has that role from the server (`folder_names`).
pub(crate) fn folders(listed: Vec<Listed>) -> Vec<RemoteFolder> {
    let top: HashSet<String> = listed
        .iter()
        .filter(|l| top_level(&l.path, l.delimiter.as_deref()))
        .map(|l| l.path.clone())
        .collect();
    let mut folders = server_folders(listed);
    folder_names::assign_roles(&mut folders, |f| top.contains(&f.remote_id));
    folders
}

/// A mailbox at the top of the account: no parent, or right under INBOX (servers such as
/// Courier and Cyrus keep every folder there: `INBOX.Archiv`).
fn top_level(path: &str, delimiter: Option<&str>) -> bool {
    let Some(d) = delimiter.filter(|d| !d.is_empty()) else {
        return true;
    };
    match path.split_once(d) {
        None => true,
        Some((parent, rest)) => parent.eq_ignore_ascii_case("INBOX") && !rest.contains(d),
    }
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

    /// Yandex: SPECIAL-USE on Sent and Spam, none on its archive, the names in modified
    /// UTF-7. The archive gets its role from the decoded name.
    #[test]
    fn a_localized_name_gives_a_role_only_the_server_did_not() {
        let list = vec![
            listed("INBOX", vec![]),
            listed(
                "&BB4EQgQ,BEAEMAQyBDsENQQ9BD0ESwQ1-",
                vec![NameAttribute::Sent],
            ),
            listed("&BCEEPwQwBDw-", vec![NameAttribute::Junk]),
            listed("&BBAEQARFBDgEMg-", vec![]),
        ];
        let roles: Vec<_> = folders(list)
            .into_iter()
            .map(|f| (f.name, f.role))
            .collect();
        assert_eq!(
            roles,
            [
                ("Inbox".into(), Some(FolderRole::Inbox)),
                ("Отправленные".into(), Some(FolderRole::Sent)),
                ("Спам".into(), Some(FolderRole::Spam)),
                ("Архив".into(), Some(FolderRole::Archive)),
            ]
        );

        // The same server with an Archive mark elsewhere: "Архив" stays a plain folder.
        let list = vec![
            listed("INBOX", vec![]),
            listed("Archive", vec![NameAttribute::Archive]),
            listed("&BBAEQARFBDgEMg-", vec![]),
        ];
        let roles: Vec<_> = folders(list).into_iter().map(|f| f.role).collect();
        assert_eq!(
            roles,
            [Some(FolderRole::Inbox), Some(FolderRole::Archive), None]
        );

        // Under INBOX (Courier, Cyrus) a name counts; inside a person's own folder it does not.
        let dotted = |path: &str| Listed {
            path: path.into(),
            delimiter: Some(".".into()),
            attributes: vec![],
        };
        let list = vec![
            dotted("INBOX"),
            dotted("INBOX.Work.Archiv"),
            dotted("INBOX.Gesendet"),
            dotted("INBOX.Archiv"),
        ];
        let roles: Vec<_> = folders(list)
            .into_iter()
            .map(|f| (f.remote_id, f.role))
            .collect();
        assert_eq!(
            roles,
            [
                ("INBOX".to_owned(), Some(FolderRole::Inbox)),
                ("INBOX.Work.Archiv".to_owned(), None),
                ("INBOX.Gesendet".to_owned(), Some(FolderRole::Sent)),
                ("INBOX.Archiv".to_owned(), Some(FolderRole::Archive)),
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
