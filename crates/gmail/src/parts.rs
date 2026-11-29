//! Finds a MIME part in Gmail's `format=full` tree by its part path.
//!
//! A part path is the IMAP section number (RFC 3501 §6.4.5), as in
//! [`AttachmentInfo::part`](hyperbox_core::contract::model::AttachmentInfo): numbers from 1,
//! one per level of `multipart/*` (`"2.1"` is the first child of the second child). A message
//! that is not multipart has one part, `"1"`. The children of a `message/rfc822` part are the
//! parts of the message inside it.
//!
//! Gmail numbers its `partId`s from 0, so this walks the tree by position, not by `partId`.

use crate::wire::Part;

pub fn find<'a>(root: &'a Part, path: &str) -> Option<&'a Part> {
    let mut node = root;
    // `node` is the root of a message: when it is not multipart, its one part is "1".
    let mut message_root = true;
    for step in path.split('.') {
        let n: usize = step.parse().ok().filter(|&n| n > 0)?;
        if let Some(inner) = inner_message(node) {
            node = inner;
            message_root = true;
        }
        if node.parts.is_empty() {
            if n != 1 || !message_root {
                return None;
            }
        } else {
            node = node.parts.get(n - 1)?;
        }
        message_root = false;
    }
    Some(node)
}

/// For a `message/rfc822` part, the root of the message inside it (Gmail gives it as the one
/// child).
fn inner_message(node: &Part) -> Option<&Part> {
    match node.parts.as_slice() {
        [inner] if node.mime_type.eq_ignore_ascii_case("message/rfc822") => Some(inner),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(mime: &str, parts: Vec<Part>) -> Part {
        Part {
            mime_type: mime.into(),
            parts,
            ..Part::default()
        }
    }

    fn leaf(mime: &str) -> Part {
        part(mime, vec![])
    }

    /// multipart/mixed
    ///   1   multipart/alternative
    ///   1.1   text/plain
    ///   1.2   text/html
    ///   2   application/pdf
    ///   3   message/rfc822 → multipart/mixed
    ///   3.1   text/plain
    ///   3.2   image/png
    fn tree() -> Part {
        part(
            "multipart/mixed",
            vec![
                part(
                    "multipart/alternative",
                    vec![leaf("text/plain"), leaf("text/html")],
                ),
                leaf("application/pdf"),
                part(
                    "message/rfc822",
                    vec![part(
                        "multipart/mixed",
                        vec![leaf("text/plain"), leaf("image/png")],
                    )],
                ),
            ],
        )
    }

    fn mime_at(root: &Part, path: &str) -> Option<String> {
        find(root, path).map(|p| p.mime_type.clone())
    }

    #[test]
    fn walks_imap_part_paths() {
        let t = tree();
        assert_eq!(mime_at(&t, "1").as_deref(), Some("multipart/alternative"));
        assert_eq!(mime_at(&t, "1.2").as_deref(), Some("text/html"));
        assert_eq!(mime_at(&t, "2").as_deref(), Some("application/pdf"));
        assert_eq!(mime_at(&t, "3").as_deref(), Some("message/rfc822"));
        assert_eq!(mime_at(&t, "3.2").as_deref(), Some("image/png"));
    }

    #[test]
    fn single_part_message_has_part_one() {
        let t = leaf("text/plain");
        assert_eq!(mime_at(&t, "1").as_deref(), Some("text/plain"));
        assert_eq!(mime_at(&t, "2"), None);
        assert_eq!(mime_at(&t, "1.1"), None);
    }

    #[test]
    fn bad_paths_find_nothing() {
        let t = tree();
        for path in ["", "0", "4", "2.1", "1.3", "a", "1..1", "-1"] {
            assert_eq!(mime_at(&t, path), None, "{path:?}");
        }
    }
}
