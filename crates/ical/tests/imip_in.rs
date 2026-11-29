//! The helpers that the engine uses around `itip::receive` for invitations from mail (HB-199):
//! the trusted delegate, the receiver check, the version a removed copy keeps, and the own
//! answer.

use hyperbox_ical::itip::{
    Holder, Ignored, Receipt, Received, Version, attends, organizer_of_object, read, receive,
    set_own_answer, trust, version_of,
};
use hyperbox_ical::{Object, PartStat};

const NOW: i64 = 1_795_132_800_000;

fn request(organizer: &str, extra: &str) -> Object {
    let text = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:u@example.com\r\n\
         DTSTAMP:20261110T000000Z\r\nDTSTART:20261201T090000Z\r\nDTEND:20261201T100000Z\r\n\
         SEQUENCE:1\r\nSUMMARY:Plan\r\nORGANIZER{organizer}\r\n\
         ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:Sam@Example.org\r\n{extra}END:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    read(text.as_bytes(), "UTC").unwrap().objects.remove(0)
}

fn receipt() -> Receipt {
    Receipt {
        holder: Holder::Attendee,
        now_ms: NOW,
    }
}

/// The organizer named a delegate in its own message: that adds no trust, so the delegate's
/// later message is refused once the copy is trusted as the engine stores it.
#[test]
fn only_the_trusted_delegate_may_send_for_the_organizer() {
    let named = request(
        ";SENT-BY=\"mailto:pa@example.com\":mailto:alex@example.com",
        "",
    );
    let first = receive(
        None,
        hyperbox_ical::itip::Method::Request,
        &named,
        "alex@example.com",
        receipt(),
    );
    let Received::Updated { object, .. } = first else {
        panic!("{first:?}");
    };
    let mut update = named.clone();
    update.master.as_mut().unwrap().sequence = 2;
    let untrusted = trust(&object, None);
    let from_pa = receive(
        Some(&untrusted),
        hyperbox_ical::itip::Method::Request,
        &update,
        "pa@example.com",
        receipt(),
    );
    assert_eq!(from_pa, Received::Unchanged(Ignored::NotFromOrganizer));
    // A delegate trusted at the first message may send.
    let trusted = trust(&object, Some("mailto:PA@example.com"));
    let ok = receive(
        Some(&trusted),
        hyperbox_ical::itip::Method::Request,
        &update,
        "pa@example.com",
        receipt(),
    );
    assert!(matches!(ok, Received::Updated { .. }), "{ok:?}");
}

#[test]
fn the_receiver_check_and_the_organizer_address() {
    let object = request(":MAILTO:Alex@Example.com", "");
    assert!(attends(&object, "sam@example.org"));
    assert!(attends(&object, " SAM@example.org "));
    assert!(!attends(&object, "kim@example.org"));
    assert_eq!(
        organizer_of_object(&object).as_deref(),
        Some("alex@example.com")
    );
}

#[test]
fn a_far_future_stamp_counts_as_now() {
    let object = request(":mailto:alex@example.com", "");
    assert_eq!(
        version_of(&object, NOW),
        Version {
            sequence: 1,
            stamp: Some(1_794_268_800_000),
        }
    );
    // The clock of this computer is a year behind the stamp: it counts as now.
    let early = NOW - 400 * 86_400_000;
    assert_eq!(version_of(&object, early).stamp, Some(early));
    assert!(
        Version {
            sequence: 2,
            stamp: None
        } > version_of(&object, NOW)
    );
}

#[test]
fn the_own_answer_goes_on_each_event_of_the_account() {
    let mut object = request(":mailto:alex@example.com", "");
    assert!(set_own_answer(
        &mut object,
        "sam@example.org",
        PartStat::Accepted
    ));
    let master = object.master.as_ref().unwrap();
    assert_eq!(master.attendees[0].status, PartStat::Accepted);
    assert!(!set_own_answer(
        &mut object,
        "kim@example.org",
        PartStat::Declined
    ));
}
