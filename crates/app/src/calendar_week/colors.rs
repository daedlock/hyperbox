//! Calendar colors for the calendar views (HB-205): each calendar's seven event colors in the
//! theme in use, from the person's pick or the server's color, by the CalendarColors rule
//! (`hyperbox_tokens::calendar`). A calendar with neither keeps the account shades, which QML
//! reads from the theme. The colors are made with the range layout, off the GUI thread, once per
//! calendar and never per event.

use std::collections::HashMap;

use hyperbox_store::calendar::{Calendar, CalendarPick};
use hyperbox_tokens::{
    calendar::{self as rule, Grounds, Placed, Source, Tone},
    color::Oklch,
};
use serde_json::{Value, json};

/// The grounds QML sends (`setTheme`): `canvas`, `surface`, `surface-hover` and `cal-off-hours`
/// as `#rrggbb`, separated by spaces.
pub(crate) fn grounds(theme: &str) -> Option<Grounds> {
    let mut parts = theme.split(' ');
    let grounds = Grounds::from_hex(parts.next()?, parts.next()?, parts.next()?, parts.next()?)?;
    parts.next().is_none().then_some(grounds)
}

/// The colors of every calendar, by calendar id, and the bar colors of the hues a person can pick.
pub(crate) struct Colors {
    calendars: HashMap<i64, Value>,
    pub(super) picks: Vec<String>,
}

impl Colors {
    /// `{ colors, server, pick }` of one calendar: `colors` its seven colors or null for the
    /// account shades; `server` the swatch of the server's color or null; `pick` null (no pick),
    /// "account", or the index in `picks`.
    pub(crate) fn of(&self, calendar: i64) -> Value {
        self.calendars
            .get(&calendar)
            .cloned()
            .unwrap_or_else(|| json!({"colors": null, "server": null, "pick": null}))
    }
}

/// The fixed order of the separation: accounts in the order they were added, then each account's
/// main calendar, then the order the server first listed the others in. A new account or calendar
/// comes last, so it never moves a color the person already knows; a hidden one keeps its place.
pub(crate) fn colors(calendars: &[Calendar], grounds: Option<&Grounds>) -> Colors {
    let Some(grounds) = grounds else {
        return Colors {
            calendars: HashMap::new(),
            picks: Vec::new(),
        };
    };
    let mut ordered: Vec<&Calendar> = calendars.iter().collect();
    ordered.sort_by_key(|c| (c.account.0, !c.primary, c.id));
    let server = |c: &Calendar| c.color.as_deref().and_then(rule::read);
    // A stored pick counts only when it is one of the menu's hues: any other value (a damaged
    // row, a hand edit) shows the account color, as "account" does (CTO, HB-205 review).
    let pick = |c: &Calendar| match &c.pick {
        None => None,
        Some(CalendarPick::Color(color)) => Some(pick_index(color).ok_or("account")),
        Some(CalendarPick::Account) => Some(Err("account")),
    };
    let sources: Vec<Source> = ordered
        .iter()
        .map(|c| match pick(c) {
            None => server(c).map_or(Source::None, Source::Server),
            Some(Ok(index)) => rule::pick(index).map_or(Source::None, Source::Picked),
            Some(Err(_)) => Source::None,
        })
        .collect();
    let by_id = ordered
        .iter()
        .zip(rule::separate(&sources))
        .map(|(c, placed)| {
            let swatch =
                server(c).map(|color| hex(rule::tone(Placed { color, step: 0 }, grounds).bar));
            let pick = match pick(c) {
                None => Value::Null,
                Some(Ok(index)) => json!(index),
                Some(Err(account)) => json!(account),
            };
            let colors = placed.map(|p| tone_json(&rule::tone(p, grounds)));
            (
                c.id,
                json!({"colors": colors, "server": swatch, "pick": pick}),
            )
        })
        .collect();
    Colors {
        calendars: by_id,
        picks: (0..rule::PICKS.len())
            .filter_map(rule::pick)
            .map(|color| hex(rule::tone(Placed { color, step: 0 }, grounds).bar))
            .collect(),
    }
}

/// The stored form of the hue at `index` in the menu.
pub(super) fn pick_color(index: usize) -> Option<String> {
    rule::pick(index).map(|c| c.to_string())
}

fn pick_index(color: &str) -> Option<usize> {
    (0..rule::PICKS.len()).position(|i| pick_color(i).as_deref() == Some(color))
}

fn hex(color: Oklch) -> String {
    color.to_rgba().to_qml()
}

/// The names `CalendarPalette.eventColors` gives.
fn tone_json(t: &Tone) -> Value {
    json!({
        "fill": hex(t.fill), "hover": hex(t.hover), "bar": hex(t.bar), "ink": hex(t.ink),
        "onBar": hex(t.on_bar), "past": hex(t.past), "pastInk": hex(t.past_ink),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_core::contract::model::AccountId;

    const DARK: &str = "#0b0b0e #141417 #1c1c20 #101013";

    fn calendar(id: i64, account: i64, primary: bool, color: Option<&str>) -> Calendar {
        Calendar {
            remote_id: id.to_string(),
            writable: true,
            primary,
            id,
            account: AccountId(account),
            name: format!("c{id}"),
            shade: 1,
            color: color.map(Into::into),
            pick: None,
        }
    }

    fn bar(colors: &Colors, id: i64) -> Value {
        colors.of(id)["colors"]["bar"].clone()
    }

    #[test]
    fn reads_the_theme_grounds() {
        assert!(grounds(DARK).is_some_and(|g| g.dark()));
        for bad in [
            "",
            "#0b0b0e #141417 #1c1c20",
            "#0b0b0e #141417 #1c1c20 #101013 #000000",
            "a b c d",
        ] {
            assert!(grounds(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn a_pick_wins_and_the_account_color_is_a_pick_too() {
        let g = grounds(DARK);
        let mut cals = vec![
            calendar(1, 1, true, Some("#4986e7")),
            calendar(2, 1, false, Some("#fad165")),
            calendar(3, 2, true, None),
        ];
        let before = colors(&cals, g.as_ref());
        assert_eq!(before.of(1)["pick"], Value::Null);
        assert!(before.of(1)["server"].is_string());
        assert!(before.of(3)["colors"].is_null() && before.of(3)["server"].is_null());
        assert_eq!(before.picks.len(), 12);

        cals[1].pick = Some(CalendarPick::Color(pick_color(11).unwrap()));
        cals[0].pick = Some(CalendarPick::Account);
        let after = colors(&cals, g.as_ref());
        assert_eq!(after.of(2)["pick"], 11);
        assert_eq!(bar(&after, 2), Value::String(after.picks[11].clone()));
        // The account color: the shades, with the server swatch still in the menu.
        assert_eq!(
            (
                after.of(1)["pick"].as_str(),
                after.of(1)["colors"].is_null()
            ),
            (Some("account"), true)
        );
        assert_eq!(after.of(1)["server"], before.of(1)["server"]);
        // Any other stored value shows the account color and the menu checks it. Such a value
        // never reaches the rule: a chroma of 1e9 kept the range read busy for days.
        for bad in [
            "oklch(0.6000 0.1000 10.0)",
            "oklch(0.5 1e9 10)",
            "oklch(0.5 inf 10)",
            "oklch(nan nan nan)",
            "oklch(-5 -5 -5)",
            "oklch(",
            "oklch(0.6500 0.1500 335.0 / 0.5)",
            "#ff0000",
        ] {
            cals[1].pick = Some(CalendarPick::Color(bad.into()));
            let shown = colors(&cals, g.as_ref());
            assert_eq!(
                (
                    shown.of(2)["pick"].as_str(),
                    shown.of(2)["colors"].is_null()
                ),
                (Some("account"), true),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_new_calendar_or_account_never_moves_a_known_color() {
        let g = grounds(DARK);
        // Two near-identical blues in one account: the later one turns.
        let mut cals = vec![
            calendar(5, 1, true, Some("#4986e7")),
            calendar(6, 1, false, Some("#4a87e8")),
        ];
        let known = colors(&cals, g.as_ref());
        assert_ne!(bar(&known, 5), bar(&known, 6));
        // A new account added later with the same blue, and a new calendar listed first by id.
        cals.insert(0, calendar(9, 2, true, Some("#4986e7")));
        cals.push(calendar(7, 1, false, Some("#4986e7")));
        let now = colors(&cals, g.as_ref());
        assert_eq!(
            (bar(&now, 5), bar(&now, 6)),
            (bar(&known, 5), bar(&known, 6))
        );
    }

    #[test]
    fn without_the_theme_every_calendar_keeps_the_account_shades() {
        let cals = [calendar(1, 1, true, Some("#4986e7"))];
        let none = colors(&cals, None);
        assert!(none.of(1)["colors"].is_null() && none.picks.is_empty());
    }
}
