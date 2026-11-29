//! Durable Gmail sync positions. Each page token belongs to one exact list query.
//! The versioned window carries its size and fixed edge, then its original history
//! anchor. Older releases excluded spam and trash and cannot share those tokens.

use std::collections::VecDeque;
use std::fmt;

use serde::{Deserialize, Serialize};

use hyperbox_core::contract::source::SyncCursor;
use hyperbox_core::contract::{Error, Result};

/// One Gmail label and its next page. The complete mailbox has a separate turn and
/// continuation because even mail without any user or mailbox label must be covered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelPage {
    pub id: String,
    pub token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderQueue {
    pub history_id: String,
    pub days: Option<u32>,
    pub after: Option<i64>,
    pub labels: VecDeque<LabelPage>,
    pub label_turn: bool,
    pub all_token: Option<String>,
    /// IDs already returned on recent successful pages, including across a restart.
    pub recent: VecDeque<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cursor {
    Folders(FolderQueue),
    Full {
        history_id: String,
        page: String,
    },
    History {
        days: Option<u32>,
        history_id: String,
        page: Option<String>,
    },
    Window {
        history_id: String,
        after: String,
        days: Option<u32>,
        page: Option<String>,
    },
    Older {
        before: String,
        page: Option<String>,
    },
}

impl Cursor {
    pub fn parse(cursor: &SyncCursor) -> Result<Self> {
        let bad = || Error::CursorExpired("Invalid Gmail sync cursor: start a full sync".into());
        let number = |field: Option<&str>| {
            field
                .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                .map(str::to_owned)
                .ok_or_else(bad)
        };
        let (kind, rest) = cursor.0.split_once(':').ok_or_else(bad)?;
        if kind == "folders3" {
            let queue: FolderQueue = serde_json::from_str(rest).map_err(|_| bad())?;
            if number(Some(&queue.history_id)).is_err()
                || queue.days == Some(0)
                || queue.days.is_some() != queue.after.is_some()
                || queue.after.is_some_and(|s| s < 0)
            {
                return Err(bad());
            }
            return Ok(Cursor::Folders(queue));
        }
        let (days, rest) = match kind {
            "window2" | "history2" => {
                let (days, rest) = rest.split_once(':').ok_or_else(bad)?;
                let days = days
                    .parse::<u32>()
                    .ok()
                    .filter(|d| *d > 0)
                    .ok_or_else(bad)?;
                (Some(days), rest)
            }
            _ => (None, rest),
        };
        if matches!(kind, "window2" | "window") {
            let (history, tail) = rest.split_once(':').ok_or_else(bad)?;
            let history_id = number(Some(history))?;
            let mut fields = tail.splitn(if kind == "window" { 3 } else { 2 }, ':');
            let after = number(fields.next())?;
            if kind == "window" && !matches!(fields.next(), Some("inbox" | "rest")) {
                return Err(bad());
            }
            let page = fields.next().map(str::to_owned);
            if page.as_deref() == Some("") {
                return Err(bad());
            }
            // The old filtered token cannot be used with the complete-mailbox query.
            let page = if days.is_some() { page } else { None };
            return Ok(Cursor::Window {
                days,
                history_id,
                after,
                page,
            });
        }
        let mut fields = rest.splitn(2, ':');
        let history_id = number(fields.next())?;
        let page = fields.next().map(str::to_owned);
        if page.as_deref() == Some("") {
            return Err(bad());
        }
        match (kind, page) {
            ("full", Some(page)) => Ok(Cursor::Full { history_id, page }),
            ("history" | "history2", page) => Ok(Cursor::History {
                days,
                history_id,
                page,
            }),
            ("older2", page) => Ok(Cursor::Older {
                before: history_id,
                page,
            }),
            _ => Err(bad()),
        }
    }

    pub fn to_sync(&self) -> SyncCursor {
        SyncCursor(self.to_string())
    }
}

impl fmt::Display for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let page = match self {
            Cursor::Folders(queue) => {
                return write!(
                    f,
                    "folders3:{}",
                    serde_json::to_string(queue).map_err(|_| fmt::Error)?
                );
            }
            Cursor::Full { history_id, page } => return write!(f, "full:{history_id}:{page}"),
            Cursor::History {
                days,
                history_id,
                page,
            } => {
                match days {
                    Some(days) => write!(f, "history2:{days}:{history_id}")?,
                    None => write!(f, "history:{history_id}")?,
                }
                page
            }
            Cursor::Window {
                days,
                history_id,
                after,
                page,
            } => {
                match days {
                    Some(days) => write!(f, "window2:{days}:{history_id}:{after}")?,
                    None => write!(f, "window:{history_id}:{after}:rest")?,
                }
                page
            }
            Cursor::Older { before, page } => {
                write!(f, "older2:{before}")?;
                page
            }
        };
        if let Some(page) = page {
            write!(f, ":{page}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(c: Cursor) {
        assert_eq!(Cursor::parse(&c.to_sync()).unwrap(), c);
    }

    #[test]
    fn every_form_round_trips() {
        round_trip(Cursor::Full {
            history_id: "1200".into(),
            page: "0912:tok/=".into(),
        });
        round_trip(Cursor::History {
            days: None,
            history_id: "1200".into(),
            page: None,
        });
        round_trip(Cursor::History {
            days: None,
            history_id: "1200".into(),
            page: Some("77".into()),
        });
        round_trip(Cursor::History {
            days: Some(14),
            history_id: "1200".into(),
            page: Some("opaque:tok/=".into()),
        });
        round_trip(Cursor::Window {
            history_id: "1200".into(),
            after: "1760000000".into(),
            days: Some(14),
            page: None,
        });
        round_trip(Cursor::Window {
            history_id: "1200".into(),
            after: "1760000000".into(),
            days: Some(14),
            page: Some("tok:2".into()),
        });
        round_trip(Cursor::Older {
            before: "1760000000".into(),
            page: None,
        });
        round_trip(Cursor::Older {
            before: "1760000000".into(),
            page: Some("tok:2".into()),
        });
        assert_eq!(
            Cursor::History {
                days: None,
                history_id: "5".into(),
                page: None
            }
            .to_sync(),
            SyncCursor("history:5".into())
        );
    }

    #[test]
    fn a_bad_cursor_asks_for_a_full_sync() {
        for text in [
            "",
            "history",
            "history:",
            "history:12a",
            "history:12:",
            "full:12",
            "imap:12",
            "older:",
            "older2:-5",
            "older:123:old-token",
            "window2:0:12:34",
            "window2:14:12:34:",
            "history2:14:12:",
            "window:12:34",
            "window:12:34:all",
            "window:12:x:inbox",
            "window:12:34:inbox:",
        ] {
            let err = Cursor::parse(&SyncCursor(text.into())).unwrap_err();
            assert!(matches!(err, Error::CursorExpired(_)), "{text:?}");
        }
    }
}
