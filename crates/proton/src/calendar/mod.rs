//! Proton Calendar as a [`CalendarSource`]. Each event is returned as iCalendar text built
//! from its decrypted cards, so the engine expands recurring series and stores the same
//! objects as for CalDAV and Google.

mod api;
mod convert;
mod crypto;

use std::collections::{HashMap, HashSet};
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
    seen: Vec<String>,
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
        for (_, items) in convert::convert_event(&ics, floating, &id, &rev, me, event.is_organizer)
        {
            for item in items {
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
    }
    if master.is_none() && overrides.is_empty() {
        return Ok(None);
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
                            let recurring = event.rrule.as_deref().is_some_and(|r| !r.is_empty())
                                || !event.exdates.is_empty();
                            if recurring && state.seen.iter().any(|s| s == &id) {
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
                            for (object, list) in converted {
                                objects.push(object);
                                items.extend(list);
                            }
                            if recurring {
                                state.seen.push(id);
                            }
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
                let mut event_json = json!({
                    "Permissions": 1u32,
                    "IsPersonalSingleEdit": false,
                    "Notifications": serde_json::Value::Null,
                    "Color": serde_json::Value::Null,
                    "VideoConferencingData": serde_json::Value::Null,
                    "SharedEventContent": encrypted.shared_events,
                });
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
                let expected = found
                    .iter()
                    .find(|e| e.recurrence_id.is_none())
                    .or_else(|| found.first())
                    .map(event_revision)
                    .unwrap_or_default();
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
