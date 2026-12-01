import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Settings › Booking while booking is on (artboards BookAppHub,
// BookAppHubMenu, BookAppEditor, BookAppEditorDirty, BookAppEditorError, BookAppHubPaused,
// BookAppHubCalError, BookAppTurnOff): Copy link, the single-use link in the link's menu, an event
// type's switch, the editor (a name, a link another event type uses, Save, the tabs), the hours
// page, Change calendars with Save, the paused banner's one-click fix, the calendar sign-in banner,
// and Turn off with its dialog.
Item {
    id: test
    readonly property bool busy: driver.busy
    onBusyChanged: if (!busy) app.close()
    BookingHarness { id: app }
    readonly property var kit: app.kit
    function check(ok, what) { app.check(ok, what) }
    function type(title) { return kit.eventTypes.find(t => t.title === title) }
    function typeSwitch(title) { return app.find(i => i.objectName === "bookingTypeActive" && i.text === qsTr("People can book %1").arg(title)) }
    // A label with this text: a toast, a dialog's line.
    function toast(text) { return !!app.find(i => i.text === text && i.clicked === undefined) }
    function editor() { return app.named("bookingEditor") }
    function banner() { return app.named("bookingHubBanner") }

    StepDriver {
        id: driver
        windows: app.main ? [app.main] : []
        timeout: 8000
        steps: [
            { what: "the app is up", until: () => !!app.main && !!app.shell(), then: () => Booking.useDemo("on") },
            { what: "booking is on", until: () => kit.loaded && kit.turnedOn && kit.eventTypes.length === 3, then: () => app.main.openBookingAt("settings") },
            { what: "the booking settings", until: () => app.named("bookingLinkState")?.text === qsTr("Link is on"), then: () => {
                check(!banner(), "no banner while all is well")
                check(app.named("bookingLinkMeta").text === " · " + qsTr("3 upcoming") + " · " && app.named("bookingLinkPending").text === qsTr("1 needs approval"), "the bookings: " + app.named("bookingLinkMeta").text)
                app.click(app.named("bookingCopyLink"))
              } },
            { what: "Copy link says Copied", until: () => app.named("bookingCopyLink").text === qsTr("Copied"), then: () => app.click(app.named("bookingLinkMore")) },
            { what: "the link's menu opens", until: () => !!app.named("bookingSingleUse"), then: () => app.click(app.named("bookingSingleUse")) },
            { what: "a single-use link is copied", until: () => toast(qsTr("Single-use link copied. It works for one booking.")), then: () => app.click(typeSwitch("Intro call")) },
            { what: "Intro call is off", until: () => type("Intro call").active === false, then: () => {
                check(app.find(i => i.objectName === "bookingEditType" && i.title === "Intro call").description.startsWith(qsTr("Off · ")), "the row says Off")
                app.click(typeSwitch("Intro call"))
              } },
            { what: "Intro call is on again", until: () => type("Intro call").active === true,
              then: () => app.click(app.find(i => i.objectName === "bookingEditType" && i.title === "30 min meeting")) },
            { what: "the editor opens", until: () => !!editor() && !!app.named("bookingEditorName"), then: () => {
                check(!app.named("bookingEditorBar"), "no bar before a change")
                app.named("bookingEditorName").text = "Quick chat"
              } },
            { what: "a change shows the bar", until: () => app.inWindow(app.named("bookingEditorSave")) && editor().dirty, then: () => {
                app.named("bookingEditorSlug").text = type("Intro call").slug
                app.click(app.named("bookingEditorSave"))
              } },
            { what: "a link that another event type uses is not saved", until: () => editor().slugError !== "", then: () => {
                check(editor().slugError === qsTr("Your %1 uses this link.").arg("Intro call"), "the error names it: " + editor().slugError)
                check(!app.named("bookingEditorSave").enabled, "Save waits for another link")
                app.named("bookingEditorSlug").text = "quick-chat"
              } },
            { what: "another link clears the error", until: () => editor().slugError === "" && app.named("bookingEditorSave").enabled,
              then: () => app.click(app.named("bookingEditorSave")) },
            { what: "Save keeps the change", until: () => !!type("Quick chat") && type("Quick chat").slug === "quick-chat" && !editor().dirty, then: () => {
                check(!!app.named("bookingEditorBar"), "the bar says Saved for a moment")
                app.click(app.find(i => i.clicked !== undefined && i.text === qsTr("Limits")))
              } },
            { what: "the Limits tab", until: () => editor().tab === "limits",
              then: () => app.click(app.find(i => i.clicked !== undefined && i.text === qsTr("Questions"))) },
            { what: "the Questions tab", until: () => editor().tab === "questions", then: () => app.click(app.named("bookingEditorBack")) },
            { what: "back in the booking settings", until: () => !!app.named("bookingHoursRow"), then: () => app.click(app.named("bookingHoursRow")) },
            { what: "the hours page", until: () => !!app.named("bookingHoursStep") && !!app.named("bookingSubPageBack"), then: () => {
                check(!app.named("bookingSubPageSave"), "no Save before a change")
                app.click(app.named("bookingSubPageBack"))
              } },
            { what: "back again", until: () => !!app.named("bookingChangeCalendars"), then: () => app.click(app.named("bookingChangeCalendars")) },
            { what: "the calendars page", until: () => app.all(i => i.objectName === "bookingCalendarCheck").length > 0,
              then: () => app.click(app.all(i => i.objectName === "bookingCalendarCheck").find(c => c.text === "Family")) },
            { what: "a change shows Save", until: () => app.inWindow(app.named("bookingSubPageSave")), then: () => app.click(app.named("bookingSubPageSave")) },
            { what: "Save sends the calendars", until: () => !!app.named("bookingHub") && !kit.calendars.some(c => c.name === "Family" && c.checkBusy), then: () => {
                check(toast(qsTr("Saved. Your page shows the change now.")), "a toast says it is saved")
                Booking.useDemo("paused")
              } },
            { what: "booking is paused", until: () => kit.paused && !!banner(), then: () => {
                check(app.named("bookingLinkState").text === qsTr("Link is paused"), "the link says Paused")
                check(banner().action.startsWith(qsTr("Use ")), "the banner offers a calendar: " + banner().action)
                app.click(app.find(i => i.clicked !== undefined && i.text === banner().action))
              } },
            { what: "one click takes another calendar", until: () => !kit.paused && !banner(), then: () => {
                check(kit.calendars.filter(c => c.target).length === 1, "one calendar takes new bookings")
                Booking.useDemo("calError")
              } },
            { what: "a calendar sign-in expired", until: () => !!banner() && banner().action === qsTr("Sign in again"), then: () => {
                check(app.named("bookingLinkState").text.endsWith(qsTr("needs sign-in")), "the link says so: " + app.named("bookingLinkState").text)
                app.click(app.named("bookingTurnOff"))
              } },
            { what: "Turn off asks first", until: () => toast(qsTr("Turn off booking?")) && app.inWindow(app.button(qsTr("Turn off"))), then: () => {
                check(toast(qsTr("Your event types stay on this computer for next time.")), "it says what stays")
                app.click(app.find(i => i.clicked !== undefined && i.text === qsTr("Turn off")))
              } },
            { what: "booking is off", until: () => !kit.turnedOn && !!app.named("bookingOff"), then: () => {
                check(toast(qsTr("Booking is off. Your link no longer works.")), "a toast says it is off")
                check(kit.snapshot.kept === 3, "the event types stay for next time: " + kit.snapshot.kept)
              } }
        ]
    }
}
