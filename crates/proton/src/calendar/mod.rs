//! Proton Calendar as a [`CalendarSource`]. Each event is returned as iCalendar text built
//! from its decrypted cards, so the engine expands recurring series and stores the same
//! objects as for CalDAV and Google.

mod api;
mod convert;
mod crypto;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hyperbox_auth::Secrets;
use hyperbox_core::contract::calendar::{
    CalendarCapabilities, CalendarCursor, CalendarInfo, CalendarItem, CalendarObject, CalendarPage,
    CalendarRange, CalendarSource, Coverage, ItemKey, ObjectInfo, Rsvp, Scheduling, WriteResult,
    Written,
};
use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auth;
use crate::auth::ProtonAccount;
use crypto::CalendarKeys;

const PREFIX: &str = "proton-cal1:";
/// Proton refuses event queries of 50 days or more; 44 leaves a safe margin.
const CHUNK_SECONDS: i64 = 44 * 86_400;
const POLL: Duration = Duration::from_secs(300);

/// One Proton Account's calendars.
pub struct ProtonCalendar {
    account: AccountId,
    secrets: Arc<dyn Secrets>,
    route: Option<reqwest::Url>,
    inner: tokio::sync::OnceCell<Arc<ProtonAccount>>,
    keys: Mutex<HashMap<String, Arc<CalendarKeys>>>,
}

impl ProtonCalendar {
    pub fn new(secrets: Arc<dyn Secrets>, account: AccountId) -> Self {
        Self::with_route(secrets, account, None)
    }

    #[cfg(any(test, feature = "fake"))]
    pub fn routed(secrets: Arc<dyn Secrets>, account: AccountId, origin: &str) -> Result<Self> {
        let route = reqwest::Url::parse(origin)
            .map_err(|_| Error::Invalid("bad fake Proton address".into()))?;
        Ok(Self::with_route(secrets, account, Some(route)))
    }

    fn with_route(
        secrets: Arc<dyn Secrets>,
        account: AccountId,
        route: Option<reqwest::Url>,
    ) -> Self {
        Self {
            account,
            secrets,
            route,
            inner: tokio::sync::OnceCell::new(),
            keys: Mutex::new(HashMap::new()),
        }
    }

    async fn client(&self) -> Result<Arc<ProtonAccount>> {
        let account = self
            .inner
            .get_or_try_init(|| async {
                auth::resume(Arc::clone(&self.secrets), self.account, self.route.clone())
                    .await
                    .map(Arc::new)
            })
            .await?;
        Ok(Arc::clone(account))
    }

    async fn calendar_keys(
        &self,
        client: &ProtonAccount,
        calendar: &str,
    ) -> Result<Arc<CalendarKeys>> {
        if let Some(keys) = self
            .keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(calendar)
            .cloned()
        {
            return Ok(keys);
        }
        let bootstrap = api::bootstrap(&client.api, calendar).await?;
        let provider = crate::crypto::provider();
        let keys = Arc::new(crypto::unlock_calendar_keys(
            &provider,
            &client.keys,
            &bootstrap,
        )?);
        self.keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(calendar.to_owned(), Arc::clone(&keys));
        Ok(keys)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct State {
    tag: String,
    window_start: i64,
    window_end: i64,
    model_event_id: String,
    next_ms: i64,
    /// Event record ids already returned in this window, so a record that overlaps a chunk
    /// boundary is not returned twice.
    seen: Vec<String>,
    /// Every event record revision seen in this window: (record id, UID, revision). It gives
    /// one object revision for a whole Proton series (master and overrides).
    #[serde(default)]
    revisions: Vec<(String, String, String)>,
}

impl State {
    fn remember(&mut self, record: &str, uid: &str, revision: &str) {
        if record.is_empty() || revision.is_empty() {
            return;
        }
        if let Some(slot) = self.revisions.iter_mut().find(|(id, _, _)| id == record) {
            slot.1 = uid.to_owned();
            slot.2 = revision.to_owned();
        } else {
            self.revisions
                .push((record.to_owned(), uid.to_owned(), revision.to_owned()));
        }
    }

    fn revision_for(&self, uid: &str) -> String {
        combined_revision(
            self.revisions
                .iter()
                .filter(|(_, record_uid, _)| record_uid == uid)
                .map(|(id, _, revision)| (id.as_str(), revision.as_str())),
        )
    }
}

/// One revision for an event's records: the record's own revision when there is one, or a
/// stable list of every record's id and revision for a Proton series (master + overrides).
fn combined_revision<'a>(items: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let mut records: BTreeMap<&str, &str> = BTreeMap::new();
    for (id, revision) in items {
        if !id.is_empty() && !revision.is_empty() {
            records.insert(id, revision);
        }
    }
    if records.is_empty() {
        return String::new();
    }
    if records.len() == 1 {
        return records
            .values()
            .next()
            .copied()
            .unwrap_or_default()
            .to_owned();
    }
    let pairs: Vec<(&str, &str)> = records.into_iter().collect();
    serde_json::to_string(&pairs).unwrap_or_default()
}

fn lock_cursor(state: &State) -> Result<CalendarCursor> {
    let json = serde_json::to_string(state).map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(CalendarCursor(format!("{PREFIX}{json}")))
}

fn open_cursor(cursor: &CalendarCursor) -> Result<State> {
    cursor
        .0
        .strip_prefix(PREFIX)
        .and_then(|json| serde_json::from_str(json).ok())
        .filter(|s: &State| s.tag == PREFIX)
        .ok_or_else(|| Error::CursorExpired("the Proton calendar cursor is not readable".into()))
}

async fn snapshot_state(
    api: &crate::api::Api,
    calendar: &str,
    window: &CalendarRange,
) -> Result<State> {
    let model_event_id = api::latest_model_event_id(api, calendar).await?;
    Ok(State {
        tag: PREFIX.into(),
        window_start: window.start_ms,
        window_end: window.end_ms,
        model_event_id,
        next_ms: window.start_ms.max(0),
        seen: Vec::new(),
        revisions: Vec::new(),
    })
}

fn event_revision(event: &api::ApiEvent) -> String {
    event
        .last_edit_time
        .or(event.modify_time)
        .map(|t| t.to_string())
        .unwrap_or_default()
}

/// The calendar object `uid` as the server has it now, across the records of one series.
async fn current_object(
    client: &ProtonAccount,
    keys: &CalendarKeys,
    calendar: &str,
    uid: &str,
    me: &[&str],
) -> Result<Option<CalendarObject>> {
    let events = api::events_by_uid(&client.api, uid).await?;
    let provider = crate::crypto::provider();
    let mut master = None;
    let mut overrides = Vec::new();
    let mut handle = String::new();
    let mut revision = String::new();
    let mut master_revision = None;
    let mut records: Vec<(String, String)> = Vec::new();
    for event in events
        .into_iter()
        .filter(|e| e.calendar_id.is_empty() || e.calendar_id == calendar)
    {
        let floating = event
            .start_timezone
            .as_deref()
            .filter(|z| !z.is_empty())
            .unwrap_or("UTC");
        let ics = match crypto::decrypt_event(&provider, keys, &client.keys, &event) {
            Ok(ics) => ics,
            Err(_) => continue,
        };
        let id = if event.id.is_empty() {
            event.uid.clone()
        } else {
            event.id.clone()
        };
        let rev = event_revision(&event);
        let mut produced = false;
        for (_, items) in convert::convert_event(&ics, floating, &id, &rev, me, event.is_organizer)
        {
            for item in items {
                produced = true;
                if item.key.recurrence_id.is_none() {
                    if master_revision.is_none()
                        || rev > master_revision.clone().unwrap_or_default()
                    {
                        master_revision = Some(rev.clone());
                        handle = id.clone();
                        revision = rev.clone();
                        master = Some(item);
                    }
                } else {
                    overrides.push(item);
                }
            }
        }
        if produced {
            records.push((id, rev));
        }
    }
    if master.is_none() && overrides.is_empty() {
        return Ok(None);
    }
    let combined = combined_revision(records.iter().map(|(id, rev)| (id.as_str(), rev.as_str())));
    if !combined.is_empty() {
        revision = combined;
    }
    if revision.is_empty() {
        if let Some(item) = overrides.first() {
            revision = item.event.details.etag.clone();
        }
        if handle.is_empty()
            && let Some(item) = overrides.first().and_then(|o| o.instance.as_ref())
        {
            handle = item.clone();
        }
    }
    Ok(Some(CalendarObject {
        uid: uid.to_owned(),
        revision: (!revision.is_empty()).then_some(revision),
        handle,
        raw: None,
        master,
        overrides,
    }))
}

fn written_from_object(object: &CalendarObject) -> Written {
    let mut written = Written {
        revision: object.revision.clone(),
        handle: object.handle.clone(),
        ..Written::default()
    };
    for item in object.master.iter().chain(&object.overrides) {
        if !item.event.details.etag.is_empty() {
            written
                .items
                .push((item.key.clone(), item.event.details.etag.clone()));
        }
    }
    written
}

fn conflict_object(object: CalendarObject) -> WriteResult {
    WriteResult::Conflict(Box::new(object))
}

impl CalendarSource for ProtonCalendar {
    fn capabilities(&self) -> CalendarCapabilities {
        CalendarCapabilities {
            scheduling: Scheduling::None,
            conferences: Vec::new(),
            poll: POLL,
            writes: true,
        }
    }

    fn calendars(&self) -> BoxFuture<'_, Result<Vec<CalendarInfo>>> {
        Box::pin(async move {
            let client = self.client().await?;
            let calendars = api::list_calendars(&client.api).await?;
            let address_ids: HashSet<&str> = client
                .keys
                .addresses
                .iter()
                .map(|a| a.address_id.as_str())
                .collect();
            let emails: HashSet<String> = client
                .keys
                .addresses
                .iter()
                .map(|a| a.email.to_ascii_lowercase())
                .collect();
            let mut out = Vec::new();
            let mut primary_set = false;
            for calendar in calendars {
                if calendar.id.is_empty() {
                    continue;
                }
                let own = calendar
                    .members
                    .iter()
                    .find(|m| {
                        !m.address_id.is_empty() && address_ids.contains(m.address_id.as_str())
                    })
                    .or_else(|| {
                        calendar
                            .members
                            .iter()
                            .find(|m| emails.contains(&m.email.to_ascii_lowercase()))
                    });
                let Some(member) = own else {
                    continue;
                };
                let name = if !member.name.trim().is_empty() {
                    member.name.trim().to_owned()
                } else if !member.description.trim().is_empty() {
                    member.description.trim().to_owned()
                } else {
                    "Calendar".into()
                };
                let writable = member.permissions & 16 != 0;
                let primary = calendar.kind == 0 && writable && !primary_set;
                primary_set |= primary;
                out.push(CalendarInfo {
                    remote_id: calendar.id,
                    name,
                    primary,
                    writable,
                    color: member.color.clone().filter(|c| !c.trim().is_empty()),
                    timezone: None,
                });
            }
            Ok(out)
        })
    }

    fn changes<'a>(
        &'a self,
        calendar: &'a str,
        window: &'a CalendarRange,
        cursor: Option<&'a CalendarCursor>,
    ) -> BoxFuture<'a, Result<CalendarPage>> {
        Box::pin(async move {
            let client = self.client().await?;
            let mut state = match cursor {
                None => snapshot_state(&client.api, calendar, window).await?,
                Some(cursor) => {
                    let state = open_cursor(cursor)?;
                    if state.window_start != window.start_ms || state.window_end != window.end_ms {
                        snapshot_state(&client.api, calendar, window).await?
                    } else if state.next_ms >= state.window_end {
                        let latest = api::latest_model_event_id(&client.api, calendar).await?;
                        if latest == state.model_event_id {
                            return Ok(CalendarPage {
                                objects: Vec::new(),
                                items: Vec::new(),
                                removed: Vec::new(),
                                cursor: cursor.clone(),
                                more: false,
                                coverage: Coverage::Delta,
                                skipped: 0,
                            });
                        }
                        State {
                            model_event_id: latest,
                            next_ms: window.start_ms.max(0),
                            seen: Vec::new(),
                            revisions: Vec::new(),
                            ..state
                        }
                    } else {
                        state
                    }
                }
            };
            let keys = self.calendar_keys(&client, calendar).await?;
            let provider = crate::crypto::provider();
            let me: Vec<&str> = client
                .keys
                .addresses
                .iter()
                .map(|a| a.email.as_str())
                .collect();
            let start_ms = state.next_ms.clamp(0, state.window_end);
            let end_ms = (start_ms + CHUNK_SECONDS * 1000).min(state.window_end);
            let start_sec = start_ms / 1000;
            let end_sec = (end_ms + 999) / 1000;
            let mut objects: Vec<ObjectInfo> = Vec::new();
            let mut items: Vec<CalendarItem> = Vec::new();
            let mut skipped = 0usize;
            if end_sec > start_sec {
                let mut chunk_seen = HashSet::new();
                for kind in 0..4u32 {
                    let mut page = 0u32;
                    loop {
                        let response = api::events_page(
                            &client.api,
                            calendar,
                            start_sec,
                            end_sec,
                            "UTC",
                            kind,
                            page,
                        )
                        .await?;
                        for event in response.events {
                            let id = if !event.id.is_empty() {
                                event.id.clone()
                            } else if !event.uid.is_empty() {
                                event.uid.clone()
                            } else {
                                continue;
                            };
                            if !chunk_seen.insert(id.clone()) {
                                continue;
                            }
                            if state.seen.iter().any(|s| s == &id) {
                                continue;
                            }
                            let floating = event
                                .start_timezone
                                .as_deref()
                                .filter(|z| !z.is_empty())
                                .unwrap_or("UTC");
                            let ics =
                                match crypto::decrypt_event(&provider, &keys, &client.keys, &event)
                                {
                                    Ok(ics) => ics,
                                    Err(_) => {
                                        skipped += 1;
                                        continue;
                                    }
                                };
                            let handle = if event.id.is_empty() {
                                event.uid.clone()
                            } else {
                                event.id.clone()
                            };
                            let revision = event
                                .last_edit_time
                                .or(event.modify_time)
                                .map(|t| t.to_string())
                                .unwrap_or_default();
                            let converted = convert::convert_event(
                                &ics,
                                floating,
                                &handle,
                                &revision,
                                &me,
                                event.is_organizer,
                            );
                            if converted.is_empty() {
                                skipped += 1;
                                continue;
                            }
                            for (mut object, list) in converted {
                                state.remember(&id, &object.uid, &revision);
                                let combined = state.revision_for(&object.uid);
                                if !combined.is_empty() {
                                    object.revision = Some(combined);
                                }
                                objects.push(object);
                                items.extend(list);
                            }
                            state.seen.push(id);
                        }
                        if !response.more {
                            break;
                        }
                        page = page.saturating_add(1);
                        if page > 1000 {
                            return Err(Error::Server {
                                message: "Proton returned too many calendar pages".into(),
                                retry_after: None,
                            });
                        }
                    }
                }
            }
            state.next_ms = end_ms;
            let more = state.next_ms < state.window_end;
            let cursor = lock_cursor(&state)?;
            Ok(CalendarPage {
                objects,
                items,
                removed: Vec::new(),
                cursor,
                more,
                coverage: Coverage::Window,
                skipped,
            })
        })
    }

    fn put<'a>(
        &'a self,
        calendar: &'a str,
        object: &'a CalendarObject,
        previous: Option<&'a CalendarObject>,
        _request: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move {
            let client = self.client().await?;
            let keys = self.calendar_keys(&client, calendar).await?;
            let provider = crate::crypto::provider();
            let me: Vec<&str> = client
                .keys
                .addresses
                .iter()
                .map(|a| a.email.as_str())
                .collect();
            let raw = object.raw.as_deref().ok_or_else(|| {
                Error::Invalid("This event has no iCalendar text to write.".into())
            })?;
            let card_sets = crypto::split_event_cards(raw, &object.uid);
            if card_sets.is_empty() {
                return Err(Error::Invalid(
                    "This event has no event to write to Proton Calendar.".into(),
                ));
            }
            if previous.is_none() {
                let existing = api::events_by_uid(&client.api, &object.uid).await?;
                if existing.iter().any(|e| e.calendar_id == calendar)
                    && let Some(current) =
                        current_object(&client, &keys, calendar, &object.uid, &me).await?
                {
                    return Ok(WriteResult::Applied(written_from_object(&current)));
                }
                if existing
                    .iter()
                    .any(|e| !e.calendar_id.is_empty() && e.calendar_id != calendar)
                {
                    return Err(Error::Rejected(
                        "An event with this identifier already exists in another Proton calendar."
                            .into(),
                    ));
                }
            }
            let mut entries = Vec::new();
            let mut keys_in_order: Vec<ItemKey> = Vec::new();
            for cards in &card_sets {
                let rid = cards.recurrence_id.clone();
                let item = match &rid {
                    None => previous.and_then(|p| p.master.as_ref()),
                    Some(rid) => previous.and_then(|p| {
                        p.overrides
                            .iter()
                            .find(|i| i.key.recurrence_id.as_deref() == Some(rid.as_str()))
                    }),
                };
                let existing_id = previous.and_then(|p| {
                    let instance = item.and_then(|i| i.instance.clone());
                    if rid.is_none() {
                        match (p.handle.is_empty(), instance) {
                            // A series object's row handle may belong to one of its overrides; the
                            // master row's own instance names the master record. Before a create
                            // is refreshed, the instance is still the local client id.
                            (false, Some(inst)) if inst != p.uid && inst != p.handle => Some(inst),
                            (false, _) => Some(p.handle.clone()),
                            (true, inst) => inst,
                        }
                    } else {
                        instance
                    }
                    .filter(|id| !id.is_empty())
                });
                let item_key = ItemKey {
                    uid: object.uid.clone(),
                    recurrence_id: rid.clone(),
                };
                let current_event = if let Some(id) = &existing_id {
                    let current = api::event_by_id(&client.api, calendar, id).await?;
                    let expected = item
                        .map(|i| i.event.details.etag.clone())
                        .filter(|s| !s.is_empty())
                        .or_else(|| previous.and_then(|p| p.revision.clone()))
                        .unwrap_or_default();
                    let current_rev = event_revision(&current);
                    if !expected.is_empty() && current_rev != expected {
                        let conflict = current_object(&client, &keys, calendar, &object.uid, &me)
                            .await?
                            .ok_or_else(|| {
                                Error::NotFound("This event was deleted on another device.".into())
                            })?;
                        return Ok(conflict_object(conflict));
                    }
                    Some(current)
                } else {
                    None
                };
                let encrypted = crypto::encrypt_event(
                    &provider,
                    &keys,
                    &client.keys,
                    cards,
                    current_event.as_ref(),
                )?;
                let mut event_json = match &current_event {
                    Some(event) => json!({
                        "Permissions": event.permissions.unwrap_or(1),
                        "IsPersonalSingleEdit": event.is_personal_single_edit.unwrap_or(false),
                        "Notifications": event.notifications,
                        "Color": event.color,
                        "VideoConferencingData": event.video_conferencing_data,
                        "SharedEventContent": encrypted.shared_events,
                    }),
                    None => json!({
                        "Permissions": 1u32,
                        "IsPersonalSingleEdit": false,
                        "Notifications": serde_json::Value::Null,
                        "Color": serde_json::Value::Null,
                        "VideoConferencingData": serde_json::Value::Null,
                        "SharedEventContent": encrypted.shared_events,
                    }),
                };
                if existing_id.is_some() {
                    event_json["IsOrganizer"] = json!(1u32);
                    event_json["IsBreakingChange"] = json!(0u32);
                }
                if let Some(packet) = encrypted.shared_key_packet {
                    event_json["SharedKeyPacket"] = json!(packet);
                }
                if !encrypted.calendar_events.is_empty() {
                    event_json["CalendarEventContent"] = json!(encrypted.calendar_events);
                }
                if !encrypted.attendees_events.is_empty() {
                    event_json["AttendeesEventContent"] = json!(encrypted.attendees_events);
                }
                let entry = match &existing_id {
                    Some(id) => json!({ "ID": id, "Event": event_json }),
                    None => json!({ "Overwrite": 0u32, "Event": event_json }),
                };
                entries.push(entry);
                keys_in_order.push(item_key);
            }
            let reply = api::sync_events(
                &client.api,
                calendar,
                json!({
                    "MemberID": keys.member_id,
                    "Events": entries,
                }),
            )
            .await?;
            let mut written = Written::default();
            for entry in reply.responses {
                if entry.response.code != 1000 {
                    return Err(Error::Rejected(
                        "Proton Calendar did not accept this event change.".into(),
                    ));
                }
                let Some(event) = entry.response.event else {
                    continue;
                };
                let rev = event_revision(&event);
                let key = keys_in_order.get(entry.index).cloned().unwrap_or(ItemKey {
                    uid: object.uid.clone(),
                    recurrence_id: None,
                });
                if !rev.is_empty() {
                    written.items.push((key.clone(), rev.clone()));
                }
                if key.recurrence_id.is_none() {
                    written.revision = (!rev.is_empty()).then_some(rev);
                    written.handle = event.id;
                }
            }
            if written.handle.is_empty()
                && written.revision.is_none()
                && let Some(current) =
                    current_object(&client, &keys, calendar, &object.uid, &me).await?
            {
                written = written_from_object(&current);
            }
            Ok(WriteResult::Applied(written))
        })
    }

    fn delete<'a>(
        &'a self,
        calendar: &'a str,
        uid: &'a str,
        revision: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move {
            let client = self.client().await?;
            let keys = self.calendar_keys(&client, calendar).await?;
            let me: Vec<&str> = client
                .keys
                .addresses
                .iter()
                .map(|a| a.email.as_str())
                .collect();
            let events = api::events_by_uid(&client.api, uid).await?;
            let found: Vec<_> = events
                .into_iter()
                .filter(|e| e.calendar_id == calendar)
                .collect();
            if found.is_empty() {
                return Err(Error::NotFound(
                    "This event was deleted on another device.".into(),
                ));
            }
            if !revision.is_empty() {
                let revisions: Vec<(String, String)> = found
                    .iter()
                    .map(|event| {
                        let id = if event.id.is_empty() {
                            event.uid.clone()
                        } else {
                            event.id.clone()
                        };
                        (id, event_revision(event))
                    })
                    .collect();
                let expected = combined_revision(
                    revisions
                        .iter()
                        .map(|(id, rev)| (id.as_str(), rev.as_str())),
                );
                if !expected.is_empty() && expected != revision {
                    let conflict = current_object(&client, &keys, calendar, uid, &me)
                        .await?
                        .ok_or_else(|| {
                            Error::NotFound("This event was deleted on another device.".into())
                        })?;
                    return Ok(conflict_object(conflict));
                }
            }
            let entries: Vec<_> = found
                .iter()
                .filter(|e| !e.id.is_empty())
                .map(|e| json!({ "ID": e.id, "DeletionReason": 0u32 }))
                .collect();
            if entries.is_empty() {
                return Err(Error::NotFound(
                    "This event was deleted on another device.".into(),
                ));
            }
            let reply = api::sync_events(
                &client.api,
                calendar,
                json!({
                    "MemberID": keys.member_id,
                    "Events": entries,
                }),
            )
            .await?;
            if reply.responses.iter().any(|r| r.response.code != 1000) {
                return Err(Error::Rejected(
                    "Proton Calendar did not accept this deletion.".into(),
                ));
            }
            Ok(WriteResult::Applied(Written::default()))
        })
    }

    fn respond<'a>(
        &'a self,
        _calendar: &'a str,
        _key: &'a ItemKey,
        _answer: Rsvp,
        _notify: bool,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async {
            Err(Error::Rejected(
                "Hyperbox cannot answer Proton invitations yet.".into(),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::DEFAULT_BASE_URL;
    use crate::auth::ProtonSecret;
    use crate::calendar::api::{
        ApiMember, Bootstrap, CalendarKey, CalendarPassphrase, MemberPassphrase,
    };
    use crate::calendar::crypto::unlock_calendar_keys;
    use crate::crypto::keys::{AddressKeys, KeyStore, StoredKey};
    use hyperbox_auth::{MemorySecrets, SecretKind, Secrets};
    use hyperbox_core::contract::calendar::{CalendarRange, CalendarSource, ItemKey, WriteResult};
    use hyperbox_core::contract::model::AccountId;
    use proton_crypto::crypto::{
        DataEncoding, Encryptor, EncryptorSync, KeyGenerator, KeyGeneratorAlgorithm,
        KeyGeneratorSync, PGPMessage, PGPProviderSync,
    };
    use secrecy::SecretString;
    use serde_json::{Value, json};
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    struct Fixture {
        server: MockServer,
        calendar: ProtonCalendar,
        key_store: KeyStore,
        cal_keys: CalendarKeys,
    }

    fn ok_json(value: Value) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(value)
    }

    fn generate_key<P: PGPProviderSync>(
        provider: &P,
        user_id: &str,
        email: &str,
        pass: &str,
    ) -> (String, P::PublicKey) {
        let key = provider
            .new_key_generator()
            .with_user_id(user_id, email)
            .with_algorithm(KeyGeneratorAlgorithm::ECC)
            .generate()
            .unwrap();
        let locked = provider
            .private_key_export(&key, pass, DataEncoding::Armor)
            .unwrap()
            .as_ref()
            .to_vec();
        let public = provider.private_key_to_public_key(&key).unwrap();
        (String::from_utf8(locked).unwrap(), public)
    }

    impl Fixture {
        async fn new() -> Self {
            let provider = crate::crypto::provider();
            let skp = "skp-pass";
            let (user_priv, _user_pub) =
                generate_key(&provider, "Test User", "me@example.com", skp);
            let (addr_priv, addr_pub) = generate_key(&provider, "Me", "me@example.com", skp);
            let cal_pass = "cal-pass";
            let (cal_priv, _cal_pub) = generate_key(&provider, "Calendar", "", cal_pass);
            let encrypted_pass = provider
                .new_encryptor()
                .with_encryption_key(&addr_pub)
                .with_utf8()
                .encrypt(cal_pass.as_bytes())
                .unwrap()
                .armor()
                .unwrap();
            let encrypted_pass = String::from_utf8(encrypted_pass).unwrap();
            let key_store = KeyStore {
                addresses: vec![AddressKeys {
                    address_id: "addr1".into(),
                    email: "me@example.com".into(),
                    keys: vec![StoredKey {
                        armored: addr_priv.clone(),
                        passphrase: SecretString::from(skp.to_string()),
                    }],
                }],
            };
            let bootstrap = Bootstrap {
                keys: vec![CalendarKey {
                    private_key: cal_priv.clone(),
                    flags: 3,
                }],
                passphrase: CalendarPassphrase {
                    member_passphrases: vec![MemberPassphrase {
                        member_id: "m1".into(),
                        passphrase: encrypted_pass.clone(),
                    }],
                },
                members: vec![ApiMember {
                    id: "m1".into(),
                    address_id: "addr1".into(),
                    email: "me@example.com".into(),
                    permissions: 31,
                    ..Default::default()
                }],
            };
            let cal_keys = unlock_calendar_keys(&provider, &key_store, &bootstrap).unwrap();

            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/core/v4/users"))
                .respond_with(ok_json(json!({
                    "Code": 1000,
                    "User": { "Keys": [{ "ID": "uk1", "PrivateKey": user_priv, "Active": 1 }] }
                })))
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/core/v4/addresses"))
                .respond_with(ok_json(json!({
                    "Code": 1000,
                    "Addresses": [{
                        "ID": "addr1", "Email": "me@example.com", "Order": 1,
                        "Keys": [{ "ID": "ak1", "PrivateKey": addr_priv, "Active": 1 }]
                    }]
                })))
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/calendar/v2/cal1/bootstrap"))
                .respond_with(ok_json(json!({
                    "Code": 1000,
                    "Keys": [{ "PrivateKey": cal_priv, "Flags": 3 }],
                    "Passphrase": { "MemberPassphrases": [
                        { "MemberID": "m1", "Passphrase": encrypted_pass }
                    ] },
                    "Members": [{
                        "ID": "m1", "AddressID": "addr1", "Email": "me@example.com",
                        "Permissions": 31
                    }]
                })))
                .mount(&server)
                .await;

            let secrets = Arc::new(MemorySecrets::new());
            let secret = ProtonSecret::new(
                DEFAULT_BASE_URL,
                "uid".into(),
                "access".into(),
                "refresh".into(),
                skp.into(),
            );
            secrets
                .store(
                    AccountId(1),
                    SecretKind::ProtonSession,
                    &serde_json::to_string(&secret).unwrap(),
                )
                .await
                .unwrap();
            let calendar = ProtonCalendar::routed(secrets, AccountId(1), &server.uri()).unwrap();
            Self {
                server,
                calendar,
                key_store,
                cal_keys,
            }
        }

        fn event(
            &self,
            id: &str,
            uid: &str,
            summary: &str,
            recurrence_id: Option<&str>,
            recurring: bool,
            revision: i64,
        ) -> Value {
            let provider = crate::crypto::provider();
            let rid = recurrence_id
                .map(|r| format!("RECURRENCE-ID:{r}\r\n"))
                .unwrap_or_default();
            let rrule = if recurring {
                "RRULE:FREQ=DAILY;COUNT=3\r\n"
            } else {
                ""
            };
            let ics = format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
DTSTAMP:20260101T000000Z\r\nDTSTART:20260101T100000Z\r\nDTEND:20260103T110000Z\r\n\
{rid}{rrule}SUMMARY:{summary}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
            );
            let cards = crypto::split_event_cards(&ics, uid);
            let encrypted =
                crypto::encrypt_event(&provider, &self.cal_keys, &self.key_store, &cards[0], None)
                    .unwrap();
            let with_author = |values: &[Value]| -> Vec<Value> {
                values
                    .iter()
                    .map(|value| {
                        let mut value = value.clone();
                        value["Author"] = json!("me@example.com");
                        value
                    })
                    .collect()
            };
            json!({
                "ID": id,
                "UID": uid,
                "CalendarID": "cal1",
                "Author": "me@example.com",
                "StartTimezone": "UTC",
                "RecurrenceID": recurrence_id.map(|_| 1_767_250_800i64),
                "ModifyTime": revision,
                "LastEditTime": revision,
                "IsOrganizer": 1,
                "SharedKeyPacket": encrypted.shared_key_packet,
                "SharedEvents": with_author(&encrypted.shared_events),
                "CalendarEvents": with_author(&encrypted.calendar_events),
                "AttendeesEvents": with_author(&encrypted.attendees_events),
            })
        }

        fn range(&self) -> CalendarRange {
            CalendarRange {
                start_ms: 0,
                end_ms: 2 * CHUNK_SECONDS * 1000,
                start_date: "2026-01-01".into(),
                end_date: "2026-03-01".into(),
            }
        }
    }

    fn simple_ics(uid: &str, summary: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
DTSTAMP:20260101T000000Z\r\nDTSTART:20260101T100000Z\r\nDTEND:20260101T110000Z\r\n\
SUMMARY:{summary}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    #[tokio::test]
    async fn changes_returns_each_event_once_across_chunks_and_then_skips_unchanged() {
        let fixture = Fixture::new().await;
        let first = fixture.event("e1", "ev1", "Across the boundary", None, false, 11);
        let second = fixture.event("e2", "ev2", "In the second chunk", None, false, 12);
        Mock::given(method("GET"))
            .and(path("/calendar/v1/cal1/modelevents/latest"))
            .respond_with(ok_json(json!({
                "Code": 1000, "CalendarModelEventID": "m0"
            })))
            .mount(&fixture.server)
            .await;
        let chunk = CHUNK_SECONDS.to_string();
        let chunk2 = (2 * CHUNK_SECONDS).to_string();
        Mock::given(method("GET"))
            .and(path("/calendar/v1/cal1/events"))
            .and(query_param("Start", "0"))
            .and(query_param("End", chunk.as_str()))
            .respond_with(ok_json(json!({
                "Code": 1000, "Events": [first], "More": 0
            })))
            .mount(&fixture.server)
            .await;
        Mock::given(method("GET"))
            .and(path("/calendar/v1/cal1/events"))
            .and(query_param("Start", chunk.as_str()))
            .and(query_param("End", chunk2.as_str()))
            .respond_with(ok_json(json!({
                "Code": 1000, "Events": [first, second], "More": 0
            })))
            .mount(&fixture.server)
            .await;

        let range = fixture.range();
        let one = fixture
            .calendar
            .changes("cal1", &range, None)
            .await
            .unwrap();
        assert!(one.more);
        assert_eq!(one.objects.len(), 1);
        assert_eq!(one.objects[0].uid, "ev1");
        assert_eq!(one.objects[0].revision.as_deref(), Some("11"));
        assert_eq!(one.items.len(), 1);
        assert_eq!(one.items[0].event.title, "Across the boundary");

        let two = fixture
            .calendar
            .changes("cal1", &range, Some(&one.cursor))
            .await
            .unwrap();
        assert!(!two.more);
        assert_eq!(two.objects.len(), 1);
        assert_eq!(two.objects[0].uid, "ev2");
        assert_eq!(two.items.len(), 1);
        assert_eq!(two.items[0].event.title, "In the second chunk");

        let three = fixture
            .calendar
            .changes("cal1", &range, Some(&two.cursor))
            .await
            .unwrap();
        assert!(!three.more);
        assert!(three.objects.is_empty() && three.items.is_empty());
        assert_eq!(three.coverage, Coverage::Delta);
    }

    #[tokio::test]
    async fn put_creates_an_event_and_a_replay_keeps_the_existing_one() {
        let fixture = Fixture::new().await;
        let uid = "ev1";
        let raw = simple_ics(uid, "Created in Hyperbox");
        let object = CalendarObject {
            uid: uid.into(),
            revision: None,
            handle: String::new(),
            raw: Some(raw.clone()),
            master: None,
            overrides: Vec::new(),
        };
        Mock::given(method("GET"))
            .and(path("/calendar/v1/events"))
            .and(query_param("UID", uid))
            .respond_with(ok_json(json!({ "Code": 1000, "Events": [] })))
            .mount(&fixture.server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/calendar/v1/cal1/events/sync"))
            .respond_with(ok_json(json!({
                "Code": 1000,
                "Responses": [{
                    "Index": 0,
                    "Response": {
                        "Code": 1000,
                        "Event": { "ID": "e1", "UID": uid, "LastEditTime": 100 }
                    }
                }]
            })))
            .expect(1)
            .mount(&fixture.server)
            .await;

        let result = fixture
            .calendar
            .put("cal1", &object, None, "request-1")
            .await
            .unwrap();
        let WriteResult::Applied(written) = result else {
            panic!("expected applied, got {result:?}");
        };
        assert_eq!(written.revision.as_deref(), Some("100"));
        assert_eq!(written.handle, "e1");
        assert_eq!(
            written.items,
            [(
                ItemKey {
                    uid: uid.into(),
                    recurrence_id: None
                },
                "100".into()
            )]
        );
        let requests = fixture.server.received_requests().await.unwrap();
        let sync = requests
            .iter()
            .find(|r| r.url.path() == "/calendar/v1/cal1/events/sync")
            .unwrap();
        let body: Value = serde_json::from_slice(&sync.body).unwrap();
        assert_eq!(body["MemberID"], "m1");
        assert_eq!(body["Events"][0]["Overwrite"], 0);
        assert!(body["Events"][0].get("ID").is_none());

        fixture.server.reset().await;
        // Reset removed the auth mocks, but the client and calendar keys are cached already.
        // Mount the existing event for the replay.
        let existing = fixture.event("e1", uid, "Already here", None, false, 50);
        Mock::given(method("GET"))
            .and(path("/calendar/v1/events"))
            .and(query_param("UID", uid))
            .respond_with(ok_json(json!({
                "Code": 1000, "Events": [existing]
            })))
            .mount(&fixture.server)
            .await;
        let replayed = fixture
            .calendar
            .put("cal1", &object, None, "request-2")
            .await
            .unwrap();
        let WriteResult::Applied(written) = replayed else {
            panic!("expected applied, got {replayed:?}");
        };
        assert_eq!(written.revision.as_deref(), Some("50"));
        assert_eq!(written.handle, "e1");
        assert!(written.items.iter().any(|(_, rev)| rev == "50"));
    }

    #[tokio::test]
    async fn a_calendar_edit_keeps_reminders_colour_and_video_metadata() {
        let fixture = Fixture::new().await;
        let uid = "ev1";
        let mut existing = fixture.event("e1", uid, "Existing", None, false, 10);
        existing["Permissions"] = json!(3);
        existing["IsPersonalSingleEdit"] = json!(true);
        existing["Notifications"] = json!([{ "Type": 1, "Trigger": "-PT15M" }]);
        existing["Color"] = json!("#123456");
        existing["VideoConferencingData"] = json!({ "MeetEncryptedTitle": "secret" });
        let raw = simple_ics(uid, "Renamed");
        let previous = {
            let (info, items) = convert::convert_event(
                &simple_ics(uid, "Existing"),
                "UTC",
                "e1",
                "10",
                &["me@example.com"],
                Some(1),
            )
            .remove(0);
            CalendarObject {
                uid: uid.into(),
                revision: info.revision,
                handle: info.handle,
                raw: info.raw,
                master: items.into_iter().next(),
                overrides: Vec::new(),
            }
        };
        Mock::given(method("GET"))
            .and(path("/calendar/v1/cal1/events/e1"))
            .respond_with(ok_json(json!({ "Code": 1000, "Event": existing })))
            .mount(&fixture.server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/calendar/v1/cal1/events/sync"))
            .respond_with(ok_json(json!({
                "Code": 1000,
                "Responses": [{
                    "Index": 0,
                    "Response": {
                        "Code": 1000,
                        "Event": { "ID": "e1", "UID": uid, "LastEditTime": 11 }
                    }
                }]
            })))
            .mount(&fixture.server)
            .await;
        let object = CalendarObject {
            uid: uid.into(),
            revision: previous.revision.clone(),
            handle: previous.handle.clone(),
            raw: Some(raw),
            master: previous.master.clone(),
            overrides: Vec::new(),
        };
        let result = fixture
            .calendar
            .put("cal1", &object, Some(&previous), "request-1")
            .await
            .unwrap();
        assert!(matches!(result, WriteResult::Applied(_)));
        let requests = fixture.server.received_requests().await.unwrap();
        let sync = requests
            .iter()
            .find(|r| r.url.path() == "/calendar/v1/cal1/events/sync")
            .unwrap();
        let body: Value = serde_json::from_slice(&sync.body).unwrap();
        let event = &body["Events"][0]["Event"];
        assert_eq!(event["Permissions"], 3);
        assert_eq!(event["IsPersonalSingleEdit"], true);
        assert_eq!(event["Notifications"][0]["Trigger"], "-PT15M");
        assert_eq!(event["Color"], "#123456");
        assert_eq!(event["VideoConferencingData"]["MeetEncryptedTitle"], "secret");
    }

    #[tokio::test]
    async fn a_stale_put_revision_is_a_conflict() {
        let fixture = Fixture::new().await;
        let uid = "ev1";
        let raw = simple_ics(uid, "Edited");
        let updated = fixture.event("e1", uid, "Changed elsewhere", None, false, 22);
        let previous = {
            let (info, items) = convert::convert_event(
                &simple_ics(uid, "Original"),
                "UTC",
                "e1",
                "21",
                &["me@example.com"],
                Some(1),
            )
            .remove(0);
            CalendarObject {
                uid: uid.into(),
                revision: info.revision,
                handle: info.handle,
                raw: info.raw,
                master: items.into_iter().next(),
                overrides: Vec::new(),
            }
        };
        Mock::given(method("GET"))
            .and(path("/calendar/v1/cal1/events/e1"))
            .respond_with(ok_json(json!({
                "Code": 1000, "Event": updated
            })))
            .mount(&fixture.server)
            .await;
        Mock::given(method("GET"))
            .and(path("/calendar/v1/events"))
            .and(query_param("UID", uid))
            .respond_with(ok_json(json!({
                "Code": 1000, "Events": [updated]
            })))
            .mount(&fixture.server)
            .await;

        let object = CalendarObject {
            revision: previous.revision.clone(),
            handle: previous.handle.clone(),
            raw: Some(raw),
            master: previous.master.clone(),
            overrides: Vec::new(),
            ..previous.clone()
        };
        let result = fixture
            .calendar
            .put("cal1", &object, Some(&previous), "request-1")
            .await
            .unwrap();
        match result {
            WriteResult::Conflict(remote) => {
                assert_eq!(remote.revision.as_deref(), Some("22"));
                assert_eq!(remote.master.unwrap().event.title, "Changed elsewhere");
            }
            other => panic!("expected conflict, got {other:?}"),
        }
        let requests = fixture.server.received_requests().await.unwrap();
        assert!(
            !requests.iter().any(|r| r.method == reqwest::Method::PUT),
            "no event change is written on a conflict"
        );
    }

    #[tokio::test]
    async fn delete_checks_series_overrides_and_deletes_every_record() {
        let fixture = Fixture::new().await;
        let uid = "series-1";
        let master = fixture.event("e1", uid, "Standup", None, true, 50);
        let override_event = fixture.event(
            "e2",
            uid,
            "Standup moved",
            Some("20260102T100000Z"),
            true,
            60,
        );
        Mock::given(method("GET"))
            .and(path("/calendar/v1/events"))
            .and(query_param("UID", uid))
            .respond_with(ok_json(json!({
                "Code": 1000, "Events": [master, override_event]
            })))
            .mount(&fixture.server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/calendar/v1/cal1/events/sync"))
            .respond_with(ok_json(json!({ "Code": 1000, "Responses": [] })))
            .expect(1)
            .mount(&fixture.server)
            .await;

        let stale = combined_revision([("e1", "50"), ("e2", "59")]);
        let conflict = fixture.calendar.delete("cal1", uid, &stale).await.unwrap();
        let WriteResult::Conflict(remote) = conflict else {
            panic!("expected conflict, got {conflict:?}");
        };
        assert_eq!(
            remote.revision.as_deref(),
            Some(combined_revision([("e1", "50"), ("e2", "60")]).as_str())
        );
        let requests = fixture.server.received_requests().await.unwrap();
        assert!(
            !requests.iter().any(|r| r.method == reqwest::Method::PUT),
            "a stale delete writes nothing"
        );

        let revision = remote.revision.clone().unwrap();
        let applied = fixture
            .calendar
            .delete("cal1", uid, &revision)
            .await
            .unwrap();
        assert!(matches!(applied, WriteResult::Applied(_)));
        let requests = fixture.server.received_requests().await.unwrap();
        let sync = requests
            .iter()
            .find(|r| r.url.path() == "/calendar/v1/cal1/events/sync")
            .unwrap();
        let body: Value = serde_json::from_slice(&sync.body).unwrap();
        assert_eq!(body["MemberID"], "m1");
        assert_eq!(body["Events"].as_array().unwrap().len(), 2);
        let ids: Vec<&str> = body["Events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["ID"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["e1", "e2"]);
    }
}
