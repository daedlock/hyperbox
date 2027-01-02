//! Mail as the UI shows it, made from the store's data: sender names, "to you, Omar", the
//! Folder chips of a thread, and plain-text bodies as blocks (`plain`). Pure functions; times and sizes are formatted in
//! QML (`Format`), with the locale.

use hyperbox_core::contract::model::{
    Account, Address, Folder, FolderId, FolderRole, MessageBody, MessageMeta, Timestamp,
};
use hyperbox_core::contract::source::DraftMirror;
use hyperbox_core::folder_path::Paths;
use hyperbox_providers::Labels;
use hyperbox_sync::{OutboxId, OutboxPreview};
use serde::Serialize;

use crate::menu_actions::{destination, provider};
use crate::plain::Block;

/// A thread opened in the reader.
#[derive(Debug, Serialize, PartialEq)]
pub struct Reader {
    pub subject: String,
    pub account: AccountView,
    /// The Folders the thread is in, without system roles (Sent, Drafts, All, Starred,
    /// Important): what the header chips show.
    pub folders: Vec<Chip>,
    /// Whether the thread can get one more Folder: its Account keeps a message in several ones.
    #[serde(rename = "canAdd")]
    pub can_add: bool,
    /// Who holds the Account's mail, for people.
    pub provider: String,
    /// Oldest first.
    pub messages: Vec<MessageView>,
    /// A "Remind me if no reply" reminder fired for the thread: the header says "No reply yet".
    #[serde(rename = "noReply")]
    pub no_reply: bool,
}

/// A Folder of the thread in the reader's header.
#[derive(Debug, Serialize, PartialEq)]
pub struct Chip {
    pub id: i64,
    /// The names in its path, its own as the last.
    pub path: Vec<String>,
    /// What a sentence calls it: its own name, or its path when another Folder has the same name.
    pub name: String,
    pub role: &'static str,
    pub removal: Removal,
}

/// Whether the person can take the thread out of a Folder.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Removal {
    Offered,
    /// No: a message would be in no Folder, and the server keeps each one in a Folder.
    Last,
    /// The header offers none: the Account keeps a message in one Folder, the thread is in Trash
    /// or Spam, or the person may only read the Folder.
    None,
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

/// The Folders of the thread that its header shows: the Inbox first, then the others with a role,
/// then by path.
fn chips(
    thread: &[(MessageMeta, MessageBody)],
    account: &Account,
    folders: &[Folder],
    can_change: bool,
) -> Vec<Chip> {
    let paths = Paths::new(folders);
    let mut shown: Vec<&Folder> = folders
        .iter()
        .filter(|f| f.role.is_none_or(|r| !HIDDEN_ROLES.contains(&r)))
        .filter(|f| thread.iter().any(|(m, _)| m.folders.contains(&f.id)))
        .collect();
    shown.sort_by_cached_key(|f| {
        let inbox = f.role == Some(FolderRole::Inbox);
        (!inbox, f.role.is_none(), paths.of(f).to_lowercase())
    });
    let alone = |f: &Folder| thread.iter().any(|(m, _)| m.folders == [f.id]);
    let labels = Labels::of(account);
    let is_label = |id: &FolderId| folders.iter().any(|f| f.id == *id && labels.has(f));
    let bare = || thread.iter().any(|(m, _)| m.folders.iter().all(is_label));
    let only = shown.len() == 1;
    let removal = |f: &Folder| match f.role {
        Some(FolderRole::Trash | FolderRole::Spam) => Removal::None,
        _ if !can_change || !f.rights.remove_mail => Removal::None,
        _ if account.semantics.no_folder => Removal::Offered,
        _ if labels.has(f) && bare() => Removal::Last,
        _ if labels.has(f) => Removal::Offered,
        // An email has one real Folder next to its labels.
        _ if !account.semantics.many_folders => Removal::None,
        // Out of the Inbox is an archive, which gives a message another Folder.
        Some(FolderRole::Inbox) if !only => Removal::Offered,
        Some(FolderRole::Inbox) => Removal::Last,
        _ if alone(f) => Removal::Last,
        _ => Removal::Offered,
    };
    let leaf = |f: &Folder| paths.names(f).last().map(|name| name.to_lowercase());
    let chip = |f: &Folder| {
        let path: Vec<String> = paths.names(f).into_iter().map(str::to_owned).collect();
        let same = folders
            .iter()
            .filter(|other| leaf(other) == leaf(f))
            .count();
        let name = match path.last() {
            Some(own) if same < 2 => own.clone(),
            _ => path.join(" › "),
        };
        Chip {
            id: f.id.0,
            path,
            name,
            role: destination(f, account).unwrap_or_default(),
            removal: removal(f),
        }
    };
    shown.into_iter().map(chip).collect()
}

/// The reader of a thread in `account`, whose Folders are `folders`.
pub fn reader(
    thread: &[(MessageMeta, MessageBody)],
    account: &Account,
    folders: &[Folder],
    own: &[&str],
) -> Reader {
    // Gmail keeps the draft flag and the Draft label in Trash. Do not offer a discarded reply as a
    // draft or as a message to answer. Keep a draft-only thread readable.
    let has_reply_target = thread.iter().any(|(meta, _)| !is_draft(meta, folders));
    let discarded = |meta: &MessageMeta| {
        has_reply_target && is_draft(meta, folders) && has_role(meta, folders, FolderRole::Trash)
    };
    let can_add = hyperbox_sync::filed(thread.iter().map(|(m, _)| m), folders, account).is_some();
    Reader {
        subject: title(thread, folders).unwrap_or_default().to_owned(),
        account: AccountView {
            id: account.id.0,
            name: account.name.clone(),
            address: account.address.clone(),
            tone: account.tone,
        },
        folders: chips(thread, account, folders, can_add),
        can_add,
        provider: provider(account).to_owned(),
        messages: thread
            .iter()
            .filter(|(meta, _)| !discarded(meta))
            .map(|(meta, body)| message_view(meta, body, account, folders, own))
            .collect(),
        no_reply: false,
    }
}

/// The title of a thread, as its row in the list has it: the subject of its oldest message that is
/// not a draft. A thread of drafts has that of the oldest one.
pub fn title<'a>(thread: &'a [(MessageMeta, MessageBody)], folders: &[Folder]) -> Option<&'a str> {
    let sent = thread.iter().find(|(m, _)| !is_draft(m, folders));
    sent.or(thread.first()).map(|(m, _)| m.subject.as_str())
}

fn has_role(meta: &MessageMeta, folders: &[Folder], role: FolderRole) -> bool {
    folders
        .iter()
        .any(|f| f.role == Some(role) && meta.folders.contains(&f.id))
}

/// The draft flag, or a message in Drafts. `folders` are those of its Account.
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
    let paths = Paths::new(folders);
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
            .map(|f| paths.of(f))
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
    first_name_in(&display_name(address)).to_string()
}

/// The first name in `name`, also from "Haddad, Lina", as Outlook writes it. A comma also stands
/// before "Inc." or "PhD": then it is the first word. `Format.firstName` has the same rule.
pub fn first_name_in(name: &str) -> &str {
    const NO_NAME: &str = "inc llc ltd gmbh corp co plc bv nv phd md mba esq jr sr";
    let behind = name.split_once(',').map(|(_, rest)| rest.trim());
    let behind = behind.filter(|rest| {
        let word = rest.replace('.', "").to_lowercase();
        !rest.contains(',') && !NO_NAME.split(' ').any(|known| known == word)
    });
    fn first(part: &str) -> Option<&str> {
        part.split(|c: char| c == ',' || c.is_whitespace())
            .find(|word| !word.is_empty())
    }
    behind.and_then(first).or(first(name)).unwrap_or(name)
}

fn local_part(email: &str) -> &str {
    email.split('@').next().unwrap_or(email)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_core::contract::model::{
        AccountId, AttachmentInfo, Flags, MailSemantics, MessageId, ProfileId,
    };
    use hyperbox_core::contract::source::FolderRights;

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

    #[test]
    fn a_first_name_can_stand_behind_the_comma() {
        for (name, want) in [
            ("Lina Haddad", "Lina"),
            ("Haddad, Lina", "Lina"),
            ("van den Berg, Lina Maria", "Lina"),
            ("Haddad,Lina", "Lina"),
            ("Haddad,", "Haddad"),
            ("Lina Haddad, PhD", "Lina"),
            ("Lina Haddad, PhD, MBA", "Lina"),
            ("Acme, Inc.", "Acme"),
            ("Acme Foods, B.V.", "Acme"),
            (",", ","),
        ] {
            let person = person(Some(name), "x@example.org");
            assert_eq!(first_name(&person), want, "{name}");
        }
        assert_eq!(first_name(&person(None, "lina@example.org")), "lina");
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
            code: None,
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
            parent: None,
            holds_mail: true,
            hidden: false,
            order: None,
            rights: FolderRights::all(),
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
        assert_eq!(chips_of(&thread, &account(), &folders), ["Inbox", "Travel"]);
    }

    /// Each chip as its path, with "!" when the server keeps the thread in it and "-" when the
    /// header offers no removal.
    fn chips_of(
        thread: &[(MessageMeta, MessageBody)],
        account: &Account,
        folders: &[Folder],
    ) -> Vec<String> {
        let view = reader(thread, account, folders, &[&account.address]);
        let sign = |chip: &Chip| match chip.removal {
            Removal::Offered => "",
            Removal::Last => "!",
            Removal::None => "-",
        };
        let chip = |chip: &Chip| format!("{}{}", chip.path.join("/"), sign(chip));
        view.folders.iter().map(chip).collect()
    }

    #[test]
    fn a_chip_says_whether_the_thread_can_leave_its_folder() {
        use FolderRole::{Archive, Inbox, Sent, Spam, Trash};
        let folders = [
            folder(1, "Legal", None),
            folder(2, "Travel", None),
            folder(3, "Inbox", Some(Inbox)),
            folder(4, "Trash", Some(Trash)),
            folder(5, "Sent", Some(Sent)),
            folder(6, "Archive", Some(Archive)),
            folder(7, "Spam", Some(Spam)),
        ];
        let semantics = |many_folders, no_folder| {
            let mut account = account();
            account.semantics.many_folders = many_folders;
            account.semantics.no_folder = no_folder;
            account
        };
        let (labels, jmap, one) = (
            semantics(true, true),
            semantics(true, false),
            semantics(false, false),
        );
        // The folders of each email, and the chips at Gmail, over JMAP and at a server with one folder.
        type Case<'a> = (&'a [&'a [i64]], [&'a [&'a str]; 3]);
        let cases: [Case; 8] = [
            (&[&[1]], [&["Legal"], &["Legal!"], &["Legal-"]]),
            (&[&[3]], [&["Inbox"], &["Inbox!"], &["Inbox-"]]),
            (
                &[&[1, 2]],
                [
                    &["Legal", "Travel"],
                    &["Legal", "Travel"],
                    &["Legal-", "Travel-"],
                ],
            ),
            // One email is only in Legal, the other one only in the Inbox: an archive moves it.
            (
                &[&[1, 6], &[1], &[3]],
                [
                    &["Inbox", "Archive", "Legal"],
                    &["Inbox", "Archive", "Legal!"],
                    &["Inbox-", "Archive-", "Legal-"],
                ],
            ),
            (&[&[1, 5]], [&["Legal"], &["Legal"], &["Legal-"]]),
            (
                &[&[1, 4]],
                [
                    &["Trash-", "Legal-"],
                    &["Trash-", "Legal-"],
                    &["Trash-", "Legal-"],
                ],
            ),
            (&[&[7], &[5]], [&["Spam-"], &["Spam-"], &["Spam-"]]),
            // A new answer to a deleted email.
            (
                &[&[4], &[1, 3]],
                [
                    &["Inbox", "Trash-", "Legal"],
                    &["Inbox", "Trash-", "Legal"],
                    &["Inbox-", "Trash-", "Legal-"],
                ],
            ),
        ];
        for (mail, expected) in cases {
            let lina = person(Some("Lina"), "lina@example.com");
            let message = |ids: &&[i64]| {
                let ids = ids.iter().copied().map(FolderId).collect();
                (message(lina.clone(), vec![], ids), MessageBody::default())
            };
            let thread: Vec<_> = mail.iter().map(message).collect();
            for (account, expected) in [&labels, &jmap, &one].into_iter().zip(expected) {
                assert_eq!(chips_of(&thread, account, &folders), expected, "{mail:?}");
            }
        }
    }

    /// An email at Proton has one folder, which it cannot leave here, and any labels.
    #[test]
    fn only_a_label_has_a_remove_button_at_proton() {
        let at = |id, remote: &str, role| Folder {
            remote_id: remote.to_owned(),
            ..folder(id, remote, role)
        };
        let folders = [
            at(1, "INBOX", Some(FolderRole::Inbox)),
            at(2, "Folders/Travel", None),
            at(3, "Labels/Blue", None),
            at(4, "Labels/Red", None),
            at(5, "Trash", Some(FolderRole::Trash)),
        ];
        let plain = Account {
            semantics: MailSemantics::folders(),
            ..account()
        };
        let proton = Account {
            profile: ProfileId::Proton,
            ..plain.clone()
        };
        let lina = person(Some("Lina"), "lina@example.com");
        let signs = |mail: &[&[i64]], account: &Account| -> String {
            let message = |ids: &&[i64]| {
                let ids = ids.iter().copied().map(FolderId).collect();
                (message(lina.clone(), vec![], ids), MessageBody::default())
            };
            let thread: Vec<_> = mail.iter().map(message).collect();
            chips_of(&thread, account, &folders).join(" ")
        };
        for (mail, expected) in [
            (&[&[1, 3, 4][..]][..], "INBOX- Labels/Blue Labels/Red"),
            (&[&[2, 3], &[1]], "INBOX- Folders/Travel- Labels/Blue"),
            (&[&[2]], "Folders/Travel-"),
            // The server told of the label first.
            (&[&[3]], "Labels/Blue!"),
            (&[&[5, 3]], "Trash- Labels/Blue-"),
        ] {
            assert_eq!(signs(mail, &proton), expected, "{mail:?}");
        }
        assert_eq!(signs(&[&[1, 3]], &plain), "INBOX- Labels/Blue-");
    }

    #[test]
    fn a_folder_chip_shows_the_path_of_the_folder() {
        let folders = [
            folder(1, "Travel", None),
            Folder {
                parent: Some(FolderId(1)),
                ..folder(2, "2026", None)
            },
        ];
        let lina = person(Some("Lina"), "lina@example.com");
        let thread = [(
            message(lina, vec![], vec![FolderId(2)]),
            MessageBody::default(),
        )];
        let view = reader(&thread, &account(), &folders, &[&account().address]);
        assert_eq!(view.folders[0].path, ["Travel", "2026"]);
        assert_eq!(view.messages[0].folders, ["Travel/2026"]);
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

        // Ordinary mail in Trash is still readable.
        thread[1].0.flags.draft = false;
        assert_eq!(cards(&thread), [(7, false), (8, false)]);
        thread[1].0.flags.draft = true;
        // Gmail keeps the Draft label too. A draft that is only in Drafts can be opened.
        thread[1].0.folders.push(FolderId(2));
        assert_eq!(cards(&thread), [(7, false)]);
        thread[1].0.folders = vec![FolderId(2)];
        assert_eq!(cards(&thread), [(7, false), (8, true)]);
    }

    /// The answer to a message can have an older date than that message while it is a draft.
    #[test]
    fn the_title_is_not_that_of_a_draft() {
        let me = person(None, "me@example.com");
        let lina = person(Some("Lina"), "lina@example.com");
        let folders = [
            folder(1, "Inbox", Some(FolderRole::Inbox)),
            folder(2, "Drafts", Some(FolderRole::Drafts)),
        ];
        let titled = |id, subject: &str, from, to, folder| {
            let meta = MessageMeta {
                id: MessageId(id),
                subject: subject.into(),
                ..message(from, vec![to], vec![FolderId(folder)])
            };
            (meta, MessageBody::default())
        };
        let thread = [
            titled(8, "Re: The plan", me.clone(), lina.clone(), 2),
            titled(7, "The plan", lina, me, 1),
        ];
        let title =
            |thread: &[_]| reader(thread, &account(), &folders, &[&account().address]).subject;
        assert_eq!(title(&thread), "The plan");
        assert_eq!(title(&thread[..1]), "Re: The plan", "a draft alone");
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
