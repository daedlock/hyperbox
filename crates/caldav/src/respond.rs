//! A guest's answer (contract v16c, P-18b): [`CalendarSource::respond`] sets the account's own
//! PARTSTAT on the server's current copy of the object and writes it under its etag, so the
//! changes of another device stay. The organizer's and the other guests' lines stay as the
//! server has them.
//!
//! | The server's copy | Result |
//! | --- | --- |
//! | has this answer already (a replay after a lost answer) | `Applied`, nothing written |
//! | the account organizes it, or it has no organizer | `Rejected` |
//! | it names no ATTENDEE of the account | `Rejected` |
//! | changes between the read and the PUT (412) | read again once, then `Server` |
//! | gone | `NotFound` |
//!
//! A server that schedules (RFC 6638) sends the REPLY to the organizer when it stores the new
//! PARTSTAT; for one that does not, the engine sends it by mail. `notify` has no CalDAV form:
//! the server tells the organizer of each answer it stores.
//!
//! [`CalendarSource::respond`]: hyperbox_core::contract::calendar::CalendarSource::respond

use hyperbox_core::contract::calendar::{Change, ItemKey, Rsvp, Scope, WriteResult};
use hyperbox_core::contract::{Error, Result};
use hyperbox_ical::scope::{Action, ObjectEdit};
use hyperbox_ical::{Event, PartStat};

use crate::change::collection;
use crate::{CalDav, Put, Written};

impl CalDav {
    /// Sets the account's answer on the item `key` of `calendar` (a collection href).
    pub(crate) async fn respond_to(
        &self,
        calendar: &str,
        key: &ItemKey,
        answer: Rsvp,
    ) -> Result<WriteResult> {
        if answer == Rsvp::Unanswered {
            return Err(Error::Invalid("Choose yes, maybe or no.".into()));
        }
        let target = collection(calendar);
        for _ in 0..2 {
            let server = (self.find(&target, &key.uid).await?).ok_or_else(gone)?;
            let Some(text) = answered(&server.ics, key, answer, &self.me())? else {
                return Ok(WriteResult::Applied(self.applied(&server)));
            };
            let put = Put::Replace {
                href: &server.href,
                etag: &server.etag,
            };
            match self.put(&target, put, &text).await? {
                Written::Stored(stored) => return Ok(WriteResult::Applied(self.applied(&stored))),
                Written::Conflict(_) | Written::AlreadyThere(_) => continue,
                Written::Removed => return Err(gone()),
            }
        }
        Err(Error::Server {
            message: "The calendar server changed this event while Hyperbox answered. Hyperbox tries again.".into(),
            retry_after: None,
        })
    }
}

/// The text `ics` with the account's answer on `key`; `None` when the copy has this answer
/// already. `me` names the account (its user name and its address). Untrusted input: a text
/// that does not read is `Rejected`, never a panic.
pub(crate) fn answered(
    ics: &str,
    key: &ItemKey,
    answer: Rsvp,
    me: &[&str],
) -> Result<Option<String>> {
    let floating = jiff::tz::TimeZone::system()
        .iana_name()
        .unwrap_or("UTC")
        .to_owned();
    let unreadable = || Error::Rejected("Hyperbox cannot read this invitation.".into());
    let parsed = hyperbox_ical::parse(ics.as_bytes(), &floating).map_err(|_| unreadable())?;
    let object = (parsed.objects.into_iter())
        .find(|o| o.uid == key.uid)
        .ok_or_else(gone)?;
    let is_me = |email: &str| (me.iter()).any(|m| email.trim().eq_ignore_ascii_case(m.trim()));
    let events: Vec<&Event> = object.master.iter().chain(&object.overrides).collect();
    let organized = |e: &&Event| e.organizer.as_ref().is_none_or(|o| is_me(&o.email));
    if events.iter().any(organized) {
        return Err(Error::Rejected(
            "This action is only available on your own invitation.".into(),
        ));
    }
    let own = (events.iter().flat_map(|e| &e.attendees))
        .find(|a| is_me(&a.person.email))
        .map(|a| a.person.email.clone())
        .ok_or_else(|| Error::Rejected("This account is not invited to this event.".into()))?;
    let wanted = match answer {
        Rsvp::Yes => PartStat::Accepted,
        Rsvp::Maybe => PartStat::Tentative,
        Rsvp::No => PartStat::Declined,
        Rsvp::Unanswered => PartStat::NeedsAction,
    };
    let has = |e: &Event| {
        (e.attendees.iter())
            .filter(|a| a.person.email.eq_ignore_ascii_case(&own))
            .all(|a| a.status == wanted)
    };
    // An occurrence without an override shows the master's answer.
    let done = match &key.recurrence_id {
        None => events.iter().all(|e| has(e)),
        Some(rid) => (object.overrides.iter())
            .find(|o| o.recurrence_id.as_deref() == Some(rid))
            .or(object.master.as_ref())
            .is_some_and(has),
    };
    if done {
        return Ok(None);
    }
    let outcome = hyperbox_ical::scope::apply(
        &object,
        &Action {
            occurrence: key.recurrence_id.clone(),
            scope: match key.recurrence_id {
                Some(_) => Scope::This,
                None => Scope::All,
            },
            change: Change::Answer(answer),
            request: String::new(),
            account: own,
        },
    )?;
    let edited = (outcome.edits.into_iter())
        .find_map(|edit| match edit {
            ObjectEdit::Put(edited) => Some(edited),
            _ => None,
        })
        .ok_or_else(unreadable)?;
    edited.to_ics().map(Some).ok_or_else(unreadable)
}

fn gone() -> Error {
    Error::NotFound("This event was deleted on another device.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "lina@example.com";

    const INVITATION: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\n\
BEGIN:VEVENT\r\nUID:inv\r\nDTSTAMP:20261101T080000Z\r\nDTSTART:20261102T090000Z\r\n\
DTEND:20261102T093000Z\r\nRRULE:FREQ=WEEKLY;COUNT=4\r\nSUMMARY:Review\r\n\
ORGANIZER;CN=Boss:mailto:boss@example.com\r\n\
ATTENDEE;PARTSTAT=ACCEPTED:mailto:boss@example.com\r\n\
ATTENDEE;CN=Lina;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:Lina@Example.com\r\n\
ATTENDEE;PARTSTAT=DECLINED:mailto:omar@example.com\r\nCATEGORIES:Work\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

    fn key(rid: Option<&str>) -> ItemKey {
        ItemKey {
            uid: "inv".into(),
            recurrence_id: rid.map(str::to_owned),
        }
    }

    fn partstat(text: &str, email: &str, rid: Option<&str>) -> Option<PartStat> {
        let parsed = hyperbox_ical::parse(text.as_bytes(), "UTC").unwrap();
        let object = &parsed.objects[0];
        let event = match rid {
            None => object.master.as_ref(),
            Some(rid) => {
                (object.overrides.iter()).find(|o| o.recurrence_id.as_deref() == Some(rid))
            }
        }?;
        (event.attendees.iter())
            .find(|a| a.person.email.eq_ignore_ascii_case(email))
            .map(|a| a.status)
    }

    #[test]
    fn only_the_accounts_own_partstat_changes() {
        let text = answered(INVITATION, &key(None), Rsvp::Yes, &["lina", ME])
            .unwrap()
            .unwrap();
        assert_eq!(partstat(&text, ME, None), Some(PartStat::Accepted));
        assert_eq!(
            partstat(&text, "omar@example.com", None),
            Some(PartStat::Declined)
        );
        assert_eq!(
            partstat(&text, "boss@example.com", None),
            Some(PartStat::Accepted)
        );
        assert!(text.contains("CATEGORIES:Work"), "{text}");
        assert!(text.contains("SUMMARY:Review"), "{text}");
        // The answer is there now: a replay writes nothing.
        assert_eq!(answered(&text, &key(None), Rsvp::Yes, &[ME]), Ok(None));
    }

    #[test]
    fn an_occurrence_answer_is_an_override_of_that_occurrence() {
        let rid = "20261109T090000Z";
        let text = answered(INVITATION, &key(Some(rid)), Rsvp::No, &[ME])
            .unwrap()
            .unwrap();
        assert_eq!(partstat(&text, ME, Some(rid)), Some(PartStat::Declined));
        assert_eq!(partstat(&text, ME, None), Some(PartStat::NeedsAction));
        assert_eq!(answered(&text, &key(Some(rid)), Rsvp::No, &[ME]), Ok(None));
        // An occurrence that shows the master's answer needs no write.
        let all = answered(INVITATION, &key(None), Rsvp::Maybe, &[ME])
            .unwrap()
            .unwrap();
        assert_eq!(
            answered(&all, &key(Some("20261116T090000Z")), Rsvp::Maybe, &[ME]),
            Ok(None)
        );
    }

    #[test]
    fn the_organizer_and_a_stranger_cannot_answer() {
        let refused = |me: &[&str]| {
            matches!(
                answered(INVITATION, &key(None), Rsvp::Yes, me),
                Err(Error::Rejected(_))
            )
        };
        assert!(refused(&["boss@example.com"]), "the organizer");
        assert!(refused(&["sara@example.com"]), "not invited");
        assert!(refused(&[""]), "no name");
        let own = INVITATION.replace("ORGANIZER;CN=Boss:mailto:boss@example.com\r\n", "");
        assert!(matches!(
            answered(&own, &key(None), Rsvp::Yes, &[ME]),
            Err(Error::Rejected(_))
        ));
    }

    /// Server text is untrusted: every cut and every changed byte of an invitation gives a
    /// text or an error, never a panic.
    #[test]
    fn bad_server_text_never_panics() {
        let bytes = INVITATION.as_bytes();
        let mut seed = 0x9e37_79b9_u32;
        let mut texts: Vec<String> = (0..bytes.len())
            .map(|end| String::from_utf8_lossy(&bytes[..end]).into_owned())
            .collect();
        for _ in 0..2000 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let mut changed = bytes.to_vec();
            let at = seed as usize % changed.len();
            changed[at] = (seed >> 8) as u8;
            texts.push(String::from_utf8_lossy(&changed).into_owned());
        }
        texts.push(INVITATION.replace("UID:inv", "UID:inv\r\nRECURRENCE-ID:20261109T090000Z"));
        texts.push(INVITATION.replace("COUNT=4", "COUNT=99999999999"));
        for text in &texts {
            for rid in [None, Some("20261109T090000Z"), Some("garbage")] {
                let _ = answered(text, &key(rid), Rsvp::Yes, &[ME]);
            }
        }
    }
}
