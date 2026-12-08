//! Runs the tools: it reads the Agent's access at each call (a change in Settings applies at
//! once), checks it for each Account and action, refuses what would reach other people, calls
//! the [`Host`], and logs each write for Recent activity with its undo.

use std::collections::BTreeSet;
use std::sync::Arc;

use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::AccountId;
use serde_json::{Map, Value, json};

use crate::access::{Action, Column};
use crate::agents::{Agent, Agents, Entry};
use crate::host::{
    AccountInfo, DraftInput, EventEdit, EventInput, Host, Organize, SignatureInput, SnippetChange,
    SnippetInput, Stored, ThemeInput,
};
use crate::ids::Id;
use crate::settings::{self, Kind};
use crate::tools::{self, NO_APPROVAL, Tool};

/// At most this many ids in one call.
pub const MAX_BATCH: usize = 100;
/// The longest snippet or signature an agent may give, in characters.
const MAX_TEXT: usize = 20_000;
/// The longest name of a snippet or a theme.
const MAX_NAME: usize = 60;

/// What the Agent reads as the tool's error: what happened and what to do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal(pub String);

impl From<Error> for Refusal {
    fn from(e: Error) -> Self {
        Refusal(match e {
            Error::Auth(_) => {
                "The account needs sign-in in Hyperbox. Ask the person to sign in again \
                 (Hyperbox › Settings › Accounts), then retry."
                    .into()
            }
            Error::Offline(m) => format!(
                "Offline: {m} Hyperbox keeps changes and sends them when the account is online."
            ),
            Error::Server { message, .. } => {
                format!("The mail server is busy ({message}). Try again in a few minutes.")
            }
            Error::Rejected(m) => format!("{m} Do not retry this call."),
            Error::NotFound(m) => format!("Not found: {m}"),
            Error::Invalid(m) => m,
            other => other.to_string(),
        })
    }
}

type Outcome = Result<Value, Refusal>;

fn refuse<T>(text: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal(text.into()))
}

pub struct Hub<H> {
    pub agents: Arc<Agents>,
    pub host: Arc<H>,
}

impl<H: Host> Hub<H> {
    pub fn new(agents: Arc<Agents>, host: Arc<H>) -> Self {
        Self { agents, host }
    }

    /// The columns of the access table: the Accounts now.
    pub fn columns(&self) -> Vec<Column> {
        self.host
            .accounts()
            .into_iter()
            .map(|a| Column {
                account: a.id,
                calendar: a.calendar,
                sends: a.sends,
            })
            .collect()
    }

    /// The tools that `agent` can use in at least one Account.
    pub fn tools_for(&self, agent: &Agent) -> Vec<Tool> {
        let now: BTreeSet<i64> = self.host.accounts().iter().map(|a| a.id.0).collect();
        let mut access = agent.access.clone();
        access.accounts.retain(|id, _| now.contains(id));
        tools::all()
            .into_iter()
            .filter(|t| access.any(t.needs))
            .collect()
    }

    /// Runs the tool `name` for the Agent `agent`.
    pub async fn call(&self, agent: i64, name: &str, args: Map<String, Value>) -> Outcome {
        let agent = self.agents.agent(agent)?;
        self.agents.touch(agent.id);
        let Some(tool) = self.tools_for(&agent).into_iter().find(|t| t.name == name) else {
            return match tools::find(name) {
                Some(tool) => refuse(no_access_anywhere(&agent, tool.needs)),
                None => refuse(format!("There is no tool named {name}.")),
            };
        };
        let a = Args(&args);
        match tool.name {
            "hyperbox_status" => self.status(&agent).await,
            "search_threads" => {
                let accounts = self.accounts_arg(&agent, &a, Action::Read)?;
                let limit = a.int("limit")?.unwrap_or(20).clamp(1, 50) as u32;
                let query = a.str("query")?.unwrap_or_default();
                Ok(self
                    .host
                    .search_threads(query, accounts, a.str("cursor")?, limit)
                    .await?)
            }
            "read_thread" => {
                let thread = a.id("thread", |id| matches!(id, Id::Thread(_)))?;
                let account = self.check(&agent, &thread, Action::Read).await?;
                let Id::Thread(n) = thread else {
                    unreachable!()
                };
                let full = a.bool("full")?.unwrap_or(false);
                let result = self.host.read_thread(n, full).await?;
                self.agents.log_read(agent.id, &self.names(&[account]));
                Ok(result)
            }
            "list_folders" => {
                let account = a.id("account", |id| matches!(id, Id::Account(_)))?;
                let Id::Account(n) = account else {
                    unreachable!()
                };
                self.allow(&agent, AccountId(n), Action::Read)?;
                Ok(self.host.list_folders(AccountId(n)).await?)
            }
            "find_people" => {
                let accounts = self.accounts_arg(&agent, &a, Action::Read)?;
                let limit = a.int("limit")?.unwrap_or(10).clamp(1, 25) as u32;
                let query = a.str("query")?.unwrap_or_default();
                Ok(self.host.find_people(query, accounts, limit).await?)
            }
            "get_attachment" => {
                let message = a.id("message", |id| matches!(id, Id::Message(_)))?;
                self.check(&agent, &message, Action::Read).await?;
                let Id::Message(n) = message else {
                    unreachable!()
                };
                let part = a.str("part")?.unwrap_or_default();
                Ok(self.host.get_attachment(n, part).await?)
            }
            "organize_threads" => self.organize(&agent, &a).await,
            "undo" => {
                let id = a.id("undo", |id| matches!(id, Id::Activity(_)))?;
                let Id::Activity(n) = id else { unreachable!() };
                self.undo(n, Some(agent.id)).await?;
                Ok(json!({"undone": id.to_string()}))
            }
            "list_drafts" => {
                let accounts = self.accounts_arg(&agent, &a, Action::Draft)?;
                Ok(self.host.list_drafts(accounts).await?)
            }
            "create_draft" => self.create_draft(&agent, &a).await,
            "update_draft" => {
                let draft = a.id("draft", |id| matches!(id, Id::Draft(_)))?;
                let account = self.check(&agent, &draft, Action::Draft).await?;
                let Id::Draft(key) = draft.clone() else {
                    unreachable!()
                };
                let input = DraftInput {
                    to: a.list("to")?,
                    cc: a.list("cc")?,
                    bcc: a.list("bcc")?,
                    subject: a.str("subject")?,
                    body: a.str("body")?,
                    ..DraftInput::default()
                };
                let written = self.host.update_draft(key, input).await?;
                let title = written.title.clone().unwrap_or_default();
                self.logged(
                    &agent,
                    written,
                    "pencil",
                    format!("Changed the draft “{title}”"),
                    &[account],
                    Some(draft.to_string()),
                )
            }
            "delete_draft" => {
                let draft = a.id("draft", |id| matches!(id, Id::Draft(_)))?;
                let account = self.check(&agent, &draft, Action::Draft).await?;
                let Id::Draft(key) = draft else {
                    unreachable!()
                };
                let written = self.host.delete_draft(key).await?;
                let title = written.title.clone().unwrap_or_default();
                self.logged(
                    &agent,
                    written,
                    "trash",
                    format!("Deleted the draft “{title}”"),
                    &[account],
                    None,
                )
            }
            "send_draft" | "cancel_send" => {
                let draft = a.id("draft", |id| matches!(id, Id::Draft(_)))?;
                self.check(&agent, &draft, Action::Send).await?;
                refuse(NO_APPROVAL)
            }
            "respond_to_invitation" => {
                let event = a.id("event", |id| matches!(id, Id::Event(_)))?;
                self.check(&agent, &event, Action::Answer).await?;
                refuse(NO_APPROVAL)
            }
            "list_events" => {
                let accounts = self.accounts_arg(&agent, &a, Action::See)?;
                let (start, end) = (a.time("start")?, a.time("end")?);
                let limit = a.int("limit")?.unwrap_or(50).clamp(1, 200) as u32;
                Ok(self
                    .host
                    .list_events(accounts, start, end, a.str("cursor")?, limit)
                    .await?)
            }
            "find_free_time" => {
                let accounts = self.accounts_arg(&agent, &a, Action::See)?;
                let (start, end) = (a.time("start")?, a.time("end")?);
                let minutes = a.int("minutes")?.unwrap_or(30).clamp(5, 1440) as u32;
                Ok(self
                    .host
                    .find_free_time(accounts, start, end, minutes)
                    .await?)
            }
            "create_event" => {
                let calendar = a.id("calendar", |id| matches!(id, Id::Calendar(_)))?;
                if a.list("guests")?.is_some_and(|g| !g.is_empty()) {
                    self.check(&agent, &calendar, Action::Invite).await?;
                    return refuse(NO_APPROVAL);
                }
                let account = self.check(&agent, &calendar, Action::Add).await?;
                let Id::Calendar(n) = calendar else {
                    unreachable!()
                };
                let input = EventInput {
                    calendar: n,
                    title: a.str("title")?.unwrap_or_default(),
                    start_ms: a.time("start")?,
                    end_ms: a.time("end")?,
                };
                let title = input.title.trim().to_owned();
                let written = self.host.create_event(input).await?;
                let open = written.result["event"].as_str().map(str::to_owned);
                self.logged(
                    &agent,
                    written,
                    "calendar",
                    format!("Added the event “{title}”"),
                    &[account],
                    open,
                )
            }
            "update_event" => {
                let event = a.id("event", |id| matches!(id, Id::Event(_)))?;
                let account = self.check(&agent, &event, Action::Change).await?;
                let Id::Event(n) = event else { unreachable!() };
                if self.host.event_has_guests(n).await? {
                    return refuse(NO_APPROVAL);
                }
                if a.str("scope")?.is_some_and(|s| s != "this") {
                    return refuse(
                        "Hyperbox can change only this occurrence for now (scope: this). \
                         The person can change the series in Hyperbox.",
                    );
                }
                let edit = EventEdit {
                    title: a.str("title")?,
                    start_ms: a.opt_time("start")?,
                    end_ms: a.opt_time("end")?,
                };
                let written = self.host.update_event(n, edit).await?;
                let title = written.title.clone().unwrap_or_default();
                self.logged(
                    &agent,
                    written,
                    "calendar",
                    format!("Changed the event “{title}”"),
                    &[account],
                    Some(event.to_string()),
                )
            }
            "delete_event" => {
                let event = a.id("event", |id| matches!(id, Id::Event(_)))?;
                let account = self.check(&agent, &event, Action::Delete).await?;
                let Id::Event(n) = event else { unreachable!() };
                if self.host.event_has_guests(n).await? {
                    return refuse(NO_APPROVAL);
                }
                let scope = a.str("scope")?.unwrap_or_else(|| "this".into());
                if !matches!(scope.as_str(), "this" | "following" | "all") {
                    return refuse("Use the scope this, following or all.");
                }
                let written = self.host.delete_event(n, scope).await?;
                let title = written.title.clone().unwrap_or_default();
                self.logged(
                    &agent,
                    written,
                    "trash",
                    format!("Deleted the event “{title}”"),
                    &[account],
                    None,
                )
            }
            "get_settings" => self.get_settings(&agent).await,
            "change_settings" => self.change_settings(&agent, &a).await,
            "list_themes" => {
                self.allow_hyperbox(&agent, Action::Appearance)?;
                let themes = self.host.list_themes().await?;
                let in_use = self.read_keys(&["theme", "theme_light"]).await?;
                Ok(json!({"themes": themes, "theme": in_use[0], "light_theme": in_use[1]}))
            }
            "create_theme" | "update_theme" => {
                self.allow_hyperbox(&agent, Action::Appearance)?;
                let id = if tool.name == "update_theme" {
                    Some(self.own_theme(&a.str("theme")?.unwrap_or_default()).await?)
                } else {
                    None
                };
                let input = ThemeInput {
                    name: a
                        .text("name", MAX_NAME)?
                        .filter(|n| !n.trim().is_empty())
                        .map(|n| n.trim().to_owned()),
                    dark: a.object("dark")?,
                    light: a.object("light")?,
                };
                if id.is_none()
                    && (input.name.is_none() || input.dark.is_none() || input.light.is_none())
                {
                    return refuse("Give name, dark and light: every theme has both versions.");
                }
                let written = self.host.save_theme(id.clone(), input).await?;
                let title = written.title.clone().unwrap_or_default();
                let text = match id {
                    Some(_) => format!("Changed the theme “{title}”"),
                    None => format!("Made the theme “{title}”"),
                };
                self.logged(&agent, written, "droplet", text, &[], None)
            }
            "delete_theme" => {
                self.allow_hyperbox(&agent, Action::Appearance)?;
                let id = self.own_theme(&a.str("theme")?.unwrap_or_default()).await?;
                let written = self.host.delete_theme(id).await?;
                let title = written.title.clone().unwrap_or_default();
                self.logged(
                    &agent,
                    written,
                    "trash",
                    format!("Deleted the theme “{title}”"),
                    &[],
                    None,
                )
            }
            "use_theme" => {
                self.allow_hyperbox(&agent, Action::Appearance)?;
                let themes = self.host.list_themes().await?;
                let name_of = |id: &str| {
                    themes
                        .iter()
                        .find(|t| t["id"] == id)
                        .map(|t| t["name"].as_str().unwrap_or(id).to_owned())
                };
                let theme = a.str("theme")?.unwrap_or_default();
                let Some(name) = name_of(&theme) else {
                    return refuse(format!("{theme} is not a theme id from list_themes."));
                };
                let mut values = vec![(stored("theme"), json!(theme))];
                if let Some(light) = a.str("light_theme")? {
                    if !light.is_empty() && name_of(&light).is_none() {
                        return refuse(format!("{light} is not a theme id from list_themes."));
                    }
                    values.push((stored("theme_light"), json!(light)));
                }
                let written = self.host.write_settings(values).await?;
                self.logged(
                    &agent,
                    written,
                    "droplet",
                    format!("Put the theme “{name}” in use"),
                    &[],
                    None,
                )
            }
            "get_signatures" => {
                let account = self.account_arg(&a)?;
                self.allow(&agent, account, Action::Signatures)?;
                Ok(self.host.signatures(account).await?)
            }
            "set_signature" => {
                let account = self.account_arg(&a)?;
                self.allow(&agent, account, Action::Signatures)?;
                let input = SignatureInput {
                    address: a.text("address", 320)?,
                    text: a.text("text", MAX_TEXT)?,
                    html: a.text("html", 5 * MAX_TEXT)?,
                    design: a.text("design", 20)?,
                    fields: a.object("fields")?,
                    accent: a.text("accent", 20)?,
                    link_style: a.text("link_style", 20)?,
                    logo_size: a.text("logo_size", 4)?,
                    remove: a.bool("remove")?.unwrap_or(false),
                    for_new: a.bool("for_new")?,
                    for_replies: a.bool("for_replies")?,
                    above_quote: a.bool("above_quote")?,
                };
                if input.text.is_some() && input.html.is_some() {
                    return refuse("Give text or html, not both.");
                }
                if input.switches_only()
                    && [input.for_new, input.for_replies, input.above_quote]
                        .iter()
                        .all(Option::is_none)
                {
                    return refuse(
                        "Give what changes: fields, design, accent, link_style, logo_size, text \
                         or html, a switch, or remove.",
                    );
                }
                let written = self.host.set_signature(account, input).await?;
                let title = written.title.clone().unwrap_or_default();
                self.logged(
                    &agent,
                    written,
                    "pencil",
                    format!("Changed the signature of {title}"),
                    &[account],
                    None,
                )
            }
            "list_snippets" => {
                self.allow_hyperbox(&agent, Action::Compose)?;
                Ok(self.host.snippets().await?)
            }
            "create_snippet" | "change_snippet" | "delete_snippet" => {
                self.allow_hyperbox(&agent, Action::Compose)?;
                let name = a
                    .text("name", 200)?
                    .map(|n| n.trim().to_owned())
                    .filter(|n| !n.is_empty())
                    .ok_or_else(|| Refusal("Give the snippet's name.".into()))?;
                let input = || -> Result<SnippetInput, Refusal> {
                    let input = SnippetInput {
                        name: a
                            .text(
                                if tool.name == "create_snippet" {
                                    "name"
                                } else {
                                    "new_name"
                                },
                                MAX_NAME,
                            )?
                            .map(|n| n.trim().to_owned()),
                        subject: a.text("subject", 200)?,
                        text: a.text("text", MAX_TEXT)?,
                        html: a.text("html", 5 * MAX_TEXT)?,
                    };
                    if input.text.is_some() && input.html.is_some() {
                        return refuse("Give text or html, not both.");
                    }
                    if input.name.as_deref() == Some("") {
                        return refuse("A snippet needs a name: the composer finds it by name.");
                    }
                    Ok(input)
                };
                let (change, icon, text) = match tool.name {
                    "create_snippet" => (
                        SnippetChange::Create(input()?),
                        "pencil",
                        format!("Added the snippet “{name}”"),
                    ),
                    "change_snippet" => (
                        SnippetChange::Change(name.clone(), input()?),
                        "pencil",
                        format!("Changed the snippet “{name}”"),
                    ),
                    _ => (
                        SnippetChange::Delete(name.clone()),
                        "trash",
                        format!("Deleted the snippet “{name}”"),
                    ),
                };
                let written = self.host.change_snippet(change).await?;
                self.logged(&agent, written, icon, text, &[], None)
            }
            "open_in_hyperbox" => {
                let id = a.id("id", |id| {
                    matches!(id, Id::Thread(_) | Id::Draft(_) | Id::Event(_))
                })?;
                let action = match id {
                    Id::Event(_) => Action::See,
                    Id::Draft(_) => Action::Draft,
                    _ => Action::Read,
                };
                self.check(&agent, &id, action).await?;
                self.host.open(id).await?;
                Ok(json!({"shown": true}))
            }
            other => refuse(format!("There is no tool named {other}.")),
        }
    }

    /// Undoes a line of Recent activity: from the person (`agent` none) or from the Agent that
    /// made it. A failed undo can be tried again.
    pub async fn undo(&self, activity: i64, agent: Option<i64>) -> Result<(), Refusal> {
        let steps = self.agents.take_undo(activity, agent)?;
        if let Err(e) = self.host.undo(steps).await {
            self.agents.restore_undo(activity);
            return Err(e.into());
        }
        Ok(())
    }

    async fn status(&self, agent: &Agent) -> Outcome {
        let accounts: Vec<AccountInfo> = self
            .host
            .accounts()
            .into_iter()
            .filter(|a| {
                agent.access.allows(a.id, Action::Read) || agent.access.allows(a.id, Action::See)
            })
            .collect();
        let ids: Vec<AccountId> = accounts.iter().map(|a| a.id).collect();
        let mut status = self.host.status(ids).await?;
        if let Some(list) = status["accounts"].as_array_mut() {
            for entry in list {
                let Some(Id::Account(n)) = entry["id"].as_str().and_then(Id::parse) else {
                    continue;
                };
                let allowed: Vec<&str> = Action::all()
                    .filter(|&x| agent.access.allows(AccountId(n), x))
                    .map(Action::key)
                    .collect();
                entry["you_may"] = json!(allowed);
            }
        }
        let boxes: Vec<&str> = Action::HYPERBOX
            .into_iter()
            .filter(|&b| agent.access.allows_hyperbox(b))
            .map(Action::key)
            .collect();
        status["hyperbox_may"] = json!(boxes);
        if !boxes.is_empty() {
            status["settings"] = json!(
                "get_settings lists the settings you may change. Settings › AI, the accounts, \
                 sync, General and Advanced stay with the person."
            );
        }
        status["outward_actions"] = json!(
            "Sending, answering invitations, inviting people and changing events that have \
             guests need the person's approval, which this version cannot ask for: those \
             calls are refused."
        );
        Ok(status)
    }

    /// The settings of the boxes the Agent has, with their values now.
    async fn get_settings(&self, agent: &Agent) -> Outcome {
        let keys: Vec<&settings::Key> = settings::KEYS
            .iter()
            .filter(|k| agent.access.allows_hyperbox(k.needs))
            .collect();
        if keys.is_empty() {
            return refuse(no_access_anywhere(agent, &Action::HYPERBOX));
        }
        let values = self
            .host
            .read_settings(keys.iter().map(|k| stored(k.name)).collect())
            .await?;
        let mut out = Map::new();
        for (key, value) in keys.iter().zip(values) {
            let value = match key.kind {
                Kind::ByAccount(_) => self.by_account_shown(key, &value),
                _ => key.shown(&value),
            };
            out.insert(
                key.name.into(),
                json!({"value": value, "allowed": key.allowed(), "about": key.about}),
            );
        }
        Ok(json!({"settings": out}))
    }

    /// `{ "acc_…": choice | "same" }` for each Account now.
    fn by_account_shown(&self, key: &settings::Key, stored: &Value) -> Value {
        let map: Map<String, Value> = key
            .shown(stored)
            .as_str()
            .and_then(|t| serde_json::from_str::<Value>(t).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let Kind::ByAccount(list) = key.kind else {
            return Value::Null;
        };
        let accounts: Map<String, Value> = self
            .host
            .accounts()
            .iter()
            .map(|a| {
                let choice = map
                    .get(&settings::account_key(a.id.0, &a.address))
                    .and_then(Value::as_str)
                    .and_then(|s| list.iter().find(|(_, st)| *st == s).map(|(t, _)| *t))
                    .unwrap_or("same");
                (Id::Account(a.id.0).to_string(), json!(choice))
            })
            .collect();
        Value::Object(accounts)
    }

    async fn change_settings(&self, agent: &Agent, a: &Args<'_>) -> Outcome {
        let Some(changes) = a.0.get("changes").and_then(Value::as_object) else {
            return refuse("Give changes: an object of setting names and values.");
        };
        if changes.is_empty() || changes.len() > settings::KEYS.len() {
            return refuse("Give 1 or more settings from get_settings in changes.");
        }
        // Every check before the first change: a refusal changes nothing.
        let mut keys = Vec::with_capacity(changes.len());
        for (name, value) in changes {
            let Some(key) = settings::key(name) else {
                return refuse(format!(
                    "There is no setting named {}. get_settings lists the settings you may \
                     change; Settings › AI, the accounts, sync, General and Advanced stay with \
                     the person.",
                    name.chars().take(60).collect::<String>()
                ));
            };
            self.allow_hyperbox(agent, key.needs)?;
            keys.push((key, value));
        }
        let mut themes: Option<Vec<Value>> = None;
        let mut values = Vec::with_capacity(keys.len());
        for (key, value) in &keys {
            let new = match key.kind {
                Kind::ByAccount(_) => {
                    let now = self.host.read_settings(vec![stored(key.name)]).await?;
                    let accounts = self.host.accounts();
                    key.by_account(&now[0], value, |id| match Id::parse(id) {
                        Some(Id::Account(n)) => accounts
                            .iter()
                            .find(|a| a.id.0 == n)
                            .map(|a| settings::account_key(n, &a.address)),
                        _ => None,
                    })
                }
                _ => key.parse(value),
            }
            .map_err(Refusal)?;
            if let (Kind::Theme { .. }, Some(id)) = (key.kind, new.as_str())
                && !id.is_empty()
            {
                if themes.is_none() {
                    themes = Some(self.host.list_themes().await?);
                }
                if !themes.iter().flatten().any(|t| t["id"] == id) {
                    return refuse(format!("{id} is not a theme id from list_themes."));
                }
            }
            values.push((stored(key.name), new));
        }
        let names: Vec<&str> = keys.iter().map(|(k, _)| k.name).collect();
        let written = self.host.write_settings(values).await?;
        let text = match names.as_slice() {
            [one] => format!("Changed the setting {one}"),
            many => format!("Changed {} settings: {}", many.len(), many.join(", ")),
        };
        let mut written = written;
        written.result = json!({"changed": names});
        self.logged(agent, written, "sliders", text, &[], None)
    }

    /// The shown values of `names`, in order.
    async fn read_keys(&self, names: &[&str]) -> Result<Vec<Value>, Refusal> {
        let values = self
            .host
            .read_settings(names.iter().map(|n| stored(n)).collect())
            .await?;
        Ok(names
            .iter()
            .zip(values)
            .map(|(n, v)| settings::key(n).map_or(Value::Null, |k| k.shown(&v)))
            .collect())
    }

    /// `id` when it is one of the person's themes.
    async fn own_theme(&self, id: &str) -> Result<String, Refusal> {
        let themes = self.host.list_themes().await?;
        match themes.iter().find(|t| t["id"] == id) {
            Some(t) if t["kind"] == "custom" => Ok(id.to_owned()),
            Some(_) => refuse(
                "Hyperbox's own theme, Desktop and the stock themes cannot change. Make a \
                 theme with create_theme instead.",
            ),
            None => refuse(format!(
                "{} is not a theme id from list_themes.",
                id.chars().take(120).collect::<String>()
            )),
        }
    }

    /// The `account` argument: an Account now.
    fn account_arg(&self, a: &Args<'_>) -> Result<AccountId, Refusal> {
        let id = a.id("account", |id| matches!(id, Id::Account(_)))?;
        let Id::Account(n) = id else { unreachable!() };
        if !self.host.accounts().iter().any(|a| a.id.0 == n) {
            return refuse(format!("{id} is not an account id from hyperbox_status."));
        }
        Ok(AccountId(n))
    }

    fn allow_hyperbox(&self, agent: &Agent, action: Action) -> Result<(), Refusal> {
        if agent.access.allows_hyperbox(action) {
            return Ok(());
        }
        refuse(format!(
            "No access: {} may not do this. The person can allow it in Hyperbox › Settings › \
             AI › {} (the box “{}” in the Hyperbox group). Do not retry before that.",
            agent.name,
            agent.name,
            action.label()
        ))
    }

    async fn organize(&self, agent: &Agent, a: &Args<'_>) -> Outcome {
        let action = a.str("action")?.unwrap_or_default();
        let folder = |key| -> Result<Option<i64>, Refusal> {
            Ok(match a.str(key)? {
                Some(text) => match Id::parse(&text) {
                    Some(Id::Folder(n)) => Some(n),
                    _ => return refuse(format!("{key} must be a folder id (fld_…).")),
                },
                None => None,
            })
        };
        let need_folder = || -> Result<i64, Refusal> {
            folder("folder")?.map_or_else(|| refuse("Give a folder id (fld_…) in folder."), Ok)
        };
        let (organize, needs) = match action.as_str() {
            "read" => (Organize::Read, Action::Flags),
            "unread" => (Organize::Unread, Action::Flags),
            "star" => (Organize::Star, Action::Flags),
            "unstar" => (Organize::Unstar, Action::Flags),
            "archive" => (Organize::Archive, Action::Move),
            "unarchive" => (Organize::Unarchive, Action::Move),
            "move" => (
                Organize::Move {
                    to: need_folder()?,
                    from: folder("from")?,
                },
                Action::Move,
            ),
            "add_folder" => (Organize::AddFolder(need_folder()?), Action::Move),
            "remove_folder" => (Organize::RemoveFolder(need_folder()?), Action::Move),
            "trash" => (Organize::Trash, Action::Trash),
            _ => return refuse("Choose an action from the list in the tool's description."),
        };
        let threads = a.ids("threads", |id| matches!(id, Id::Thread(_)))?;
        // Every check before the first change: a refusal changes nothing.
        let mut owners = Vec::with_capacity(threads.len());
        for thread in &threads {
            owners.push(self.check(agent, thread, needs).await?);
            for f in [folder("folder")?, folder("from")?].into_iter().flatten() {
                if self.host.owner(&Id::Folder(f)).await? != *owners.last().unwrap_or(&AccountId(0))
                {
                    return refuse(format!(
                        "{} is in another account than {thread}.",
                        Id::Folder(f)
                    ));
                }
            }
        }
        let mut done = Vec::new();
        let mut steps = Vec::new();
        let mut failed = Value::Null;
        for (thread, account) in threads.iter().zip(&owners) {
            let Id::Thread(n) = thread else { continue };
            match self.host.organize(*n, organize).await {
                Ok(undo) => {
                    done.push((thread.to_string(), *account));
                    // Each Thread's steps are a list: the batch's undo is one list of them all.
                    match undo {
                        Some(Value::Array(list)) => steps.extend(list),
                        Some(step) => steps.push(step),
                        None => {}
                    }
                }
                Err(e) => {
                    failed = json!({"thread": thread.to_string(), "error": Refusal::from(e).0});
                    break;
                }
            }
        }
        let accounts: Vec<AccountId> = done.iter().map(|(_, a)| *a).collect();
        let undo = if done.is_empty() {
            None
        } else {
            let entry = Entry {
                icon: match organize {
                    Organize::Archive => "archive",
                    Organize::Trash => "trash",
                    Organize::Star | Organize::Unstar => "star",
                    Organize::Read | Organize::Unread => "mail",
                    _ => "folder",
                },
                text: organize_text(organize, done.len()),
                accounts: self.names(&accounts),
                undo: (!steps.is_empty()).then(|| json!(steps)),
                open: None,
            };
            let undoable = entry.undo.is_some();
            let line = self.agents.log(agent.id, entry)?;
            undoable.then(|| Id::Activity(line).to_string())
        };
        let mut result = json!({
            "done": done.iter().map(|(t, _)| t).collect::<Vec<_>>(),
            "failed": failed,
            "not_tried": threads.len() - done.len() - usize::from(!failed.is_null()),
        });
        if let Some(undo) = undo {
            result["undo"] = json!(undo);
        }
        Ok(result)
    }

    async fn create_draft(&self, agent: &Agent, a: &Args<'_>) -> Outcome {
        let kind = a.str("kind")?.unwrap_or_else(|| "new".into());
        let mut input = DraftInput {
            kind: kind.clone(),
            to: a.list("to")?,
            cc: a.list("cc")?,
            bcc: a.list("bcc")?,
            subject: a.str("subject")?,
            body: a.str("body")?,
            ..DraftInput::default()
        };
        let account = match kind.as_str() {
            "new" => {
                let id = a.id("account", |id| matches!(id, Id::Account(_)))?;
                let Id::Account(n) = id else { unreachable!() };
                input.account = Some(AccountId(n));
                AccountId(n)
            }
            "reply" | "reply_all" | "forward" => {
                let message = a.id("message", |id| matches!(id, Id::Message(_)))?;
                let account = self.check(agent, &message, Action::Read).await?;
                let Id::Message(n) = message else {
                    unreachable!()
                };
                input.message = Some(n);
                account
            }
            _ => return refuse("kind is new, reply, reply_all or forward."),
        };
        self.allow(agent, account, Action::Draft)?;
        let written = self.host.create_draft(input).await?;
        let title = written.title.clone().unwrap_or_default();
        let open = written.result["draft"].as_str().map(str::to_owned);
        self.logged(
            agent,
            written,
            "pencil",
            format!("Wrote the draft “{title}”"),
            &[account],
            open,
        )
    }

    fn logged(
        &self,
        agent: &Agent,
        written: crate::host::Written,
        icon: &'static str,
        text: String,
        accounts: &[AccountId],
        open: Option<String>,
    ) -> Outcome {
        let mut result = written.result;
        let undoable = written.undo.is_some();
        let line = self.agents.log(
            agent.id,
            Entry {
                icon,
                text,
                accounts: self.names(accounts),
                undo: written.undo,
                open,
            },
        )?;
        if undoable && let Some(object) = result.as_object_mut() {
            object.insert("undo".into(), json!(Id::Activity(line).to_string()));
        }
        Ok(result)
    }

    /// The owner of `id`, when the Agent may do `action` there.
    async fn check(&self, agent: &Agent, id: &Id, action: Action) -> Result<AccountId, Refusal> {
        let account = self.host.owner(id).await?;
        self.allow(agent, account, action)?;
        Ok(account)
    }

    fn allow(&self, agent: &Agent, account: AccountId, action: Action) -> Result<(), Refusal> {
        if agent.access.allows(account, action) {
            return Ok(());
        }
        let name = self
            .host
            .accounts()
            .into_iter()
            .find(|a| a.id == account)
            .map_or_else(|| Id::Account(account.0).to_string(), |a| a.name);
        let base = action.base();
        let what = if action != base && !agent.access.allows(account, base) {
            format!("“{}” and “{}”", base.label(), action.label())
        } else {
            format!("“{}”", action.label())
        };
        refuse(format!(
            "No access: {} may not do this in {name}. The person can allow it in Hyperbox › \
             Settings › AI › {} (the box {what} for {name}). Do not retry before that.",
            agent.name, agent.name
        ))
    }

    /// The `accounts` argument, or every Account the Agent may do `action` in.
    fn accounts_arg(
        &self,
        agent: &Agent,
        a: &Args<'_>,
        action: Action,
    ) -> Result<Vec<AccountId>, Refusal> {
        let now: Vec<AccountId> = self.host.accounts().iter().map(|a| a.id).collect();
        match a.list("accounts")? {
            Some(list) if !list.is_empty() => list
                .iter()
                .map(|text| match Id::parse(text) {
                    Some(Id::Account(n)) if now.contains(&AccountId(n)) => {
                        self.allow(agent, AccountId(n), action)?;
                        Ok(AccountId(n))
                    }
                    _ => refuse(format!("{text} is not an account id from hyperbox_status.")),
                })
                .collect(),
            _ => Ok(now
                .into_iter()
                .filter(|&id| agent.access.allows(id, action))
                .collect()),
        }
    }

    /// "Gmail", "Gmail and Fastmail", "Gmail, Fastmail and Work".
    fn names(&self, accounts: &[AccountId]) -> String {
        let all = self.host.accounts();
        let mut names: Vec<String> = Vec::new();
        for id in accounts {
            if let Some(a) = all.iter().find(|a| a.id == *id)
                && !names.contains(&a.name)
            {
                names.push(a.name.clone());
            }
        }
        match names.as_slice() {
            [] => String::new(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        }
    }
}

fn threads(n: usize) -> String {
    if n == 1 {
        "1 thread".into()
    } else {
        format!("{n} threads")
    }
}

fn organize_text(action: Organize, n: usize) -> String {
    let t = threads(n);
    match action {
        Organize::Read => format!("Marked {t} read"),
        Organize::Unread => format!("Marked {t} unread"),
        Organize::Star => format!("Starred {t}"),
        Organize::Unstar => format!("Unstarred {t}"),
        Organize::Archive => format!("Archived {t}"),
        Organize::Unarchive => format!("Moved {t} to the Inbox"),
        Organize::Move { .. } => format!("Moved {t}"),
        Organize::AddFolder(_) => format!("Added a folder to {t}"),
        Organize::RemoveFolder(_) => format!("Took a folder from {t}"),
        Organize::Trash => format!("Moved {t} to the trash"),
    }
}

/// Where the key `name` of [`settings::KEYS`] is stored.
fn stored(name: &str) -> Stored {
    let key = settings::key(name).expect("a key of settings::KEYS");
    Stored {
        category: key.category.into(),
        name: key.stored.into(),
    }
}

fn no_access_anywhere(agent: &Agent, needs: &[Action]) -> String {
    let boxes: Vec<String> = needs.iter().map(|a| format!("“{}”", a.label())).collect();
    let (scope, group) = if needs
        .iter()
        .all(|a| a.group() == crate::access::Group::Hyperbox)
    {
        ("", " in the Hyperbox group")
    } else {
        (" in any account", "")
    };
    format!(
        "No access: {} may not use this tool{scope}. The person can allow it in Hyperbox › \
         Settings › AI › {} (the box {}{group}).",
        agent.name,
        agent.name,
        boxes.join(" or ")
    )
}

/// The call's arguments, with errors an Agent can act on.
struct Args<'a>(&'a Map<String, Value>);

impl Args<'_> {
    fn str(&self, key: &str) -> Result<Option<String>, Refusal> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => refuse(format!("{key} must be text.")),
        }
    }

    /// Text of at most `max` characters.
    fn text(&self, key: &str, max: usize) -> Result<Option<String>, Refusal> {
        match self.str(key)? {
            Some(text) if text.chars().count() > max => {
                refuse(format!("{key} is longer than {max} characters."))
            }
            other => Ok(other),
        }
    }

    fn object(&self, key: &str) -> Result<Option<Value>, Refusal> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v @ Value::Object(_)) => Ok(Some(v.clone())),
            Some(_) => refuse(format!("{key} must be an object.")),
        }
    }

    fn bool(&self, key: &str) -> Result<Option<bool>, Refusal> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => refuse(format!("{key} must be true or false.")),
        }
    }

    fn int(&self, key: &str) -> Result<Option<i64>, Refusal> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v
                .as_i64()
                .map(Some)
                .ok_or_else(|| Refusal(format!("{key} must be a whole number."))),
        }
    }

    fn list(&self, key: &str) -> Result<Option<Vec<String>>, Refusal> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| Refusal(format!("{key} must be a list of text.")))
                })
                .collect::<Result<_, _>>()
                .map(Some),
            Some(_) => refuse(format!("{key} must be a list of text.")),
        }
    }

    fn id(&self, key: &str, kind: impl Fn(&Id) -> bool) -> Result<Id, Refusal> {
        let text = self
            .str(key)?
            .ok_or_else(|| Refusal(format!("Give {key}.")))?;
        Id::parse(&text)
            .filter(|id| kind(id))
            .ok_or_else(|| Refusal(format!("{text} is not a valid id for {key}.")))
    }

    fn ids(&self, key: &str, kind: impl Fn(&Id) -> bool) -> Result<Vec<Id>, Refusal> {
        let list = self.list(key)?.unwrap_or_default();
        if list.is_empty() || list.len() > MAX_BATCH {
            return refuse(format!("Give 1 to {MAX_BATCH} ids in {key}."));
        }
        let mut ids: Vec<Id> = Vec::with_capacity(list.len());
        for text in list {
            let id = Id::parse(&text)
                .filter(|id| kind(id))
                .ok_or_else(|| Refusal(format!("{text} is not a valid id for {key}.")))?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    fn opt_time(&self, key: &str) -> Result<Option<i64>, Refusal> {
        self.str(key)?
            .map(|text| {
                text.parse::<jiff::Timestamp>()
                    .map(|t| t.as_millisecond())
                    .map_err(|_| {
                        Refusal(format!(
                            "{key} must be an RFC 3339 time with an offset, such as \
                             2026-12-07T10:00:00+01:00."
                        ))
                    })
            })
            .transpose()
    }

    fn time(&self, key: &str) -> Result<i64, Refusal> {
        self.opt_time(key)?
            .ok_or_else(|| Refusal(format!("Give {key}.")))
    }
}
