//! The last proof of a set-up: a real message from the mailbox to itself, with the client that the
//! app uses. Cloudflare says that a sending domain is ready 75 to 100 seconds before it takes a
//! message, so nothing else shows that the mailbox works.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use hyperbox_core::contract::model::{Address, Draft, FolderRole};
use hyperbox_core::contract::source::{
    Change, MailSource, MailSubmission, PasswordSource, RemoteFolder,
};
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_jmap::{Jmap, SignIn};

use crate::address::random;
use crate::wait::Pace;

/// Then the domain is not only slow.
const WORKS_WITHIN: u32 = 600;
/// Then a test message is lost, for example because the routing rule was not everywhere yet.
const ARRIVES_WITHIN: u32 = 90;
/// For the removal of the test messages. A message that did not arrive before can still come:
/// Cloudflare tries again after a delivery that failed.
const TIDY_WITHIN: u32 = 120;
/// Emails in one page of a folder.
const PAGE: usize = 100;
/// The subject of a test message is this and a random word, so Hyperbox finds the messages of an
/// earlier set-up too, and no other mail.
const SUBJECT: &str = "Hyperbox set-up test ";
const WORD: usize = 24;

struct Password(String);

impl PasswordSource for Password {
    fn password(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

/// The app's sign-in to a mailbox.
pub(crate) fn sign_in(address: &str, password: &str) -> SignIn {
    SignIn::Password {
        user: address.to_owned(),
        password: Arc::new(Password(password.to_owned())),
    }
}

/// The mailbox sends a message to itself, gets it, and Hyperbox removes each trace of it. When that
/// did not work in time, the error of the last try, if it had one.
pub(crate) async fn proves_itself(
    jmap: &Jmap,
    address: &str,
    pace: Pace,
) -> std::result::Result<(), Option<Error>> {
    let mut wait = pace.wait(WORKS_WITHIN);
    // The subjects of the messages that can have left and did not arrive.
    let mut under_way = Vec::new();
    loop {
        // Any error can pass: the domain is not ready (`Rejected`), the new address or password is
        // not everywhere yet (`NotFound`, `Auth`), or the network. The time limit ends it.
        let last = match round_trip(jmap, address, pace, &mut under_way).await {
            Ok(true) => break,
            Ok(false) => None,
            Err(err) => Some(err),
        };
        if !wait.again().await {
            return Err(last);
        }
    }
    let mut wait = pace.wait(TIDY_WITHIN);
    let mut clean = false;
    loop {
        // Until a look finds none: the Sent copy can become a new Email just after the send. The
        // looks after that are only for a late message.
        let looked = tidy(jmap, &mut under_way).await;
        clean |= looked == Ok(0);
        if (clean && under_way.is_empty()) || !wait.again().await {
            return if clean { Ok(()) } else { Err(looked.err()) };
        }
    }
}

/// One message, sent and received. Each has its own subject and Message-ID: the Worker sends a
/// message once only.
async fn round_trip(
    jmap: &Jmap,
    address: &str,
    pace: Pace,
    under_way: &mut Vec<String>,
) -> Result<bool> {
    let word = random(WORD)?;
    let folders = jmap.folders().await?;
    let inbox = with_role(&folders, FolderRole::Inbox)
        .ok_or_else(|| Error::NotFound("the mailbox has no Inbox".into()))?;
    match jmap.send(&message(address, &word)?, None).await {
        // It can have left.
        Ok(_) | Err(Error::SendUnconfirmed) => {}
        Err(err) => return Err(err),
    }
    let subject = format!("{SUBJECT}{word}");
    let mut wait = pace.wait(ARRIVES_WITHIN);
    loop {
        let look = arrived(jmap, inbox, &subject).await;
        if look == Ok(true) {
            return look;
        }
        if !wait.again().await {
            under_way.push(subject);
            return look;
        }
    }
}

fn message(address: &str, word: &str) -> Result<Vec<u8>> {
    let own = Address {
        name: None,
        email: address.to_owned(),
    };
    let draft = Draft {
        from: Some(own.clone()),
        to: vec![own],
        subject: format!("{SUBJECT}{word}"),
        text: "Hyperbox sent this message to check that your mailbox works, and removes it after \
               the check."
            .into(),
        ..Draft::default()
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs() as i64);
    let domain = address.rsplit_once('@').map_or("", |(_, d)| d);
    hyperbox_mime::build(&draft, now, &format!("{word}@{domain}"))
}

async fn arrived(jmap: &Jmap, inbox: &str, subject: &str) -> Result<bool> {
    let page = jmap.folder_page(inbox, None, PAGE).await?;
    Ok(page
        .changes
        .iter()
        .filter_map(subject_of)
        .any(|(_, s)| s == subject))
}

/// Removes the test messages of this set-up and of earlier ones, and says how many there were. One
/// that is in the Inbox is no longer under way.
async fn tidy(jmap: &Jmap, under_way: &mut Vec<String>) -> Result<usize> {
    let folders = jmap.folders().await?;
    let mut ids = Vec::new();
    // A refused message can stay as a draft.
    for role in [FolderRole::Inbox, FolderRole::Sent, FolderRole::Drafts] {
        let Some(folder) = with_role(&folders, role) else {
            continue;
        };
        let mut from = None;
        loop {
            let page = jmap.folder_page(folder, from.as_ref(), PAGE).await?;
            let messages = page.changes.iter().filter_map(subject_of);
            for (id, subject) in messages.filter(|(_, s)| is_test(s)) {
                if role == FolderRole::Inbox {
                    under_way.retain(|s| *s != subject);
                }
                ids.push(id);
            }
            if !page.more {
                break;
            }
            from = Some(page.cursor);
        }
    }
    for ids in ids.chunks(PAGE) {
        jmap.destroy(ids).await?;
    }
    Ok(ids.len())
}

fn with_role(folders: &[RemoteFolder], role: FolderRole) -> Option<&str> {
    folders
        .iter()
        .find(|f| f.role == Some(role))
        .map(|f| f.remote_id.as_str())
}

/// The id and the subject of a listed message.
fn subject_of(change: &Change) -> Option<(String, String)> {
    let Change::Summary(summary) = change else {
        return None;
    };
    let headers = String::from_utf8_lossy(&summary.headers);
    let subject = headers.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("subject")
            .then(|| value.trim().to_owned())
    })?;
    Some((summary.remote_id.clone(), subject))
}

fn is_test(subject: &str) -> bool {
    subject
        .strip_prefix(SUBJECT)
        .is_some_and(|w| w.len() == WORD && w.bytes().all(|b| b.is_ascii_alphanumeric()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The subject goes out as it is, on one line: else no look finds the message.
    #[test]
    fn a_test_message_shows_its_whole_subject() {
        let word = random(WORD).unwrap();
        let raw = String::from_utf8(message("me@example.com", &word).unwrap()).unwrap();
        let line = format!("Subject: {SUBJECT}{word}\r\n");
        assert!(raw.contains(&line), "{raw}");
        assert!(is_test(&format!("{SUBJECT}{word}")));
    }

    #[test]
    fn no_other_mail_is_a_test_message() {
        for subject in [
            "",
            "Hyperbox set-up test ",
            "Hyperbox set-up test results",
            "Re: Hyperbox set-up test abcdefghijklmnopqrstuvwx",
            "Hyperbox set-up test abcdefghijklmnopqrstuvwx and more",
        ] {
            assert!(!is_test(subject), "{subject}");
        }
    }
}
