//! A fake Hyperbox for the tool tests: two Accounts with calendars, and a log of what the tools
//! asked for.

use std::sync::Mutex;

use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::{Error, Result};
use hyperbox_mcp::Id;
use hyperbox_mcp::host::{AccountInfo, DraftInput, EventEdit, EventInput, Host, Organize, Written};
use serde_json::{Value, json};

/// Two Accounts with calendars. An id's last digit is its Account (`thr_11` is in 1); an
/// Event whose number starts with 2 has guests.
#[derive(Default)]
pub struct FakeHost {
    pub calls: Mutex<Vec<String>>,
}

impl FakeHost {
    fn record(&self, call: impl Into<String>) {
        self.calls.lock().unwrap().push(call.into());
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

fn written(result: Value) -> Written {
    Written {
        result,
        undo: Some(json!([{"step": 1}])),
        title: Some("T".into()),
    }
}

impl Host for FakeHost {
    fn accounts(&self) -> Vec<AccountInfo> {
        [(1, "Gmail"), (2, "Work")]
            .into_iter()
            .map(|(id, name)| AccountInfo {
                id: AccountId(id),
                name: name.into(),
                address: format!("{}@example.com", name.to_lowercase()),
                calendar: true,
            })
            .collect()
    }

    async fn owner(&self, id: &Id) -> Result<AccountId> {
        let n = match id {
            Id::Thread(n) | Id::Message(n) | Id::Folder(n) | Id::Calendar(n) | Id::Event(n) => *n,
            Id::Draft(key) => i64::from(key.ends_with('2')) + 1,
            Id::Account(n) => *n,
            Id::Activity(_) => return Err(Error::NotFound("no".into())),
        };
        Ok(AccountId(n % 10))
    }

    async fn status(&self, accounts: Vec<AccountId>) -> Result<Value> {
        self.record("status");
        Ok(
            json!({"accounts": accounts.iter().map(|a| json!({"id": format!("acc_{}", a.0)})).collect::<Vec<_>>()}),
        )
    }

    async fn search_threads(
        &self,
        query: String,
        accounts: Vec<AccountId>,
        _cursor: Option<String>,
        _limit: u32,
    ) -> Result<Value> {
        self.record(format!("search {query} {accounts:?}"));
        Ok(json!({"threads": []}))
    }

    async fn read_thread(&self, thread: i64, _full: bool) -> Result<Value> {
        self.record(format!("read {thread}"));
        Ok(json!({"messages": []}))
    }

    async fn list_folders(&self, account: AccountId) -> Result<Value> {
        self.record(format!("folders {}", account.0));
        Ok(json!({"folders": []}))
    }

    async fn find_people(&self, _: String, _: Vec<AccountId>, _: u32) -> Result<Value> {
        self.record("people");
        Ok(json!({"people": []}))
    }

    async fn get_attachment(&self, message: i64, _part: String) -> Result<Value> {
        self.record(format!("attachment {message}"));
        Ok(json!({}))
    }

    async fn organize(&self, thread: i64, action: Organize) -> Result<Option<Value>> {
        if thread == 91 {
            return Err(Error::Rejected("The server refused it.".into()));
        }
        self.record(format!("organize {thread} {action:?}"));
        Ok(Some(json!([{"thread": thread}])))
    }

    async fn undo(&self, steps: Value) -> Result<()> {
        self.record(format!("undo {steps}"));
        Ok(())
    }

    async fn list_drafts(&self, _: Vec<AccountId>) -> Result<Value> {
        self.record("drafts");
        Ok(json!({"drafts": []}))
    }

    async fn create_draft(&self, input: DraftInput) -> Result<Written> {
        self.record(format!("create_draft {}", input.kind));
        Ok(written(
            json!({"draft": "drf_0b5e8c1e-6a0e-4d55-9a49-1c1b1c1b1c11"}),
        ))
    }

    async fn update_draft(&self, key: String, _: DraftInput) -> Result<Written> {
        self.record(format!("update_draft {key}"));
        Ok(written(json!({})))
    }

    async fn delete_draft(&self, key: String) -> Result<Written> {
        self.record(format!("delete_draft {key}"));
        Ok(written(json!({})))
    }

    async fn list_events(
        &self,
        accounts: Vec<AccountId>,
        _: i64,
        _: i64,
        _: Option<String>,
        _: u32,
    ) -> Result<Value> {
        self.record(format!("events {accounts:?}"));
        Ok(json!({"events": []}))
    }

    async fn find_free_time(&self, _: Vec<AccountId>, _: i64, _: i64, _: u32) -> Result<Value> {
        self.record("free");
        Ok(json!({"free": []}))
    }

    async fn event_has_guests(&self, event: i64) -> Result<bool> {
        Ok(event.to_string().starts_with('2'))
    }

    async fn create_event(&self, input: EventInput) -> Result<Written> {
        self.record(format!("create_event {}", input.calendar));
        Ok(written(json!({"event": "evt_11"})))
    }

    async fn update_event(&self, event: i64, _: EventEdit) -> Result<Written> {
        self.record(format!("update_event {event}"));
        Ok(written(json!({})))
    }

    async fn delete_event(&self, event: i64, scope: String) -> Result<Written> {
        self.record(format!("delete_event {event} {scope}"));
        Ok(Written {
            result: json!({}),
            undo: None,
            title: Some("T".into()),
        })
    }

    async fn open(&self, id: Id) -> Result<()> {
        self.record(format!("open {id}"));
        Ok(())
    }
}
