//! The demo data set: the accounts and threads of the approved design (`Hush.demo` in the
//! Hyperbox UI bundle), for the spike and the gallery until real sync exists.
//! `fixtures/demo.json` is exported from the bundle; see `fixtures/README.md`.

use serde::Deserialize;

use crate::mail::{Account, Attachment, Message, ThreadDetail, ThreadSummary};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Demo {
    pub accounts: Vec<Account>,
    pub threads: Vec<ThreadSummary>,
}

/// The demo accounts and threads, newest thread first.
pub fn demo() -> Demo {
    serde_json::from_str(include_str!("../fixtures/demo.json"))
        .expect("fixtures/demo.json is valid")
}

/// `count` threads: the demo threads repeated in order, for speed checks of large lists.
pub fn threads(count: usize) -> Vec<ThreadSummary> {
    demo().threads.into_iter().cycle().take(count).collect()
}

impl Demo {
    /// The account with this tone.
    pub fn account(&self, tone: u8) -> Option<&Account> {
        self.accounts.iter().find(|a| a.tone == tone)
    }

    /// "1 unread · 16 threads", as the list footer shows it.
    pub fn inbox_count(&self) -> String {
        let unread = self.threads.iter().filter(|t| t.unread).count();
        let total = self.threads.len();
        if unread > 0 {
            format!("{unread} unread · {total} threads")
        } else {
            format!("{total} threads")
        }
    }

    /// The thread at `index` opened in the reader. The first thread has the messages of the approved
    /// Inbox screen; the others show their snippet as one message.
    pub fn thread(&self, index: usize) -> Option<ThreadDetail> {
        let summary = self.threads.get(index)?;
        let account = self.account(summary.account)?.clone();
        if index == 0 {
            return Some(ThreadDetail {
                subject: summary.subject.clone(),
                account,
                folders: vec!["Inbox".into(), "Travel".into()],
                messages: vec![
                    message(
                        "Lina Haddad",
                        "to you",
                        "Tue",
                        "Booked the 6pm Friday flight, and the car is set for 9.",
                        &[],
                    ),
                    message("You", "to Lina", "Tue", "Perfect, thanks!", &[]),
                    Message {
                        attachments: vec![Attachment {
                            name: "itinerary-updated.pdf".into(),
                            size: "84\u{a0}KB".into(),
                            image: false,
                        }],
                        ..message(
                            "Lina Haddad",
                            "to you, Omar",
                            "09:41",
                            "Hi! Quick heads-up: the airline moved the 6pm flight to 8:15pm.",
                            &[
                                "Hi! Quick heads-up: the airline moved the 6pm flight to 8:15pm. Same terminal, gate not posted yet.",
                                "Still want me to book the car for 10, or push it to 10:30 to be safe?",
                                "Lina",
                            ],
                        )
                    },
                ],
            });
        }
        Some(ThreadDetail {
            subject: summary.subject.clone(),
            account,
            folders: vec!["Inbox".into()],
            messages: vec![message(
                &summary.from,
                "to you",
                &summary.time,
                &summary.snippet,
                &[summary.snippet.as_str()],
            )],
        })
    }
}

fn message(from: &str, to_line: &str, time: &str, snippet: &str, body: &[&str]) -> Message {
    Message {
        from: from.into(),
        to_line: to_line.into(),
        time: time.into(),
        snippet: snippet.into(),
        body: body.iter().map(|p| p.to_string()).collect(),
        attachments: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_approved_design() {
        let d = demo();
        assert_eq!(d.threads.len(), 16);
        assert_eq!(
            d.accounts
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>(),
            ["Gmail", "Fastmail", "Work"]
        );
        assert_eq!(d.inbox_count(), "1 unread · 16 threads");
        assert_eq!(d.threads[0].subject, "Flight change for Friday");
    }

    #[test]
    fn every_thread_opens() {
        let d = demo();
        for i in 0..d.threads.len() {
            let t = d.thread(i).expect("thread opens");
            assert!(!t.messages.is_empty());
            assert_eq!(t.account.tone, d.threads[i].account);
        }
        assert_eq!(d.thread(0).unwrap().messages.len(), 3);
        assert_eq!(
            d.thread(0).unwrap().messages[2].attachments[0].name,
            "itinerary-updated.pdf"
        );
        assert!(d.thread(16).is_none());
    }

    #[test]
    fn threads_repeat_the_demo_in_order() {
        let d = demo();
        let many = threads(10_000);
        assert_eq!(many.len(), 10_000);
        assert_eq!(many[16], d.threads[0]);
        assert_eq!(many[9_999], d.threads[9_999 % 16]);
        assert!(threads(0).is_empty());
    }
}
