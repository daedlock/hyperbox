//! The shapes of the Desktop API (`services/booking/API.md`, `services/booking/src/model.ts`).
//! Field names are camelCase on the wire. Times are ISO 8601 UTC strings, dates `YYYY-MM-DD`,
//! zones IANA names, durations and buffers minutes. Plain data: no IO here.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

/// Minutes from midnight, end exclusive.
pub type Range = (u32, u32);

/// The host: the Hyperbox user whom people book.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Host {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub email: String,
    pub timezone: String,
    pub welcome: String,
    pub avatar_url: Option<String>,
    pub brand_color: Option<String>,
    pub notify_email: bool,
    /// The public booking page (`https://book.<domain>/<slug>`).
    pub url: String,
    pub locale: Option<String>,
}

/// `PATCH /api/v1/host`: only the fields that are set change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HostPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub welcome: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brand_color: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notify_email: Option<bool>,
}

/// `POST /api/v1/hosts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignUp {
    pub slug: String,
    pub name: String,
    pub email: String,
    pub timezone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
}

/// The answer to a sign-up. `api_key` goes to the keyring; it is never logged.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedUp {
    pub host_id: String,
    pub api_key: String,
    pub url: String,
}

impl std::fmt::Debug for SignedUp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignedUp")
            .field("host_id", &self.host_id)
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

/// `GET /api/v1/slug-check`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SlugCheck {
    pub free: bool,
    pub suggestions: Vec<String>,
}

/// The calendar access a host gives the service for one account. `PUT /api/v1/connections/:id`.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Credential {
    /// The account's calendar events grant (`refresh_token`) and its read grant.
    #[serde(rename_all = "camelCase")]
    Google {
        account: String,
        refresh_token: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        read_refresh_token: Option<String>,
    },
    /// The account's CalDAV login. The password can also open mail: the service keeps it
    /// encrypted and uses it only for CalDAV.
    #[serde(rename = "caldav")]
    CalDav {
        account: String,
        url: String,
        username: String,
        password: String,
    },
}

impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Credential::Google { account, .. } => f
                .debug_struct("Google")
                .field("account", account)
                .finish_non_exhaustive(),
            Credential::CalDav { account, .. } => f
                .debug_struct("CalDav")
                .field("account", account)
                .finish_non_exhaustive(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionKind {
    #[default]
    Google,
    #[serde(rename = "caldav")]
    CalDav,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionStatus {
    #[default]
    Ok,
    Error,
}

/// One account's calendar access on the service. `id` is the app's account id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Connection {
    pub id: String,
    pub kind: ConnectionKind,
    pub account: String,
    pub status: ConnectionStatus,
    pub error: Option<String>,
}

/// A calendar of a connection, as the provider lists it now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoteCalendar {
    pub remote_id: String,
    pub name: String,
    pub primary: bool,
    pub writable: bool,
}

/// A calendar the service checks for busy times, or adds bookings to (`target`: exactly one).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CalendarChoice {
    pub connection_id: String,
    pub remote_id: String,
    pub name: String,
    pub check_busy: bool,
    pub target: bool,
}

/// Named weekly hours.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Schedule {
    pub id: String,
    pub name: String,
    pub timezone: String,
    /// Index 0 is Sunday; seven lists of ranges.
    pub weekly: Vec<Vec<Range>>,
    /// Date (`YYYY-MM-DD`) to its hours; an empty list is a day off.
    pub overrides: BTreeMap<String, Vec<Range>>,
}

impl Schedule {
    /// Monday to Friday, 09:00 to 17:00 (`WORKING_HOURS` of the service).
    pub fn working_hours(id: &str, name: &str, timezone: &str) -> Self {
        let day = vec![(540, 1020)];
        Self {
            id: id.into(),
            name: name.into(),
            timezone: timezone.into(),
            weekly: vec![
                vec![],
                day.clone(),
                day.clone(),
                day.clone(),
                day.clone(),
                day,
                vec![],
            ],
            overrides: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocationKind {
    #[default]
    Meet,
    Jitsi,
    PhoneHost,
    PhoneInvitee,
    Address,
    Link,
    Text,
    Ask,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub kind: LocationKind,
    /// The address, link, text or the host's phone number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuestionKind {
    #[default]
    Line,
    Text,
    Choice,
    Choices,
    Select,
    Phone,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    pub label: String,
    pub kind: QuestionKind,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
}

/// How far ahead people can book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Horizon {
    Rolling { days: u32 },
    Range { start: String, end: String },
    None,
}

impl Default for Horizon {
    fn default() -> Self {
        Horizon::Rolling { days: 60 }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Recipient {
    #[default]
    Invitee,
    Host,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    /// Minutes before the start.
    pub before: u32,
    pub to: Recipient,
}

/// The texts the host wrote for the service's emails; `None` uses the service's text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailTexts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub followup: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Followup {
    /// Minutes after the end.
    pub after: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EventTypeConfig {
    pub durations: Vec<u32>,
    pub default_duration: u32,
    pub locations: Vec<Location>,
    pub schedule_id: String,
    pub buffer_before: u32,
    pub buffer_after: u32,
    /// Minutes.
    pub min_notice: u32,
    pub horizon: Horizon,
    pub max_per_day: Option<u32>,
    pub max_per_week: Option<u32>,
    pub increment: u32,
    pub questions: Vec<Question>,
    pub allow_guests: bool,
    pub max_guests: u32,
    /// Seats per time: 1 is one-on-one, more is a group event type.
    pub seats: u32,
    pub show_seats_left: bool,
    pub requires_approval: bool,
    /// Invitees cannot cancel or reschedule within this many minutes of the start; 0 is always.
    pub change_notice: u32,
    pub allow_invitee_cancel: bool,
    pub allow_invitee_reschedule: bool,
    pub redirect_url: Option<String>,
    pub pass_details_to_redirect: bool,
    pub confirmation_note: String,
    pub reminders: Vec<Reminder>,
    pub followup: Option<Followup>,
    pub emails: EmailTexts,
    pub notify_host: bool,
    /// 1 to 4: the calendar colors of the design system.
    pub color: u8,
    /// One-off meetings: the only times offered (UTC ms). `None` for normal event types.
    pub fixed_slots: Option<Vec<i64>>,
}

impl Default for EventTypeConfig {
    /// `DEFAULT_CONFIG` of the service.
    fn default() -> Self {
        Self {
            durations: vec![30],
            default_duration: 30,
            locations: vec![Location {
                kind: LocationKind::Meet,
                value: None,
            }],
            schedule_id: String::new(),
            buffer_before: 0,
            buffer_after: 0,
            min_notice: 240,
            horizon: Horizon::default(),
            max_per_day: None,
            max_per_week: None,
            increment: 30,
            questions: Vec::new(),
            allow_guests: true,
            max_guests: 10,
            seats: 1,
            show_seats_left: true,
            requires_approval: false,
            change_notice: 0,
            allow_invitee_cancel: true,
            allow_invitee_reschedule: true,
            redirect_url: None,
            pass_details_to_redirect: false,
            confirmation_note: String::new(),
            reminders: vec![
                Reminder {
                    before: 24 * 60,
                    to: Recipient::Invitee,
                },
                Reminder {
                    before: 60,
                    to: Recipient::Invitee,
                },
            ],
            followup: None,
            emails: EmailTexts::default(),
            notify_host: true,
            color: 1,
            fixed_slots: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    #[default]
    Standard,
    OneOff,
}

/// A kind of meeting people can book. `url` is read-only: the service sets it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EventType {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub secret: bool,
    pub active: bool,
    pub kind: EventKind,
    pub config: EventTypeConfig,
    pub position: u32,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
}

/// An answer to a question: one value, or several for "several choices".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Answer {
    One(String),
    Many(Vec<String>),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BookingStatus {
    #[default]
    Confirmed,
    Pending,
    Canceled,
    Declined,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HostRef {
    pub name: String,
    pub slug: String,
    pub email: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventTypeRef {
    pub title: String,
    pub slug: String,
}

/// A place as the page shows it ("Google Meet", "Phone call", the address).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocationLabel {
    pub kind: LocationKind,
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarLinks {
    pub google: String,
    pub outlook: String,
    pub ics: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CanceledBy {
    Host,
    Invitee,
}

/// One booking as the host sees it (`BookingView & { … }`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Booking {
    pub id: String,
    pub token: String,
    pub status: BookingStatus,
    pub start: String,
    pub end: String,
    /// The invitee's zone.
    pub timezone: String,
    pub host: HostRef,
    pub event_type: EventTypeRef,
    pub event_type_id: String,
    pub name: String,
    pub email: String,
    pub guests: Vec<String>,
    pub answers: BTreeMap<String, Answer>,
    pub location: Option<LocationLabel>,
    /// The Meet link, the address, the phone number; empty while pending.
    pub place: String,
    pub can_cancel: bool,
    pub can_reschedule: bool,
    pub policy: String,
    pub cancel_reason: String,
    pub redirect: Option<String>,
    pub confirmation_note: String,
    pub calendar_links: CalendarLinks,
    pub no_show: bool,
    pub host_note: String,
    #[serde(deserialize_with = "time_text")]
    pub created_at: String,
    pub rescheduled_from: Option<String>,
    pub canceled_by: Option<CanceledBy>,
}

/// A time on the wire is an ISO string; a stored number of UTC milliseconds also reads.
fn time_text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        Text(String),
        Ms(i64),
    }
    Ok(match Option::<Either>::deserialize(d)? {
        None => String::new(),
        Some(Either::Text(t)) => t,
        Some(Either::Ms(ms)) => jiff::Timestamp::from_millisecond(ms)
            .map(|t| t.to_string())
            .unwrap_or_default(),
    })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum View {
    #[default]
    Upcoming,
    Past,
    Canceled,
    Pending,
}

impl View {
    pub const ALL: [View; 4] = [View::Upcoming, View::Past, View::Canceled, View::Pending];

    pub fn name(self) -> &'static str {
        match self {
            View::Upcoming => "upcoming",
            View::Past => "past",
            View::Canceled => "canceled",
            View::Pending => "pending",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }
}

/// `GET /api/v1/bookings`: 50 a page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BookingPage {
    pub bookings: Vec<Booking>,
    pub cursor: Option<String>,
}

/// What the bookings list asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BookingQuery {
    pub view: View,
    pub q: String,
    pub event_type: String,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Slot {
    pub start: String,
    pub seats_left: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SlotDay {
    pub date: String,
    pub slots: Vec<Slot>,
}

/// Free times: `from` and `to` are dates in `timezone` (at most 42 days).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Slots {
    pub timezone: String,
    pub days: Vec<SlotDay>,
    /// The first date after `to` with a free time.
    pub next: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlotQuery {
    pub from: String,
    pub to: String,
    pub timezone: String,
    pub duration: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Created,
    Canceled,
    Rescheduled,
    Pending,
    Approved,
    Declined,
    ConnectionError,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub seq: u64,
    #[serde(rename = "type")]
    pub kind: ChangeKind,
    #[serde(default)]
    pub booking_id: String,
    #[serde(default, deserialize_with = "time_text")]
    pub at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Changes {
    pub changes: Vec<Change>,
    pub seq: u64,
}

/// `POST /api/v1/one-off`: a one-time link with times the host picks now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OneOff {
    pub title: String,
    pub duration: u32,
    pub location: Location,
    /// ISO times.
    pub slots: Vec<String>,
    pub timezone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OneOffLink {
    pub event_type: EventType,
    pub url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Webhook {
    pub id: String,
    pub url: String,
    pub events: Vec<String>,
    pub secret: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EventTypeCount {
    pub event_type_id: String,
    pub booked: u32,
    pub canceled: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Insights {
    pub by_event_type: Vec<EventTypeCount>,
    pub by_weekday: Vec<u32>,
    pub by_hour: Vec<u32>,
}

/// The service's error body.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct ErrorBody {
    pub error: String,
    pub message: String,
    pub field: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_config_reads_the_service_default_and_writes_camel_case() {
        let json = serde_json::to_value(EventTypeConfig::default()).unwrap();
        assert_eq!(json["defaultDuration"], 30);
        assert_eq!(json["minNotice"], 240);
        assert_eq!(
            json["horizon"],
            serde_json::json!({ "kind": "rolling", "days": 60 })
        );
        assert_eq!(json["locations"], serde_json::json!([{ "kind": "meet" }]));
        assert_eq!(
            json["reminders"][0],
            serde_json::json!({ "before": 1440, "to": "invitee" })
        );
        let back: EventTypeConfig = serde_json::from_value(json).unwrap();
        assert_eq!(back, EventTypeConfig::default());
        // A config with fields the app does not know yet still reads.
        let partial: EventTypeConfig =
            serde_json::from_str(r#"{"durations":[15,30],"future":1}"#).unwrap();
        assert_eq!(partial.durations, [15, 30]);
        assert_eq!(partial.increment, 30);
    }

    #[test]
    fn horizons_schedules_and_answers_keep_their_wire_shape() {
        let range: Horizon =
            serde_json::from_str(r#"{"kind":"range","start":"2026-12-01","end":"2026-12-31"}"#)
                .unwrap();
        assert!(matches!(range, Horizon::Range { .. }));
        assert_eq!(
            serde_json::to_string(&Horizon::None).unwrap(),
            r#"{"kind":"none"}"#
        );
        let schedule = Schedule::working_hours("s1", "Working hours", "Europe/Berlin");
        let json = serde_json::to_value(&schedule).unwrap();
        assert_eq!(json["weekly"][1], serde_json::json!([[540, 1020]]));
        assert_eq!(json["weekly"][0], serde_json::json!([]));
        let booking: Booking = serde_json::from_str(
            r#"{"id":"b1","answers":{"q1":"Hi","q2":["A","B"]},"createdAt":1764000000000,"status":"pending"}"#,
        )
        .unwrap();
        assert_eq!(booking.answers["q1"], Answer::One("Hi".into()));
        assert_eq!(
            booking.answers["q2"],
            Answer::Many(vec!["A".into(), "B".into()])
        );
        assert_eq!(booking.created_at, "2025-11-24T16:00:00Z");
        assert_eq!(booking.status, BookingStatus::Pending);
    }

    #[test]
    fn credentials_never_show_in_debug_text() {
        let google = Credential::Google {
            account: "host@example.com".into(),
            refresh_token: "secret-refresh".into(),
            read_refresh_token: Some("secret-read".into()),
        };
        let caldav = Credential::CalDav {
            account: "host@example.com".into(),
            url: "https://dav.example.com/".into(),
            username: "host".into(),
            password: "secret-password".into(),
        };
        for text in [format!("{google:?}"), format!("{caldav:?}")] {
            assert!(!text.contains("secret"), "{text}");
        }
        let json = serde_json::to_value(&google).unwrap();
        assert_eq!(json["kind"], "google");
        assert_eq!(json["refreshToken"], "secret-refresh");
        assert_eq!(json["readRefreshToken"], "secret-read");
        assert_eq!(serde_json::to_value(&caldav).unwrap()["kind"], "caldav");
    }
}
