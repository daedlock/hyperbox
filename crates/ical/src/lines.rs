//! A series' rules given as bare iCalendar lines next to a start that is not iCalendar: the
//! `recurrence[]` of a Google event (RRULE, RDATE and EXDATE lines). The lines are read
//! inside a VEVENT with that start, so their TZIDs, VALUE=DATE forms and UNTIL values become
//! the same keys as a CalDAV object's (docs/adr/0016 D5).
use crate::calendar::{Object, parse};
use crate::event::{Event, Recurrence};
use hyperbox_core::contract::calendar::When;

/// At most this many lines are read; a longer list is not a series Hyperbox expands.
const MAX_LINES: usize = 100;

/// The rules of a series that starts at `start`. `None` when a line is not an RRULE, RDATE,
/// EXDATE or EXRULE line, holds a line break, or the start cannot be written. EXRULE lines
/// (deprecated by RFC 5545, still written by some clients) are left out, so the series shows
/// the dates they exclude. Values that do not parse are left out, as in a CalDAV object: a rule
/// that is left out shows the start only.
pub fn recurrence_from_lines(start: &When, lines: &[String]) -> Option<Recurrence> {
    if lines.is_empty() || lines.len() > MAX_LINES || !lines.iter().all(|l| rule_line(l)) {
        return None;
    }
    // The VEVENT parser does not read EXRULE.
    if lines.iter().any(|l| is_exrule(l)) {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| eprintln!("hyperbox: an EXRULE line of a repeating event was not read"));
    }
    let ics = Object::new(Event::new("hyperbox-series", start.clone())).to_ics()?;
    let end = ics.find("END:VEVENT")?;
    let mut text = String::with_capacity(ics.len() + lines.iter().map(String::len).sum::<usize>());
    text.push_str(&ics[..end]);
    for line in lines {
        text.push_str(line);
        text.push_str("\r\n");
    }
    text.push_str(&ics[end..]);
    let floating = match start {
        When::Timed { timezone, .. } => timezone.as_str(),
        When::AllDay { .. } => "UTC",
    };
    let master = parse(text.as_bytes(), floating)
        .ok()?
        .objects
        .into_iter()
        .next()?
        .master?;
    Some(master.recurrence.unwrap_or_default())
}

/// An RRULE, RDATE, EXDATE or EXRULE line on one line.
fn rule_line(line: &str) -> bool {
    let name_end = line.find([':', ';']).unwrap_or(line.len());
    name_end < line.len()
        && !line.contains(['\r', '\n'])
        && ["RRULE", "RDATE", "EXDATE", "EXRULE"]
            .iter()
            .any(|n| line[..name_end].eq_ignore_ascii_case(n))
}

fn is_exrule(line: &str) -> bool {
    line.get(..6)
        .is_some_and(|name| name.eq_ignore_ascii_case("EXRULE"))
        && matches!(line.as_bytes().get(6), Some(b':' | b';'))
}
