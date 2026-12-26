//! Proton Calendar's wire models and API calls.

use hyperbox_core::contract::{Error, Result};
use hyperbox_net::Lane;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::api::Api;
use crate::error;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ApiMember {
    #[serde(rename = "ID", default)]
    pub id: String,
    #[serde(rename = "AddressID", default)]
    pub address_id: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub permissions: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ApiCalendar {
    #[serde(rename = "ID", default)]
    pub id: String,
    #[serde(rename = "Type", default)]
    pub kind: u32,
    #[serde(default)]
    pub members: Vec<ApiMember>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct CalendarKey {
    #[serde(default)]
    pub private_key: String,
    #[serde(default)]
    pub flags: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct MemberPassphrase {
    #[serde(rename = "MemberID", default)]
    pub member_id: String,
    #[serde(default)]
    pub passphrase: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct CalendarPassphrase {
    #[serde(default)]
    pub member_passphrases: Vec<MemberPassphrase>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Bootstrap {
    #[serde(default)]
    pub keys: Vec<CalendarKey>,
    #[serde(default)]
    pub passphrase: CalendarPassphrase,
    #[serde(default)]
    pub members: Vec<ApiMember>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Card {
    #[serde(rename = "Type", default)]
    pub kind: u8,
    #[serde(default)]
    pub data: Option<String>,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub author: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ApiEvent {
    #[serde(rename = "ID", default)]
    pub id: String,
    #[serde(rename = "UID", default)]
    pub uid: String,
    #[serde(rename = "CalendarID", default)]
    pub calendar_id: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub start_timezone: Option<String>,
    #[serde(default)]
    pub modify_time: Option<i64>,
    #[serde(default)]
    pub last_edit_time: Option<i64>,
    #[serde(default)]
    pub is_organizer: Option<i64>,
    #[serde(default)]
    pub permissions: Option<u32>,
    #[serde(default)]
    pub is_personal_single_edit: Option<bool>,
    /// Reminders, colour and video-room metadata are opaque to Hyperbox: keep what Proton sent
    /// when an edit writes the event again.
    #[serde(default)]
    pub notifications: Value,
    #[serde(default)]
    pub color: Value,
    #[serde(default)]
    pub video_conferencing_data: Value,
    #[serde(default)]
    pub shared_key_packet: Option<String>,
    #[serde(default)]
    pub calendar_key_packet: Option<String>,
    #[serde(default)]
    pub address_key_packet: Option<String>,
    #[serde(default)]
    pub shared_events: Vec<Card>,
    #[serde(default)]
    pub calendar_events: Vec<Card>,
    #[serde(default)]
    pub attendees_events: Vec<Card>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct EventsPage {
    #[serde(default)]
    pub events: Vec<ApiEvent>,
    #[serde(default, deserialize_with = "flag")]
    pub more: bool,
}

fn flag<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<bool, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(match value {
        Value::Bool(b) => b,
        Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
        _ => false,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct CalendarList {
    #[serde(default)]
    calendars: Vec<ApiCalendar>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ModelEventLatest {
    #[serde(rename = "CalendarModelEventID", default)]
    calendar_model_event_id: String,
}

pub(crate) async fn list_calendars(api: &Api) -> Result<Vec<ApiCalendar>> {
    let value = api
        .get_json(
            "/calendar/v1",
            &[("OrderBy", "0".into()), ("ReturnFlags", "1".into())],
            Lane::Sync,
        )
        .await?;
    let list: CalendarList = serde_json::from_value(value).map_err(|_| error::unreadable())?;
    Ok(list.calendars)
}

pub(crate) async fn bootstrap(api: &Api, calendar_id: &str) -> Result<Bootstrap> {
    let path = format!("/calendar/v2/{calendar_id}/bootstrap");
    let value = api.get_json(&path, &[], Lane::Sync).await?;
    serde_json::from_value(value).map_err(|_| error::unreadable())
}

pub(crate) async fn latest_model_event_id(api: &Api, calendar_id: &str) -> Result<String> {
    let path = format!("/calendar/v1/{calendar_id}/modelevents/latest");
    let value = api.get_json(&path, &[], Lane::Sync).await?;
    let latest: ModelEventLatest =
        serde_json::from_value(value).map_err(|_| error::unreadable())?;
    if latest.calendar_model_event_id.is_empty() {
        return Err(error::unreadable());
    }
    Ok(latest.calendar_model_event_id)
}

pub(crate) async fn events_page(
    api: &Api,
    calendar_id: &str,
    start: i64,
    end: i64,
    timezone: &str,
    kind: u32,
    page: u32,
) -> Result<EventsPage> {
    let path = format!("/calendar/v1/{calendar_id}/events");
    let value = api
        .get_json(
            &path,
            &[
                ("Start", start.max(0).to_string()),
                ("End", end.max(0).to_string()),
                ("Timezone", timezone.to_owned()),
                ("Type", kind.to_string()),
                ("Page", page.to_string()),
                ("PageSize", "100".into()),
            ],
            Lane::Sync,
        )
        .await?;
    serde_json::from_value(value).map_err(|_| error::unreadable())
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EventsList {
    #[serde(default)]
    events: Vec<ApiEvent>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EventEnvelope {
    #[serde(default)]
    event: Option<ApiEvent>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct SyncResponse {
    #[serde(default)]
    pub responses: Vec<SyncEntry>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct SyncEntry {
    #[serde(default)]
    pub index: usize,
    #[serde(default)]
    pub response: SyncResult,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct SyncResult {
    #[serde(default)]
    pub code: i64,
    #[serde(default)]
    pub event: Option<ApiEvent>,
}

/// Every event record with this UID across the account's calendars. The caller filters by
/// calendar; Proton's UID query does not take a calendar id.
pub(crate) async fn events_by_uid(api: &Api, uid: &str) -> Result<Vec<ApiEvent>> {
    let mut events = Vec::new();
    let mut page = 0u32;
    loop {
        let value = api
            .get_json(
                "/calendar/v1/events",
                &[
                    ("UID", uid.to_owned()),
                    ("Page", page.to_string()),
                    ("PageSize", "100".into()),
                ],
                Lane::Now,
            )
            .await?;
        let list: EventsList = serde_json::from_value(value).map_err(|_| error::unreadable())?;
        let count = list.events.len();
        events.extend(list.events);
        if count < 100 {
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
    Ok(events)
}

pub(crate) async fn event_by_id(api: &Api, calendar_id: &str, event_id: &str) -> Result<ApiEvent> {
    let path = format!("/calendar/v1/{calendar_id}/events/{event_id}");
    let value = api.get_json(&path, &[], Lane::Now).await?;
    let envelope: EventEnvelope = serde_json::from_value(value).map_err(|_| error::unreadable())?;
    envelope.event.ok_or_else(error::unreadable)
}

pub(crate) async fn sync_events(api: &Api, calendar_id: &str, body: Value) -> Result<SyncResponse> {
    let path = format!("/calendar/v1/{calendar_id}/events/sync");
    let value = api.put_json(&path, body, Lane::Now).await?;
    serde_json::from_value(value).map_err(|_| error::unreadable())
}
