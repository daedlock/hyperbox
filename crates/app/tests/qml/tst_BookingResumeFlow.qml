import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A setup that stops and goes on (artboards BookAppError,
// BookAppResume): "Turn on booking" stops at the calendar access; the steps show where, the footer
// says the choices are saved, and booking is not on. Settings › Booking then offers "Continue
// where you stopped"; Start over goes back to step 1 with the choices; Finish later keeps them;
// Continue setup goes on; Try again finishes the steps that did not run. At the end there is one
// link, one set of calendars and one event type.
Item {
    id: test
    readonly property bool busy: driver.busy
    onBusyChanged: if (!busy) app.close()
    BookingHarness { id: app }
    readonly property var kit: app.kit
    function check(ok, what) { app.check(ok, what) }
    function next() { return app.named("bookingSetupNext") }
    function atStep(n) { return !!app.named("bookingSetup") && app.named("bookingSetup").step === n && app.settled(next()) && next().enabled }
    function stopped() { return !!kit.turning?.error && next()?.text === qsTr("Try again") }

    StepDriver {
        id: driver
        windows: app.main ? [app.main] : []
        timeout: 8000
        steps: [
            { what: "the app is up", until: () => !!app.main && !!app.shell(), then: () => Booking.useDemo("off") },
            { what: "booking is off", until: () => kit.loaded && !kit.turnedOn, then: () => app.main.openBookingAt("settings") },
            { what: "Settings › Booking", until: () => !!app.named("bookingSetUp"), then: () => app.click(app.named("bookingSetUp")) },
            { what: "step 1", until: () => atStep(1) && app.named("bookingSlugState")?.text === qsTr("Free"), then: () => app.click(next()) },
            { what: "step 2", until: () => atStep(2), then: () => app.click(next()) },
            { what: "step 3", until: () => atStep(3), then: () => { Booking.useDemo("failAccess"); app.click(next()) } },
            { what: "Turn on stops at the calendar access", until: () => stopped(), then: () => {
                check(kit.turning.step === 2, "it stopped at step 2: " + kit.turning.step)
                check(!kit.turnedOn, "booking is not on")
                check(!!app.find(i => i.text === qsTr("Not on yet. Your choices are saved on this computer.")), "the footer says the choices are saved")
                Booking.useDemo("reachable")
                app.main.openBookingAt("settings")
              } },
            { what: "Continue where you stopped", until: () => !!app.named("bookingResume") && app.settled(app.named("bookingStartOver")), then: () => {
                check(!app.named("bookingSetUp"), "the resume card replaces Set up booking")
                app.click(app.named("bookingStartOver"))
              } },
            { what: "Start over is step 1 with the choices", until: () => atStep(1), then: () => {
                check(kit.setup.slug === "hossam", "the link is kept: " + kit.setup.slug)
                app.click(app.named("bookingSetupBack"))
              } },
            { what: "Finish later goes back", until: () => !!app.named("bookingResume") && app.settled(app.named("bookingContinueSetup")),
              then: () => app.click(app.named("bookingContinueSetup")) },
            { what: "Continue setup", until: () => atStep(1), then: () => app.click(next()) },
            { what: "step 2 again", until: () => atStep(2), then: () => app.click(next()) },
            { what: "step 3 again", until: () => atStep(3), then: () => { Booking.useDemo("failAccess"); app.click(next()) } },
            { what: "it stops again", until: () => stopped(), then: () => { Booking.useDemo("reachable"); app.click(next()) } },
            { what: "Try again turns booking on", until: () => kit.turnedOn && !!app.named("bookingDone"), then: () => {
                check(!kit.setup, "the setup is done")
                check(kit.eventTypes.length === 1, "one event type: " + kit.eventTypes.length)
                check(kit.connections.length === 3, "each account's access once: " + kit.connections.length)
                check(kit.calendars.filter(c => c.target).length === 1, "one calendar for new bookings")
              } }
        ]
    }
}
