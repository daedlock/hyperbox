//! Mail as the UI shows it, made from the store's data: sender names, "to you, Omar", the
//! Folder chips of a thread, and plain-text bodies as blocks (`plain`). Pure functions; times and sizes are formatted in
//! QML (`Format`), with the locale.

use hyperbox_core::contract::model::{
    Account, Address, Folder, FolderRole, MessageBody, MessageMeta, Timestamp,
};
use hyperbox_core::contract::source::DraftMirror;
use hyperbox_sync::{OutboxId, OutboxPreview};
use serde::Serialize;

use crate::plain::Block;

/// A thread opened in the reader.
#[derive(Debug, Serialize, PartialEq)]
pub struct Reader {
    pub subject: String,
    pub account: AccountView,
    /// The Folders the thread is in, without system roles (Sent, Drafts, All, Starred,
    /// Important): what the header chips show.
    pub folders: Vec<String>,
    /// Oldest first.
    pub messages: Vec<MessageView>,
    /// A "Remind me if no reply" reminder fired for the thread: the header says "No reply yet".
    #[serde(rename = "noReply")]
    pub no_reply: bool,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct AccountView {
    pub id: i64,
    pub name: String,
    pub address: String,
    pub tone: u8,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct MessageView {
    pub id: i64,
    /// The sender's name, or "You" for the Account's own address.
    pub from: String,
    pub sender: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    /// Only the sender's copy has Bcc recipients.
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    pub can_reply_all: bool,
    /// Came through a mailing list that people can post to: Reply to list.
    pub can_reply_list: bool,
    pub message_id: Option<String>,
    pub account_name: String,
    pub folders: Vec<String>,
    /// Who "Always from …" allows for this sender (`html::images_from`): a domain, or an address
    /// at a public mail domain.
    pub images_from: String,
    pub to_line: String,
    /// Unix seconds.
    pub date: Timestamp,
    /// Bytes, as the server counts them ("Loading message · 4.2 MB").
    pub size: u64,
    pub snippet: String,
    /// The plain text as blocks, for the quote of a reply; empty for HTML mail.
    pub body: Vec<Block>,
    /// The reader shows the body in a web view (`ThreadReader.html`): the HTML part, or else the
    /// text part, as Geary does (docs/adr/0015). `false` only for a body with no text.
    pub html: bool,
    /// The page is the text part (`html::text_document`): it sits on the card, in its colors.
    pub plain: bool,
    /// The HTML part loads remote content, which stays blocked until the user allows it.
    pub remote_content: bool,
    pub attachments: Vec<AttachmentView>,
    pub unread: bool,
    pub starred: bool,
    /// The body is still on its way (contract v8): the card shows the loading box (artboard
    /// ReadLoading).
    pub loading: bool,
    /// An unsent draft (the draft flag, or a message in Drafts): the reader marks it as a draft
    /// (artboard ThreadDraft).
    pub draft: bool,
    /// The local draft that this message is the server copy of (`DraftMirror::key_in`): the
    /// reader shows that draft once, as its line or its open box, not as this card too.
    pub draft_key: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct AttachmentView {
    /// The MIME part, for open and save.
    pub part: String,
    pub name: String,
    /// Bytes.
    pub size: u64,
    pub image: bool,
    /// The declared MIME type (the previewer checks it against the bytes).
    pub mime_type: String,
}

/// Folder roles that say how mail got somewhere, not where a thread lives.
const HIDDEN_ROLES: [FolderRole; 5] = [
    FolderRole::Sent,
    FolderRole::Drafts,
    FolderRole::All,
    FolderRole::Starred,
    FolderRole::Important,
];

/// The reader of a thread in `account`, whose Folders are `folders`.
pub fn reader(
    thread: &[(MessageMeta, MessageBody)],
    account: &Account,
    folders: &[Folder],
    own: &[&str],
) -> Reader {
    // Gmail can keep the draft flag in Trash. Do not offer a discarded reply as a
    // draft or as a message to answer. Keep a draft-only thread readable.
    let has_reply_target = thread.iter().any(|(meta, _)| !is_draft(meta, folders));
    let discarded = |meta: &MessageMeta| {
        has_reply_target
            && meta.flags.draft
            && has_role(meta, folders, FolderRole::Trash)
            && !has_role(meta, folders, FolderRole::Drafts)
    };
    let mut shown: Vec<&Folder> = folders
        .iter()
        .filter(|f| f.role.is_none_or(|r| !HIDDEN_ROLES.contains(&r)))
        .filter(|f| thread.iter().any(|(m, _)| m.folders.contains(&f.id)))
        .collect();
    // The Inbox first, then by name.
    shown.sort_by_key(|f| (f.role != Some(FolderRole::Inbox), f.name.to_lowercase()));
    Reader {
        subject: thread
            .first()
            .map(|(m, _)| m.subject.clone())
            .unwrap_or_default(),
        account: AccountView {
            id: account.id.0,
            name: account.name.clone(),
            address: account.address.clone(),
            tone: account.tone,
        },
        folders: shown.into_iter().map(|f| f.name.clone()).collect(),
        messages: thread
            .iter()
            .filter(|(meta, _)| !discarded(meta))
            .map(|(meta, body)| message_view(meta, body, account, folders, own))
            .collect(),
        no_reply: false,
    }
}

fn has_role(meta: &MessageMeta, folders: &[Folder], role: FolderRole) -> bool {
    folders
        .iter()
        .any(|f| f.role == Some(role) && meta.folders.contains(&f.id))
}

fn is_draft(meta: &MessageMeta, folders: &[Folder]) -> bool {
    meta.flags.draft || has_role(meta, folders, FolderRole::Drafts)
}

/// The person's own Message while it leaves, as the reader shows it, from its Outbox preview: under
/// its pending id, read, and in no Folder yet. Its card reads as the card of the server's copy.
pub fn pending_view(
    outbox: OutboxId,
    preview: &OutboxPreview,
    account: &Account,
    own: &[&str],
) -> MessageView {
    let meta = crate::outbox::pending_meta(outbox, preview.meta.clone());
    message_view(&meta, &preview.body, account, &[], own)
}

/// One Message of `account` as the reader shows it; `folders` are the Account's.
pub fn message_view(
    meta: &MessageMeta,
    body: &MessageBody,
    account: &Account,
    folders: &[Folder],
    own: &[&str],
) -> MessageView {
    let html = crate::html::shows_html(body);
    let plain = !html && crate::html::renders(body);
    let draft = is_draft(meta, folders);
    MessageView {
        id: meta.id.0,
        from: if is_own(&meta.from, account) {
            "You".into()
        } else {
            display_name(&meta.from)
        },
        sender: meta.from.clone(),
        to: meta.to.clone(),
        cc: meta.cc.clone(),
        bcc: meta.bcc.clone(),
        reply_to: meta.reply_to.clone(),
        can_reply_all: crate::compose::can_reply_all(meta, own),
        can_reply_list: crate::compose::list_address(meta, own).is_some(),
        message_id: meta.message_id.clone(),
        account_name: account.name.clone(),
        folders: folders
            .iter()
            .filter(|f| {
                meta.folders.contains(&f.id)
                    && !matches!(
                        f.role,
                        Some(FolderRole::All | FolderRole::Important | FolderRole::Starred)
                    )
            })
            .map(|f| f.name.clone())
            .collect(),
        images_from: crate::html::images_from(&meta.from.email),
        to_line: to_line(meta, account),
        date: meta.date,
        size: meta.size,
        snippet: meta.snippet.clone(),
        body: if html { Vec::new() } else { text_blocks(body) },
        html: html || plain,
        plain,
        remote_content: html
            && body
                .html
                .as_deref()
                .is_some_and(crate::html::has_remote_content),
        attachments: meta
            .attachments
            .iter()
            .filter(|a| !a.inline)
            .map(|a| AttachmentView {
                part: a.part.clone(),
                name: a.name.clone(),
                size: a.size,
                image: a.mime_type.starts_with("image/"),
                mime_type: a.mime_type.clone(),
            })
            .collect(),
        unread: !meta.flags.seen,
        starred: meta.flags.starred,
        loading: body.missing,
        draft,
        draft_key: meta
            .message_id
            .as_deref()
            .filter(|_| draft)
            .and_then(DraftMirror::key_in)
            .map(str::to_owned),
    }
}

/// A sender as a list row shows it: the name, else the address before the @.
pub fn display_name(address: &Address) -> String {
    match &address.name {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => local_part(&address.email).to_string(),
    }
}

/// "to you, Omar": every To and Cc recipient, "you" for the Account's own address, others by
/// first name.
pub fn to_line(meta: &MessageMeta, account: &Account) -> String {
    let names: Vec<String> = meta
        .to
        .iter()
        .chain(&meta.cc)
        .map(|a| {
            if is_own(a, account) {
                "you".to_string()
            } else {
                first_name(a)
            }
        })
        .collect();
    if names.is_empty() {
        String::new()
    } else {
        format!("to {}", names.join(", "))
    }
}

/// The plain-text body as blocks. A message with only an HTML part shows that part in a web
/// view; this is for the rest.
fn text_blocks(body: &MessageBody) -> Vec<Block> {
    body.text
        .as_deref()
        .map(crate::plain::blocks)
        .unwrap_or_default()
}

/// The Account's own address or one of its aliases.
fn is_own(address: &Address, account: &Account) -> bool {
    address.email.trim().eq_ignore_ascii_case(&account.address)
        || account
            .identities
            .iter()
            .any(|i| address.email.trim().eq_ignore_ascii_case(&i.address.email))
}

fn first_name(address: &Address) -> String {
    let name = display_name(address);
    name.split_whitespace().next().unwrap_or(&name).to_string()
}

fn local_part(email: &str) -> &str {
    email.split('@').next().unwrap_or(email)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_core::contract::model::{AccountId, AttachmentInfo, Flags, FolderId, MessageId};

    fn account() -> Account {
        Account {
            id: AccountId(1),
            ..crate::service::gmail_api_account("me@example.com", "Gmail", 1)
        }
    }

    fn person(name: Option<&str>, email: &str) -> Address {
        Address {
            name: name.map(Into::into),
            email: email.into(),
        }
    }

    fn message(from: Address, to: Vec<Address>, folders: Vec<FolderId>) -> MessageMeta {
        MessageMeta {
            id: MessageId(7),
            account: AccountId(1),
            remote_id: "r".into(),
            message_id: None,
            in_reply_to: None,
            references: vec![],
            provider_thread: None,
            subject: "Flight change".into(),
            from,
            reply_to: vec![],
            to,
            cc: vec![],
            bcc: vec![],
            date: 100,
            snippet: "s".into(),
            flags: Flags::default(),
            folders,
            attachments: vec![],
            automated: false,
            list_post: None,
            size: 0,
        }
    }

    fn folder(id: i64, name: &str, role: Option<FolderRole>) -> Folder {
        Folder {
            id: FolderId(id),
            account: AccountId(1),
            remote_id: name.into(),
            name: name.into(),
            role,
        }
    }

    #[test]
    fn senders_and_recipients_read_as_people_say_them() {
        let lina = person(Some("Lina Haddad"), "lina@example.com");
        let omar = person(Some("Omar Farouk"), "omar@example.org");
        let me = person(None, "Me@Example.com");
        let m = message(lina.clone(), vec![me.clone(), omar], vec![]);
        assert_eq!(to_line(&m, &account()), "to you, Omar");
        assert_eq!(display_name(&lina), "Lina Haddad");
        assert_eq!(
            display_name(&person(None, "noreply@github.example.com")),
            "noreply"
        );
        let reply = message(me, vec![lina], vec![]);
        let view = reader(
            &[(reply, MessageBody::default())],
            &account(),
            &[],
            &[&account().address],
        );
        assert_eq!(view.messages[0].from, "You");
        assert_eq!(view.messages[0].to_line, "to Lina");
    }

    #[test]
    fn folder_chips_leave_out_system_roles_and_start_with_the_inbox() {
        let folders = [
            folder(1, "Travel", None),
            folder(2, "Sent", Some(FolderRole::Sent)),
            folder(3, "Inbox", Some(FolderRole::Inbox)),
            folder(4, "Unused", None),
        ];
        let lina = person(Some("Lina"), "lina@example.com");
        let thread = [
            (
                message(lina.clone(), vec![], vec![FolderId(3), FolderId(1)]),
                MessageBody::default(),
            ),
            (
                message(lina, vec![], vec![FolderId(2), FolderId(1)]),
                MessageBody::default(),
            ),
        ];
        assert_eq!(
            reader(&thread, &account(), &folders, &[&account().address]).folders,
            ["Inbox", "Travel"]
        );
    }

    #[test]
    fn drafts_are_marked_and_name_the_local_draft_they_copy() {
        let me = person(None, "me@example.com");
        let lina = person(Some("Lina"), "lina@example.com");
        let folders = [
            folder(1, "Inbox", Some(FolderRole::Inbox)),
            folder(2, "Drafts", Some(FolderRole::Drafts)),
        ];
        let received = MessageMeta {
            message_id: Some(DraftMirror::message_id_of("not-a-draft")),
            ..message(lina.clone(), vec![me.clone()], vec![FolderId(1)])
        };
        let flagged = MessageMeta {
            id: MessageId(8),
            message_id: Some(DraftMirror::message_id_of("k1")),
            flags: Flags {
                draft: true,
                ..Flags::default()
            },
            ..message(me.clone(), vec![lina.clone()], vec![])
        };
        let foreign = MessageMeta {
            id: MessageId(9),
            message_id: Some("<abc@mail.example.com>".into()),
            ..message(me, vec![lina], vec![FolderId(2)])
        };
        let thread = [
            (received, MessageBody::default()),
            (flagged, MessageBody::default()),
            (foreign, MessageBody::default()),
        ];
        let view = reader(&thread, &account(), &folders, &[&account().address]);
        let marks: Vec<_> = view
            .messages
            .iter()
            .map(|m| (m.draft, m.draft_key.as_deref()))
            .collect();
        // A received message with a draft-like Message-ID is no draft; a draft written in
        // another app (in Drafts, its own Message-ID) is a draft of no local draft.
        assert_eq!(marks, [(false, None), (true, Some("k1")), (true, None)]);
    }

    #[test]
    fn a_discarded_draft_does_not_hide_the_reply_bar_or_become_its_target() {
        let folders = [
            folder(1, "Inbox", Some(FolderRole::Inbox)),
            folder(2, "Drafts", Some(FolderRole::Drafts)),
            folder(3, "Bin", Some(FolderRole::Trash)),
        ];
        let me = person(None, "me@example.com");
        let lina = person(Some("Lina"), "lina@example.com");
        let received = message(lina.clone(), vec![me.clone()], vec![FolderId(1)]);
        let mut reply = message(me, vec![lina], vec![FolderId(3)]);
        reply.id = MessageId(8);
        reply.flags.draft = true;
        let mut thread = [
            (received, MessageBody::default()),
            (reply, MessageBody::default()),
        ];
        let cards = |thread: &[_]| {
            reader(thread, &account(), &folders, &["me@example.com"])
                .messages
                .into_iter()
                .map(|m| (m.id, m.draft))
                .collect::<Vec<_>>()
        };
        assert_eq!(cards(&thread), [(7, false)]);
        // Keep the only card of a thread with no sent or received mail.
        assert_eq!(cards(&thread[1..]), [(8, true)]);

        // Ordinary mail in Trash is still readable. A draft still in Drafts can be opened.
        thread[1].0.flags.draft = false;
        assert_eq!(cards(&thread), [(7, false), (8, false)]);
        thread[1].0.flags.draft = true;
        thread[1].0.folders.push(FolderId(2));
        assert_eq!(cards(&thread), [(7, false), (8, true)]);
    }

    /// A Message's view alone is its card in its thread: the card of a Message that is not stored
    /// yet can be compared with the card of its stored copy.
    #[test]
    fn a_message_alone_reads_as_its_card_in_the_thread() {
        let me = person(None, "me@example.com");
        let lina = person(Some("Lina Haddad"), "lina@example.com");
        let folders = [
            folder(1, "Inbox", Some(FolderRole::Inbox)),
            folder(2, "Sent", Some(FolderRole::Sent)),
            folder(3, "Drafts", Some(FolderRole::Drafts)),
            folder(4, "Travel", None),
        ];
        let received = MessageMeta {
            attachments: vec![AttachmentInfo {
                name: "itinerary.pdf".into(),
                mime_type: "application/pdf".into(),
                size: 86016,
                part: "2".into(),
                inline: false,
            }],
            ..message(
                lina.clone(),
                vec![me.clone()],
                vec![FolderId(1), FolderId(4)],
            )
        };
        let sent = MessageMeta {
            id: MessageId(8),
            flags: Flags {
                seen: true,
                ..Flags::default()
            },
            ..message(me.clone(), vec![lina.clone()], vec![FolderId(2)])
        };
        let drafted = MessageMeta {
            id: MessageId(9),
            message_id: Some(DraftMirror::message_id_of("k1")),
            ..message(me, vec![lina], vec![FolderId(3)])
        };
        let thread = [
            (
                received,
                MessageBody {
                    text: Some("Hi".into()),
                    html: Some("<p>Hi <img src=\"https://cdn.example.com/a.png\"></p>".into()),
                    missing: false,
                },
            ),
            (
                sent,
                MessageBody {
                    text: Some("Thanks!\n\nSee you".into()),
                    html: None,
                    missing: false,
                },
            ),
            (
                drafted,
                MessageBody {
                    missing: true,
                    ..MessageBody::default()
                },
            ),
        ];
        let account = account();
        let own = [account.address.as_str()];
        let view = reader(&thread, &account, &folders, &own);
        for (n, (meta, body)) in thread.iter().enumerate() {
            assert_eq!(
                message_view(meta, body, &account, &folders, &own),
                view.messages[n],
                "message {n}"
            );
        }
    }

    #[test]
    fn text_only_mail_shows_its_text_as_blocks() {
        let lina = person(Some("Lina"), "lina@example.com");
        let body = MessageBody {
            text: Some("Hi! Quick heads-up:\r\nthe flight moved.\r\n\r\nLina\n".into()),
            html: None,
            missing: false,
        };
        let view = reader(
            &[(message(lina, vec![], vec![]), body)],
            &account(),
            &[],
            &[&account().address],
        );
        let texts: Vec<_> = view.messages[0]
            .body
            .iter()
            .map(|b| b.text.as_str())
            .collect();
        assert_eq!(texts, ["Hi! Quick heads-up:<br>the flight moved.", "Lina"]);
        // ADR 0015: plain text shows in the web view too.
        assert!(view.messages[0].html && view.messages[0].plain);
        assert!(text_blocks(&MessageBody::default()).is_empty());
    }

    #[test]
    fn html_mail_has_no_paragraphs_and_says_when_it_loads_remote_content() {
        let lina = person(Some("Lina"), "Lina@Example.com");
        let body = |html: &str| MessageBody {
            text: Some("Hi".into()),
            html: Some(html.into()),
            missing: false,
        };
        let thread = [
            // Even HTML that only wraps the text shows as HTML (owner decision 2026-11-11).
            (message(lina.clone(), vec![], vec![]), body("<div>Hi</div>")),
            (
                message(lina.clone(), vec![], vec![]),
                body("<p><b>Hi</b></p>"),
            ),
            (
                message(lina, vec![], vec![]),
                body("<img src=\"https://cdn.example.com/a.png\">"),
            ),
        ];
        let view = reader(&thread, &account(), &[], &[&account().address]);
        let shown: Vec<_> = view
            .messages
            .iter()
            .map(|m| (m.html, m.remote_content, m.body.len()))
            .collect();
        assert_eq!(shown, [(true, false, 0), (true, false, 0), (true, true, 0)]);
        assert_eq!(view.messages[0].images_from, "example.com");
    }

    #[test]
    fn inline_parts_are_not_listed_as_attachments() {
        let mut m = message(person(None, "a@example.com"), vec![], vec![]);
        m.attachments = vec![
            AttachmentInfo {
                name: "itinerary.pdf".into(),
                mime_type: "application/pdf".into(),
                size: 86016,
                part: "2".into(),
                inline: false,
            },
            AttachmentInfo {
                name: "logo.png".into(),
                mime_type: "image/png".into(),
                size: 900,
                part: "1.2".into(),
                inline: true,
            },
        ];
        let view = reader(
            &[(m, MessageBody::default())],
            &account(),
            &[],
            &[&account().address],
        );
        assert_eq!(
            view.messages[0].attachments,
            [AttachmentView {
                part: "2".into(),
                name: "itinerary.pdf".into(),
                size: 86016,
                image: false,
                mime_type: "application/pdf".into(),
            }]
        );
    }
}
