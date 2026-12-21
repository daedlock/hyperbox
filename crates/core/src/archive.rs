//! The Folder that Archive moves mail to, on an Account whose archive is a Folder
//! (`ArchiveMode::MoveToArchive`): the one the person chose in Settings › Accounts, else the one
//! Hyperbox finds. A chosen Folder that left the server turns Archive off; it never falls back
//! to another Folder, so mail never goes where the person did not choose.

use serde_json::{Value, json};

use crate::contract::model::{Folder, FolderRole};

/// The Account setting (`Account::settings`) with the chosen Folder: `{ "id": remote id,
/// "name": its name }`. No key: Automatic.
const KEY: &str = "archive_folder";

/// The Folder that a person chose, as the setting keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// The Folder's remote id: the IMAP mailbox path, the JMAP mailbox id.
    pub id: String,
    /// Its name when it was chosen, to say which Folder is gone.
    pub name: String,
}

/// Where Archive moves mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target<'a> {
    Folder(&'a Folder),
    /// No Folder was chosen and Hyperbox found none.
    NoFolder,
    /// The chosen Folder is not on the server any more (deleted or renamed).
    ChosenGone,
}

impl<'a> Target<'a> {
    pub fn folder(self) -> Option<&'a Folder> {
        match self {
            Target::Folder(f) => Some(f),
            _ => None,
        }
    }

    /// Why Archive is off, for an error: `None` when it has a Folder.
    pub fn problem(self) -> Option<&'static str> {
        match self {
            Target::Folder(_) => None,
            Target::NoFolder => {
                Some("This account has no Archive folder. Choose one in Settings › Accounts.")
            }
            Target::ChosenGone => Some(
                "The archive folder you chose is not on the server. Choose another in Settings › Accounts.",
            ),
        }
    }
}

/// The chosen Folder, or `None` for Automatic (or a setting that is not valid).
pub fn choice(settings: &Value) -> Option<Choice> {
    let value = settings.get(KEY)?;
    let id = value.get("id")?.as_str().filter(|id| !id.is_empty())?;
    Some(Choice {
        id: id.to_owned(),
        name: value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .to_owned(),
    })
}

/// `settings` with `choice` (`None`: Automatic); the other settings stay.
pub fn with_choice(settings: &Value, choice: Option<&Choice>) -> Value {
    let mut settings = match settings {
        Value::Object(_) => settings.clone(),
        _ => json!({}),
    };
    let map = settings.as_object_mut().expect("an object");
    match choice {
        Some(c) => {
            map.insert(KEY.into(), json!({ "id": c.id, "name": c.name }));
        }
        None => {
            map.remove(KEY);
        }
    }
    settings
}

/// The Folder Archive uses: the chosen one, else [`automatic`].
pub fn target<'a>(settings: &Value, folders: &'a [Folder]) -> Target<'a> {
    match choice(settings) {
        Some(c) => folders
            .iter()
            .find(|f| f.remote_id == c.id)
            .map_or(Target::ChosenGone, Target::Folder),
        None => automatic(folders).map_or(Target::NoFolder, Target::Folder),
    }
}

/// The Folder Hyperbox finds by itself: the one with the Archive role, else one named
/// "Archive", else the one with the `All` role (`[Gmail]/All Mail`).
pub fn automatic(folders: &[Folder]) -> Option<&Folder> {
    let role = |r| folders.iter().find(|f| f.role == Some(r));
    role(FolderRole::Archive)
        .or_else(|| {
            folders
                .iter()
                .find(|f| f.name.eq_ignore_ascii_case("archive"))
        })
        .or_else(|| role(FolderRole::All))
}

/// Whether a person may choose `folder` as the archive: not a Folder that holds mail for
/// another reason (the Inbox, Sent, Drafts, Trash, Spam) or a virtual one (Starred, Important).
pub fn can_choose(folder: &Folder) -> bool {
    matches!(
        folder.role,
        None | Some(FolderRole::Archive | FolderRole::All)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::model::{AccountId, FolderId};

    fn folder(id: i64, remote: &str, role: Option<FolderRole>) -> Folder {
        Folder {
            id: FolderId(id),
            account: AccountId(1),
            remote_id: remote.into(),
            name: remote.rsplit('/').next().unwrap_or(remote).into(),
            role,
        }
    }

    fn chosen(id: &str) -> Value {
        with_choice(
            &json!({ "sync_days": 30 }),
            Some(&Choice {
                id: id.into(),
                name: id.into(),
            }),
        )
    }

    #[test]
    fn automatic_is_the_role_then_the_name_then_all_mail() {
        let archive = folder(1, "Архив", Some(FolderRole::Archive));
        let named = folder(2, "archive", None);
        let all = folder(3, "[Gmail]/All Mail", Some(FolderRole::All));
        let inbox = folder(4, "INBOX", Some(FolderRole::Inbox));
        let pick = |fs: &[Folder]| automatic(fs).map(|f| f.id);
        assert_eq!(
            pick(&[all.clone(), named.clone(), archive]),
            Some(FolderId(1))
        );
        assert_eq!(pick(&[all.clone(), named]), Some(FolderId(2)));
        assert_eq!(pick(&[inbox.clone(), all]), Some(FolderId(3)));
        assert_eq!(pick(&[inbox]), None);
    }

    #[test]
    fn a_choice_wins_over_the_folder_found() {
        let folders = [
            folder(1, "Archive", Some(FolderRole::Archive)),
            folder(2, "Work/Done", None),
        ];
        assert_eq!(
            target(&chosen("Work/Done"), &folders),
            Target::Folder(&folders[1])
        );
        assert_eq!(target(&json!({}), &folders), Target::Folder(&folders[0]));
        assert_eq!(target(&json!(null), &folders[1..]), Target::NoFolder);
    }

    /// The chosen Folder was deleted or renamed on the server: Archive is off, even with an
    /// Archive Folder that Hyperbox would find, so no mail moves to a Folder nobody chose.
    #[test]
    fn a_chosen_folder_that_is_gone_turns_archive_off() {
        let folders = [
            folder(1, "Archive", Some(FolderRole::Archive)),
            folder(2, "Work/Done 2026", None),
        ];
        let gone = target(&chosen("Work/Done"), &folders);
        assert_eq!(gone, Target::ChosenGone);
        assert_eq!(gone.folder(), None);
        assert!(gone.problem().unwrap().contains("Settings › Accounts"));
    }

    #[test]
    fn the_choice_reads_back_and_automatic_removes_it() {
        let settings = chosen("Архив");
        assert_eq!(settings["sync_days"], 30, "other settings stay");
        assert_eq!(choice(&settings).map(|c| c.id).as_deref(), Some("Архив"));
        let automatic = with_choice(&settings, None);
        assert_eq!(automatic, json!({ "sync_days": 30 }));
        for bad in [
            json!({ "archive_folder": "x" }),
            json!({ "archive_folder": { "id": "" } }),
            json!({ "archive_folder": { "id": 3 } }),
            json!([]),
        ] {
            assert_eq!(choice(&bad), None, "{bad}");
        }
    }

    #[test]
    fn mail_folders_with_another_job_cannot_be_chosen() {
        assert!(can_choose(&folder(1, "Архив", None)));
        assert!(can_choose(&folder(1, "Archive", Some(FolderRole::Archive))));
        for role in [
            FolderRole::Inbox,
            FolderRole::Sent,
            FolderRole::Drafts,
            FolderRole::Trash,
            FolderRole::Spam,
            FolderRole::Starred,
            FolderRole::Important,
        ] {
            assert!(!can_choose(&folder(1, "x", Some(role))), "{role:?}");
        }
    }
}
