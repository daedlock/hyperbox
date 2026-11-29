import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Booking in the Calendar app (artboards BookAppCalendar,
// BookAppBookings, BookAppCard, BookAppCardCancel, BookAppCardPast): the panel's Copy booking
// link and Bookings with the count; the list's rows, Reschedule with a new time (the panel stays
// open when a new copy of the booking comes, as when its note is saved), the views and Back; a booked event's card with "Booked from your link", Cancel booking with its confirm; a
// past booking's "Mark as no-show".
Item {
    id: test
    readonly property bool busy: driver.busy
    onBusyChanged: if (!busy) app.close()
    BookingHarness { id: app }
    readonly property var kit: app.kit
    function check(ok, what) { app.check(ok, what) }
    function booking(name) {
        for (const view of ["upcoming", "pending", "past", "canceled"]) {
            const found = kit.bookings(view).find(b => b.name === name)
            if (found) return found
        }
        return null
    }
    function block(title) { return app.find(i => i.occurrence !== undefined && i.booked !== undefined && i.occurrence.title === title) }
    property string movedFrom: ""

    StepDriver {
        id: driver
        windows: app.main ? [app.main] : []
        timeout: 8000
        steps: [
            { what: "the app is up", until: () => !!app.main && !!app.shell(), then: () => Booking.useDemo("on") },
            { what: "booking is on", until: () => kit.loaded && kit.turnedOn, then: () => app.main.requestWorkspace(true) },
            { what: "the panel's Booking group", until: () => !!app.named("bookingListRow") && !!app.named("bookingCopyLinkRow"), then: () => {
                check(!app.named("bookingSetupRow"), "no Set up booking while on")
                check(app.named("bookingListRow").count === kit.upcomingCount && kit.upcomingCount > 0, "Bookings shows the count")
                app.click(app.named("bookingCopyLinkRow"))
              } },
            { what: "the link is copied", until: () => app.named("bookingCopyLinkRow").text === qsTr("Link copied"),
              then: () => app.click(app.named("bookingListRow")) },
            { what: "the bookings list", until: () => app.all(i => i.objectName === "bookingRow").length > 0, then: () => {
                check(app.named("bookingListRow").current, "Bookings is the current row")
                app.click(app.all(i => i.objectName === "bookingRow").find(r => r.text === "Daniel Weber"))
              } },
            { what: "Daniel's booking shows", until: () => app.named("bookingDetail")?.booking?.name === "Daniel Weber", then: () => {
                test.movedFrom = booking("Daniel Weber").start
                app.click(app.named("bookingDetailReschedule"))
              } },
            { what: "free times to move to", until: () => app.all(i => i.objectName === "bookingMoveSlot").length > 0, then: () => {
                check(!app.named("bookingConfirmAction").enabled, "Move waits for a time")
                Booking.call("act", JSON.stringify({ id: booking("Daniel Weber").id, action: "note", value: "Bring the plan" }))
              } },
            { what: "a new copy of the booking", until: () => app.named("bookingDetail").booking.hostNote === "Bring the plan", then: () => {
                check(app.all(i => i.objectName === "bookingMoveSlot").length > 0, "the move panel stays open")
                app.click(app.all(i => i.objectName === "bookingMoveSlot")[1])
              } },
            { what: "a time is picked", until: () => app.named("bookingConfirmAction").enabled && app.named("bookingConfirmAction").text.startsWith(qsTr("Move to")),
              then: () => app.click(app.named("bookingConfirmAction")) },
            { what: "the booking moved", until: () => booking("Daniel Weber").start !== test.movedFrom && !app.named("bookingMoveSlot"),
              then: () => app.click(app.find(i => i.clicked !== undefined && i.text === qsTr("Past"))) },
            { what: "the past bookings", until: () => app.all(i => i.objectName === "bookingRow").some(r => r.text === "Omar Ali"),
              then: () => app.click(app.named("bookingListBack")) },
            { what: "back to the week", until: () => !app.named("bookingList") && !!block("Lena Fischer · Intro call"), then: () => {
                check(block("Lena Fischer · Intro call").booked, "a booked event has the link mark")
                app.click(block("Lena Fischer · Intro call"))
              } },
            { what: "the event's card shows the booking", until: () => !!app.named("bookingVia"), then: () => {
                check(app.named("bookingVia").text.startsWith(qsTr("Booked from your link") + " · Intro call"), "how it was booked: " + app.named("bookingVia").text)
                app.click(app.named("bookingCancel"))
              } },
            { what: "Cancel asks first", until: () => app.named("bookingConfirmAction")?.text === qsTr("Cancel booking"), then: () => {
                check(!!app.named("bookingKeepIt"), "Keep it is the way back")
                app.named("bookingActionMessage").text = "Something came up."
                app.click(app.named("bookingConfirmAction"))
              } },
            { what: "the booking is canceled", until: () => booking("Lena Fischer").status === "canceled", then: () => {
                app.key(Qt.Key_Escape)
              } },
            { what: "the card closed", until: () => !app.named("bookingVia") && !!block("Omar Ali · 30 min meeting"),
              then: () => app.click(block("Omar Ali · 30 min meeting")) },
            { what: "a past booking asks about a no-show", until: () => !!app.named("bookingNoShow"), then: () => {
                check(!app.named("bookingCancel") && !app.named("bookingReschedule"), "no Cancel or Reschedule after the meeting")
                app.click(app.named("bookingNoShow"))
              } },
            { what: "it is marked", until: () => booking("Omar Ali").noShow === true, then: () => app.key(Qt.Key_Escape) }
        ]
    }
}
