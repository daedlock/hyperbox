//! A fake Hyperbox for the tool tests: two Accounts with calendars, and a log of what the tools
//! asked for.

use std::collections::HashMap;
use std::sync::Mutex;

use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::{Error, Result};
use hyperbox_mcp::Id;
use hyperbox_mcp::host::{
    AccountInfo, DraftInput, EventEdit, EventInput, Host, Organize, SignatureInput, SnippetChange,
    Stored, ThemeInput, Written,
};
use serde_json::{Value, json};

/// Two Accounts with calendars. An id's last digit is its Account (`thr_11` is in 1); an
/// Event whose number starts with 2 has guests.
/// Settings are a map of `category/name` → stored value; the themes are Hyperbox's own and the
/// person's `custom:moss`.
#[derive(Default)]
pub struct FakeHost {
    pub calls: Mutex<Vec<String>>,
    pub settings: Mutex<HashMap<String, Value>>,
}

fn path(key: &Stored) -> String {
    format!("{}/{}", key.category, key.name)
}

impl FakeHost {
    fn record(&self, call: impl Into<String>) {
        self.calls.lock().unwrap().push(call.into());
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    #[allow(dead_code)]
    pub fn setting(&self, path: &str) -> Value {
        self.settings
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .unwrap_or(Value::Null)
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
                sends: true,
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

    async fn read_settings(&self, keys: Vec<Stored>) -> Result<Vec<Value>> {
        let map = self.settings.lock().unwrap();
        Ok(keys
            .iter()
            .map(|k| map.get(&path(k)).cloned().unwrap_or(Value::Null))
            .collect())
    }

    async fn write_settings(&self, values: Vec<(Stored, Value)>) -> Result<Written> {
        let mut map = self.settings.lock().unwrap();
        let mut before = Vec::new();
        for (key, value) in values {
            self.record(format!("set {} {value}", path(&key)));
            before.push(json!([
                path(&key),
                map.get(&path(&key)).cloned().unwrap_or(Value::Null)
            ]));
            map.insert(path(&key), value);
        }
        Ok(Written {
            result: json!({}),
            undo: Some(json!([{"settings": before}])),
            title: None,
        })
    }

    async fn list_themes(&self) -> Result<Vec<Value>> {
        Ok(vec![
            json!({"id": "hyperbox", "kind": "builtin", "name": "Hyperbox"}),
            json!({"id": "custom:moss", "kind": "custom", "name": "Moss"}),
        ])
    }

    async fn save_theme(&self, id: Option<String>, input: ThemeInput) -> Result<Written> {
        self.record(format!("save_theme {id:?} {:?}", input.name));
        Ok(written(
            json!({"theme": id.unwrap_or_else(|| "custom:new".into())}),
        ))
    }

    async fn delete_theme(&self, id: String) -> Result<Written> {
        self.record(format!("delete_theme {id}"));
        Ok(written(json!({})))
    }

    async fn signatures(&self, account: AccountId) -> Result<Value> {
        self.record(format!("signatures {}", account.0));
        Ok(json!({"addresses": []}))
    }

    async fn set_signature(&self, account: AccountId, input: SignatureInput) -> Result<Written> {
        if input.text.is_some() || input.html.is_some() {
            self.record(format!("set_signature {} {:?}", account.0, input.text));
        } else {
            self.record(format!(
                "set_signature {} design={:?} fields={} accent={:?}",
                account.0,
                input.design,
                input.fields.is_some(),
                input.accent
            ));
        }
        Ok(written(json!({})))
    }

    async fn snippets(&self) -> Result<Value> {
        self.record("snippets");
        Ok(json!({"snippets": []}))
    }

    async fn change_snippet(&self, change: SnippetChange) -> Result<Written> {
        self.record(format!("snippet {change:?}"));
        Ok(written(json!({})))
    }
}
