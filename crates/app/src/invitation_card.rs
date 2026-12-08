//! The invitation card in the reader: what `Engine::invitation` says about one mail,
//! as JSON for `InvitationView.qml`, and the answer through `Engine::answer_invitation`.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        // The card as JSON (see `Card`); empty when the mail holds no invitation.
        #[qproperty(QString, json, READ, NOTIFY)]
        type InvitationModel = super::InvitationModelRust;

        /// Reads the invitation of the Message `message` (-1: none) of `account`.
        #[qinvokable]
        fn load(self: Pin<&mut InvitationModel>, message: f64, account: f64);

        /// Answers the shown invitation: `yes`, `maybe` or `no`.
        #[qinvokable]
        fn answer(self: Pin<&mut InvitationModel>, value: &QString);

        /// The answer did not go; `text` says why, for people. `retry`: false when the engine
        /// refused it for good (the invitation cannot take an answer), so the card locks.
        #[qsignal]
        #[cxx_name = "answerFailed"]
        fn answer_failed(self: Pin<&mut InvitationModel>, text: QString, retry: bool);
    }

    impl cxx_qt::Threading for InvitationModel {}
}

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::calendar::{Rsvp, When};
use hyperbox_core::contract::model::{AccountId, MessageId};
use hyperbox_ical::itip::Method;
use hyperbox_ical::{Object, PartStat};
use hyperbox_sync::{Event, Invitation, InvitationOutcome, OutboxItem, OutboxState};
use serde::Serialize;
use tokio::sync::broadcast::error::RecvError;

use crate::calendar_week::invitation::meeting;
use crate::calendar_week::user_text;
use crate::service::service;

#[derive(Default)]
pub struct InvitationModelRust {
    json: QString,
    message: Option<(MessageId, AccountId)>,
    /// The account and copy that `answer` answers.
    shown: Option<(AccountId, i64)>,
    /// Bumped by each `load`: an older read never replaces a newer one.
    generation: u64,
    listening: bool,
}

/// A person the card names.
#[derive(Serialize, Debug, PartialEq)]
struct Person {
    name: String,
    email: String,
}

impl Person {
    fn of(p: &hyperbox_ical::Person) -> Self {
        Self {
            name: p.name.trim().to_owned(),
            email: p.email.trim().to_lowercase(),
        }
    }
}

#[derive(Serialize, Debug, PartialEq)]
struct Answer {
    #[serde(flatten)]
    person: Person,
    answer: &'static str,
}

/// The guests' answers to an event.
#[derive(Serialize, Debug, Default, PartialEq)]
struct Tally {
    yes: usize,
    maybe: usize,
    no: usize,
    none: usize,
}

/// The card's data: QML words and formats it (InvitationView.qml).
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Card {
    /// `event`, or why the mail changes nothing: `notVouched`, `notInvited`, `unusable`.
    kind: &'static str,
    account: i64,
    /// The account's copy that the answer answers; -1 when there is none.
    id: i64,
    /// `request`, `cancel` or `reply`.
    method: &'static str,
    /// `taken`, `cancelled`, `older` or `answer`.
    outcome: &'static str,
    verified: bool,
    title: String,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    all_day: bool,
    /// An all-day event's first day and the day after its last ("yyyy-MM-dd").
    start_date: String,
    end_date: String,
    location: String,
    join_url: String,
    join_name: &'static str,
    /// The RRULE values of a series.
    rrule: Vec<String>,
    organizer: Option<Person>,
    /// The guests other than the account and the organizer.
    others: usize,
    sent_by: String,
    organizer_changed: bool,
    /// The organizer changed the event after the first invitation (SEQUENCE above 0).
    updated: bool,
    /// The account's answer on its copy: `yes`, `maybe`, `no`, or empty.
    answer: &'static str,
    /// Hyperbox's last answer: `queued`, `sending`, `sent` or `failed`; empty when Hyperbox
    /// never answered.
    delivery: &'static str,
    reason: String,
    /// A REPLY's answers, and every guest's answer on the account's own event.
    answers: Vec<Answer>,
    tally: Tally,
}

fn partstat(p: PartStat) -> &'static str {
    match p {
        PartStat::Accepted => "yes",
        PartStat::Tentative => "maybe",
        PartStat::Declined => "no",
        PartStat::NeedsAction | PartStat::Delegated => "",
    }
}

/// The event an object shows: its master, else its first occurrence (an invitation to one).
fn shown_event(object: &Object) -> Option<&hyperbox_ical::Event> {
    object.master.as_ref().or(object.overrides.first())
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// The card for `invitation` of the account with the address `own`; `outbox` is the Outbox
/// now.
fn card(account: AccountId, own: &str, invitation: &Invitation, outbox: &[OutboxItem]) -> Card {
    let kind = match invitation.outcome {
        InvitationOutcome::NotVouched => "notVouched",
        InvitationOutcome::NotInvited => "notInvited",
        InvitationOutcome::Unusable => "unusable",
        _ if invitation.event.is_none() => "unusable",
        _ => "event",
    };
    let event = invitation.event.as_ref().and_then(shown_event);
    let organizer = event.and_then(|e| e.organizer.as_ref());
    let guest = |a: &&hyperbox_ical::Attendee| {
        !same(&a.person.email, own) && organizer.is_none_or(|o| !same(&a.person.email, &o.email))
    };
    let attendees = event.map(|e| e.attendees.as_slice()).unwrap_or_default();
    let mut tally = Tally::default();
    for a in attendees.iter().filter(guest) {
        match partstat(a.status) {
            "yes" => tally.yes += 1,
            "maybe" => tally.maybe += 1,
            "no" => tally.no += 1,
            _ => tally.none += 1,
        }
    }
    let own_answer = (invitation.copy.as_ref())
        .and_then(shown_event)
        .and_then(|e| e.attendees.iter().find(|a| same(&a.person.email, own)))
        .map_or("", |a| partstat(a.status));
    let (delivery, reason) = match &invitation.replies {
        None => ("", String::new()),
        Some(ids) => {
            let mine: Vec<&OutboxItem> = outbox.iter().filter(|i| ids.contains(&i.id)).collect();
            match mine.iter().find_map(|i| match &i.state {
                OutboxState::Failed(reason) => Some(reason.clone()),
                _ => None,
            }) {
                Some(reason) => ("failed", reason),
                None if mine.iter().any(|i| i.state == OutboxState::Sending) => {
                    ("sending", String::new())
                }
                None if !mine.is_empty() => ("queued", String::new()),
                None => ("sent", String::new()),
            }
        }
    };
    let (start_ms, end_ms, start_date, end_date) = match event.map(|e| &e.when) {
        Some(When::Timed { start, end, .. }) => {
            (Some(*start), Some(*end), String::new(), String::new())
        }
        Some(When::AllDay { start, end }) => (None, None, start.clone(), end.clone()),
        None => (None, None, String::new(), String::new()),
    };
    let join = event.and_then(|e| meeting(&e.url, &e.location, &e.notes));
    Card {
        kind,
        account: account.0,
        id: invitation.id.unwrap_or(-1),
        method: match invitation.method {
            Method::Request => "request",
            Method::Cancel => "cancel",
            Method::Reply => "reply",
        },
        outcome: match invitation.outcome {
            InvitationOutcome::Cancelled => "cancelled",
            InvitationOutcome::Older => "older",
            InvitationOutcome::Answer => "answer",
            _ => "taken",
        },
        verified: invitation.verified,
        title: event.map(|e| e.title.trim().to_owned()).unwrap_or_default(),
        all_day: !start_date.is_empty(),
        start_ms,
        end_ms,
        start_date,
        end_date,
        location: event
            .map(|e| e.location.trim().to_owned())
            .unwrap_or_default(),
        join_name: join.as_ref().map_or("", |(_, name)| name),
        join_url: join.map(|(url, _)| url).unwrap_or_default(),
        rrule: (event.and_then(|e| e.recurrence.as_ref()))
            .map(|r| r.rrule.clone())
            .unwrap_or_default(),
        organizer: organizer.map(Person::of),
        others: attendees.iter().filter(guest).count(),
        sent_by: invitation.sent_by.clone().unwrap_or_default(),
        organizer_changed: invitation.organizer_changed,
        updated: event.is_some_and(|e| e.sequence > 0),
        answer: own_answer,
        delivery,
        reason,
        answers: (invitation.answers.iter())
            .map(|(email, answer)| Answer {
                person: Person {
                    name: (attendees.iter())
                        .find(|a| same(&a.person.email, email))
                        .map(|a| a.person.name.trim().to_owned())
                        .unwrap_or_default(),
                    email: email.clone(),
                },
                answer: partstat(*answer),
            })
            .collect(),
        tally,
    }
}

impl qobject::InvitationModel {
    fn load(mut self: Pin<&mut Self>, message: f64, account: f64) {
        let message = (message >= 0.0 && account >= 0.0)
            .then_some((MessageId(message as i64), AccountId(account as i64)));
        self.as_mut().rust_mut().message = message;
        self.as_mut().rust_mut().generation += 1;
        let generation = self.generation;
        let Some((message, account)) = message else {
            self.show(generation, None);
            return;
        };
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let s = service();
            let read = async {
                let Some(invitation) = s.engine.invitation(message).await? else {
                    return Ok(None);
                };
                let outbox = match invitation.replies {
                    Some(_) => s.engine.outbox().await?,
                    None => Vec::new(),
                };
                Ok::<_, hyperbox_core::contract::Error>(Some((invitation, outbox)))
            };
            let shown = match read.await {
                Ok(Some((invitation, outbox))) => s.account(account).map(|a| {
                    let card = card(account, &a.address, &invitation, &outbox);
                    (account, card)
                }),
                Ok(None) => None,
                Err(e) => {
                    log::warn!("the invitation of a message did not read: {e}");
                    None
                }
            };
            let _ = qt.queue(move |model| model.show(generation, shown));
        });
    }

    fn show(mut self: Pin<&mut Self>, generation: u64, shown: Option<(AccountId, Card)>) {
        if generation != self.generation {
            return;
        }
        let json = shown
            .as_ref()
            .and_then(|(_, c)| serde_json::to_string(c).ok())
            .unwrap_or_default();
        self.as_mut().rust_mut().shown = shown.as_ref().map(|(a, c)| (*a, c.id));
        if let Some((account, _)) = shown {
            self.as_mut().listen(account);
        }
        let json = QString::from(json.as_str());
        if self.json != json {
            self.as_mut().rust_mut().json = json;
            self.as_mut().json_changed();
        }
    }

    /// Reads the card again when the account's Outbox or mail changes.
    fn listen(mut self: Pin<&mut Self>, account: AccountId) {
        if self.listening {
            return;
        }
        self.as_mut().rust_mut().listening = true;
        let qt = self.qt_thread();
        let mut events = service().engine.events();
        service().spawn(async move {
            loop {
                match events.recv().await {
                    Ok(Event::Outbox { account: a, .. } | Event::ThreadsChanged { account: a })
                        if a == account => {}
                    Ok(_) => continue,
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                }
                if qt.queue(|model| model.reload()).is_err() {
                    return;
                }
            }
        });
    }

    fn reload(self: Pin<&mut Self>) {
        let (message, account) = self
            .message
            .map_or((-1.0, -1.0), |(m, a)| (m.0 as f64, a.0 as f64));
        self.load(message, account);
    }

    fn answer(self: Pin<&mut Self>, value: &QString) {
        let answer = match value.to_string().as_str() {
            "yes" => Rsvp::Yes,
            "maybe" => Rsvp::Maybe,
            "no" => Rsvp::No,
            _ => return,
        };
        let Some((account, id)) = self.shown.filter(|(_, id)| *id >= 0) else {
            return;
        };
        crate::analytics::used(
            hyperbox_analytics::Feature::InviteReply,
            hyperbox_analytics::Via::Invitation,
        );
        let qt = self.qt_thread();
        let request = format!("invitation:{}", uuid::Uuid::new_v4().simple());
        service().spawn(async move {
            let done = (service().engine)
                .answer_invitation(account, id, answer, request)
                .await;
            let _ = qt.queue(move |mut model| match done {
                Ok(()) => model.reload(),
                Err(e) => {
                    let retry = !matches!(e, Error::Rejected(_) | Error::NotFound(_));
                    model
                        .as_mut()
                        .answer_failed(QString::from(user_text(&e).as_str()), retry);
                    model.reload();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_sync::OutboxId;

    const OWN: &str = "omar@example.org";

    fn object(text: &str) -> Object {
        hyperbox_ical::parse(text.replace('\n', "\r\n").as_bytes(), "UTC")
            .unwrap()
            .objects
            .remove(0)
    }

    fn event(partstat: &str, sequence: u32) -> Object {
        object(&format!(
            "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//t//EN\nBEGIN:VEVENT\nUID:u1\n\
             DTSTAMP:20261120T000000Z\nSEQUENCE:{sequence}\nDTSTART:20261121T140000Z\n\
             DTEND:20261121T150000Z\nSUMMARY:Design review\nLOCATION:Room 4\n\
             DESCRIPTION:Join: https://meet.google.com/abc-defg-hij\n\
             ORGANIZER;CN=Lina Haddad:mailto:lina@example.com\n\
             ATTENDEE;CN=Lina Haddad;PARTSTAT=ACCEPTED:mailto:lina@example.com\n\
             ATTENDEE;PARTSTAT={partstat}:mailto:omar@example.org\n\
             ATTENDEE;CN=Dalia Aziz;PARTSTAT=ACCEPTED:mailto:dalia@example.net\n\
             ATTENDEE;PARTSTAT=TENTATIVE:mailto:sara@example.net\n\
             ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:karim@example.net\n\
             END:VEVENT\nEND:VCALENDAR\n"
        ))
    }

    fn invitation(copy: Option<Object>, event: Option<Object>) -> Invitation {
        Invitation {
            id: copy.as_ref().map(|_| 7),
            method: Method::Request,
            outcome: InvitationOutcome::Taken,
            organizer_changed: false,
            sent_by: None,
            verified: true,
            event: copy.clone().or(event),
            copy,
            calendar: None,
            answers: Vec::new(),
            replies: None,
        }
    }

    fn item(id: i64, state: OutboxState) -> OutboxItem {
        OutboxItem {
            id: OutboxId(id),
            account: AccountId(1),
            subject: "Accepted: Design review".into(),
            to: Vec::new(),
            send_at: 0,
            state,
            scheduled: false,
            cancel_on_reply: false,
        }
    }

    #[test]
    fn a_new_invitation_names_the_event_and_waits_for_an_answer() {
        let i = invitation(Some(event("NEEDS-ACTION", 0)), None);
        let c = card(AccountId(1), OWN, &i, &[]);
        assert_eq!(
            (c.kind, c.id, c.method, c.outcome),
            ("event", 7, "request", "taken")
        );
        assert_eq!(c.title, "Design review");
        assert_eq!(c.start_ms, Some(1_795_269_600_000));
        assert_eq!(c.end_ms, Some(1_795_273_200_000));
        assert_eq!(c.organizer.as_ref().unwrap().name, "Lina Haddad");
        assert_eq!(
            (c.others, c.answer, c.delivery, c.updated),
            (3, "", "", false)
        );
        assert_eq!(
            (c.join_name, c.join_url.as_str()),
            ("Google Meet", "https://meet.google.com/abc-defg-hij")
        );
    }

    #[test]
    fn the_last_answer_by_mail_says_where_it_is() {
        let mut i = invitation(Some(event("ACCEPTED", 1)), None);
        i.replies = Some(vec![OutboxId(3)]);
        let state = |outbox: &[OutboxItem]| card(AccountId(1), OWN, &i, outbox).delivery;
        assert_eq!(state(&[item(3, OutboxState::Queued)]), "queued");
        assert_eq!(state(&[item(3, OutboxState::Sending)]), "sending");
        assert_eq!(state(&[item(4, OutboxState::Queued)]), "sent");
        let failed = card(
            AccountId(1),
            OWN,
            &i,
            &[item(3, OutboxState::Failed("Refused.".into()))],
        );
        assert_eq!(
            (failed.delivery, failed.reason.as_str()),
            ("failed", "Refused.")
        );
        assert_eq!((failed.answer, failed.updated), ("yes", true));
    }

    #[test]
    fn a_reply_counts_the_guests_of_the_accounts_own_event() {
        let mut i = invitation(None, Some(event("ACCEPTED", 0)));
        i.method = Method::Reply;
        i.outcome = InvitationOutcome::Answer;
        i.answers = vec![("dalia@example.net".into(), PartStat::Accepted)];
        let c = card(AccountId(1), "lina@example.com", &i, &[]);
        assert_eq!((c.kind, c.id, c.method), ("event", -1, "reply"));
        assert_eq!(c.answers[0].person.name, "Dalia Aziz");
        assert_eq!(
            c.tally,
            Tally {
                yes: 2,
                maybe: 1,
                no: 0,
                none: 1
            }
        );
    }

    #[test]
    fn a_mail_that_changes_nothing_says_why() {
        let mut i = invitation(None, None);
        i.outcome = InvitationOutcome::NotVouched;
        assert_eq!(card(AccountId(1), OWN, &i, &[]).kind, "notVouched");
        i.outcome = InvitationOutcome::Cancelled;
        assert_eq!(card(AccountId(1), OWN, &i, &[]).kind, "unusable");
        i.event = Some(event("NEEDS-ACTION", 2));
        let c = card(AccountId(1), OWN, &i, &[]);
        assert_eq!(
            (c.kind, c.outcome, c.title.as_str()),
            ("event", "cancelled", "Design review")
        );
    }
}
