//! The `README.txt` of "Export everything": what is in the folder, and the steps to open it in
//! other mail apps.

use crate::layout::{ACCOUNTS, CALENDARS, MAIL, PEOPLE};

/// The text, with LF line ends.
pub fn write() -> String {
    format!(
        "Your Hyperbox export
====================

This folder has:
- {MAIL}: the mail that is only on this computer. Each mail folder is one mbox file.
  A subfolder is in a folder with the name of its parent and \".sbd\" at the end.
- {CALENDARS}: one .ics file for each calendar.
- {PEOPLE}: the people you mail, as vCard 3.0.
- {ACCOUNTS}: your accounts and their server settings. It has no passwords.

Mail on IMAP, Gmail and Microsoft accounts stays on the server. Add the account to the other
app, and that app gets the mail from the server.

Thunderbird, Betterbird or SeaMonkey
The easy way: install the add-on ImportExportTools NG, then use Tools > ImportExportTools NG >
Import mbox file, and select the files in {MAIL}.
Without the add-on (only when Thunderbird keeps one file for each folder, which is the usual
setting):
1. In Thunderbird, right-click Local Folders, select New Folder, and make the folder
   \"Hyperbox\".
2. Close Thunderbird.
3. Open your profile folder (Help > Troubleshooting Information > Profile Folder), then open
   Mail/Local Folders.
4. Make a new folder with the name \"Hyperbox.sbd\" next to the file \"Hyperbox\".
5. Copy the files and the .sbd folders of {MAIL} into Hyperbox.sbd.
6. Start Thunderbird. The folders show under Local Folders > Hyperbox.
Do not copy the files into Local Folders itself, and never replace a file there: it can have
the same name (Inbox, Sent, Trash) and holds your mail.
Calendars: File > Import, then pick the .ics file. People: Tools > Import > Address book.

Apple Mail
1. Select File > Import Mailboxes.
2. Select \"Files in mbox format\", then select the {MAIL} folder.
3. The folders show under \"On My Mac\" in a folder with the name \"Import\".
Calendars: open the .ics file in Calendar. People: open the .vcf file in Contacts.

KMail
1. Select File > Import Messages.
2. Select the mbox import, then select the files in {MAIL}. Each file becomes a folder.
Calendars: in KOrganizer, select File > Import > Import Calendar.
People: in KAddressBook, select File > Import > Import vCard.

Evolution
1. Select File > Import.
2. Select \"Import a single file\", then select a file in {MAIL}. Do this for each folder.
Calendars and people: select File > Import, then select the .ics or the .vcf file.

Claws Mail
1. Select File > Import mbox file.
2. Select a file in {MAIL} and the folder to put its messages in. Do this for each folder.
Calendars: the vCalendar plugin can subscribe to the .ics file.
"
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_every_app_and_file() {
        let text = super::write();
        for word in [
            "Thunderbird",
            "Apple Mail",
            "KMail",
            "Evolution",
            "Claws Mail",
            "ImportExportTools NG",
            crate::layout::MAIL,
            crate::layout::PEOPLE,
            crate::layout::ACCOUNTS,
            crate::layout::CALENDARS,
        ] {
            assert!(text.contains(word), "{word}");
        }
        assert!(!text.contains('\u{2014}'), "no em dashes");
    }

    #[test]
    fn the_thunderbird_steps_never_replace_its_folders() {
        let text = super::write();
        let copy = format!(
            "Copy the files and the .sbd folders of {} into Hyperbox.sbd.",
            crate::layout::MAIL
        );
        assert!(text.contains(&copy));
        assert!(text.contains("never replace a file"));
        assert!(!text.contains("into Mail/Local Folders"));
    }
}
