//! The calendars of the mailbox: `GET /me/calendars`, every page, and the primary calendar:
//! `GET /me/calendar`.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::Value;

use crate::Graph;
use crate::api::{self, Request};
use crate::error::{self, Asked, Result};
use crate::event::{EmailAddress, MeetingProvider};

/// Pages of the calendar list before Graph is called broken.
const MAX_PAGES: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calendar {
    /// The immutable id.
    pub id: String,
    pub name: String,
    /// `#rrggbb` from `hexColor`; `None` when the person never chose one (owner decision
    /// 2026-11-18: the server's color, else the account's shades).
    pub color: Option<String>,
    pub can_edit: bool,
    /// Where new events go by default.
    pub is_default: bool,
    /// Who made or shared the calendar.
    pub owner: Option<EmailAddress>,
    /// The online meeting services events of this calendar can have.
    pub meeting_providers: Vec<MeetingProvider>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wire {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    hex_color: Option<String>,
    #[serde(default)]
    can_edit: Option<bool>,
    #[serde(default)]
    is_default_calendar: Option<bool>,
    #[serde(default)]
    owner: Option<EmailAddress>,
    #[serde(default)]
    allowed_online_meeting_providers: Option<Vec<String>>,
}

impl Graph {
    /// Every calendar of the mailbox, in Graph's order.
    pub async fn calendars(&self) -> Result<Vec<Calendar>> {
        let mut url = self.api.url(&["me", "calendars"]);
        let mut seen = HashSet::new();
        let mut calendars = Vec::new();
        for _ in 0..MAX_PAGES {
            let page = self.api.json(&Request::get(url, Asked::Read)).await?;
            let value = page.get("value").cloned().unwrap_or(Value::Null);
            let wires: Vec<Wire> =
                serde_json::from_value(value).map_err(|_| error::unreadable())?;
            calendars.extend(wires.into_iter().map(calendar));
            let Some(next) = page.get("@odata.nextLink").and_then(Value::as_str) else {
                return Ok(calendars);
            };
            url = api::graph_link(next).ok_or_else(error::foreign_link)?;
            if !seen.insert(url.to_string()) {
                return Err(error::link_loop());
            }
        }
        Err(error::link_loop())
    }

    /// The primary calendar (`GET /me/calendar`): always exactly one, unlike the
    /// `isDefaultCalendar` flags of the list, which a shared calendar can also carry or which
    /// can be missing.
    pub async fn primary(&self) -> Result<Calendar> {
        let url = self.api.url(&["me", "calendar"]);
        let body = self.api.json(&Request::get(url, Asked::Read)).await?;
        let wire: Wire = serde_json::from_value(body).map_err(|_| error::unreadable())?;
        if wire.id.is_empty() {
            return Err(error::unreadable());
        }
        Ok(Calendar {
            is_default: true,
            ..calendar(wire)
        })
    }
}

fn calendar(wire: Wire) -> Calendar {
    Calendar {
        name: wire
            .name
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Calendar".into()),
        color: wire.hex_color.as_deref().and_then(color),
        can_edit: wire.can_edit.unwrap_or(false),
        is_default: wire.is_default_calendar.unwrap_or(false),
        owner: wire.owner,
        meeting_providers: wire
            .allowed_online_meeting_providers
            .unwrap_or_default()
            .iter()
            .filter_map(|p| MeetingProvider::from_name(p))
            .collect(),
        id: wire.id,
    }
}

/// `#rrggbb`, lowercase; anything else is no color.
fn color(hex: &str) -> Option<String> {
    let digits = hex.strip_prefix('#')?;
    (digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| format!("#{}", digits.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_six_digit_hex_is_a_color() {
        assert_eq!(color("#A1B2C3").as_deref(), Some("#a1b2c3"));
        assert_eq!(color(""), None);
        assert_eq!(color("#abc"), None);
        assert_eq!(color("lightBlue"), None);
        assert_eq!(color("#zzzzzz"), None);
    }
}
