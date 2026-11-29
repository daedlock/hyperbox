//! The text of a booking notification (booking.md H-6; the Booking app canvas note): "Lena
//! Fischer booked 30 min meeting" with "Fri, Nov 13 · 3:00 – 3:30 PM · Google Meet", in the
//! PC's time zone and 12/24 h choice. A move says the new time ("To Fri, Nov 13 · …"). No IO
//! here.

use hyperbox_booking::model::{CanceledBy, ChangeKind};
use jiff::tz::TimeZone;

use crate::service::booking::Notice;

/// `(summary, body)`, or `None` for a change that is not news to the host (their own
/// approval or decline).
pub(crate) fn text(notice: &Notice, tz: &TimeZone, twelve_hour: bool) -> Option<(String, String)> {
    if notice.kind == ChangeKind::ConnectionError {
        return Some((
            "Booking cannot reach your calendar".into(),
            "Sign in again in Settings › Booking.".into(),
        ));
    }
    let booking = notice.booking.as_ref()?;
    let who =
        one_line(&booking.name).unwrap_or_else(|| one_line(&booking.email).unwrap_or_default());
    let what = one_line(&booking.event_type.title).unwrap_or_else(|| "a meeting".into());
    let summary = match notice.kind {
        ChangeKind::Created => format!("{who} booked {what}"),
        ChangeKind::Pending => format!("{who} asks to book {what}"),
        ChangeKind::Rescheduled => format!("{who} moved {what}"),
        ChangeKind::Canceled if booking.canceled_by == Some(CanceledBy::Host) => return None,
        ChangeKind::Canceled => format!("{who} canceled {what}"),
        ChangeKind::Approved | ChangeKind::Declined | ChangeKind::ConnectionError => return None,
    };
    let at = |iso: &str| {
        iso.parse::<jiff::Timestamp>()
            .ok()
            .map(|t| t.to_zoned(tz.clone()))
    };
    let start = at(&booking.start)?;
    let mut when = format!("{} · {}", start.strftime("%a, %b %-d"), {
        match at(&booking.end) {
            Some(end) => range(&start, &end, twelve_hour),
            None => clock(&start, twelve_hour, true),
        }
    });
    if let Some(place) = booking.location.as_ref().and_then(|l| one_line(&l.label)) {
        when = format!("{when} · {place}");
    }
    let body = if notice.kind == ChangeKind::Rescheduled {
        format!("To {when}")
    } else {
        when
    };
    Some((summary, body))
}

/// "3:00 PM", "15:00"; `period: false` leaves out the AM or PM.
fn clock(at: &jiff::Zoned, twelve_hour: bool, period: bool) -> String {
    match (twelve_hour, period) {
        (true, true) => at.strftime("%-I:%M %p").to_string(),
        (true, false) => at.strftime("%-I:%M").to_string(),
        (false, _) => at.strftime("%H:%M").to_string(),
    }
}

/// "3:00 – 3:30 PM" (one AM or PM when both share it), "11:30 AM – 12:00 PM", "15:00 – 15:30".
fn range(start: &jiff::Zoned, end: &jiff::Zoned, twelve_hour: bool) -> String {
    let same = start.hour() / 12 == end.hour() / 12;
    format!(
        "{} – {}",
        clock(start, twelve_hour, !same),
        clock(end, twelve_hour, true)
    )
}

/// A name or a title on one line, or `None` when it is empty.
fn one_line(value: &str) -> Option<String> {
    let line = value.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty()).then_some(line)
}

#[cfg(test)]
mod tests {
    use hyperbox_booking::model::{Booking, EventTypeRef, LocationKind, LocationLabel};

    use super::*;

    fn notice(kind: ChangeKind, canceled_by: Option<CanceledBy>) -> Notice {
        Notice {
            kind,
            booking: Some(Booking {
                name: "Lena\nFischer".into(),
                email: "lena@example.com".into(),
                start: "2026-11-13T14:00:00Z".into(),
                end: "2026-11-13T14:30:00Z".into(),
                event_type: EventTypeRef {
                    title: "30 min meeting".into(),
                    slug: "30-min-meeting".into(),
                },
                location: Some(LocationLabel {
                    kind: LocationKind::Meet,
                    label: "Google Meet".into(),
                }),
                canceled_by,
                ..Default::default()
            }),
        }
    }

    #[test]
    fn each_change_reads_as_the_spec_says() {
        let berlin = TimeZone::get("Europe/Berlin").unwrap();
        let text = |kind, by| text(&notice(kind, by), &berlin, false);
        assert_eq!(
            text(ChangeKind::Created, None),
            Some((
                "Lena Fischer booked 30 min meeting".into(),
                "Fri, Nov 13 · 15:00 – 15:30 · Google Meet".into()
            ))
        );
        assert_eq!(
            text(ChangeKind::Pending, None).unwrap().0,
            "Lena Fischer asks to book 30 min meeting"
        );
        assert_eq!(
            text(ChangeKind::Rescheduled, None),
            Some((
                "Lena Fischer moved 30 min meeting".into(),
                "To Fri, Nov 13 · 15:00 – 15:30 · Google Meet".into()
            ))
        );
        assert_eq!(
            text(ChangeKind::Canceled, Some(CanceledBy::Invitee))
                .unwrap()
                .0,
            "Lena Fischer canceled 30 min meeting"
        );
        // The host's own actions are not news.
        assert_eq!(text(ChangeKind::Canceled, Some(CanceledBy::Host)), None);
        assert_eq!(text(ChangeKind::Approved, None), None);
        assert_eq!(
            super::text(&notice(ChangeKind::Created, None), &berlin, true)
                .unwrap()
                .1,
            "Fri, Nov 13 · 3:00 – 3:30 PM · Google Meet"
        );
        // A range across noon names both halves of the day.
        let mut noon = notice(ChangeKind::Created, None);
        if let Some(b) = noon.booking.as_mut() {
            b.start = "2026-11-12T10:30:00Z".into();
            b.end = "2026-11-12T11:00:00Z".into();
        }
        assert_eq!(
            super::text(&noon, &berlin, true).unwrap().1,
            "Thu, Nov 12 · 11:30 AM – 12:00 PM · Google Meet"
        );
        let lost = Notice {
            kind: ChangeKind::ConnectionError,
            booking: None,
        };
        assert_eq!(text_of(&lost).0, "Booking cannot reach your calendar");
        // A booking the service no longer has: nothing to say.
        let gone = Notice {
            kind: ChangeKind::Created,
            booking: None,
        };
        assert_eq!(super::text(&gone, &berlin, false), None);
    }

    fn text_of(notice: &Notice) -> (String, String) {
        text(notice, &TimeZone::UTC, false).unwrap()
    }
}
