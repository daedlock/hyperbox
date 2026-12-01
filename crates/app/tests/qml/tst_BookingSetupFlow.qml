import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. J1 in Settings › Booking on the demo booking service (artboards
// BookAppOff … BookAppDone): "Set up booking" fills in the defaults; the link field cleans what
// is typed and shows a taken link with free ones; a calendar turns off and on; a time is picked
// from a list (never typed); a range is removed and added; the week's grip moves with the keys;
// "Turn on booking" makes the link, the calendars, the hours and "30 min meeting"; Copy link and
// Done lead to the booking settings. With the defaults it is four clicks.
Item {
    id: test
    readonly property bool busy: driver.busy
    onBusyChanged: if (!busy) app.close()
    BookingHarness { id: app }
    readonly property var kit: app.kit
    function check(ok, what) { app.check(ok, what) }
    function setup() { return kit.setup ?? {} }

    StepDriver {
        id: driver
        windows: app.main ? [app.main] : []
        timeout: 8000
        steps: [
            { what: "the app is up", until: () => !!app.main && !!app.shell(), then: () => Booking.useDemo("off") },
            { what: "booking is off", until: () => kit.loaded && !kit.turnedOn, then: () => app.main.openBookingAt("settings") },
            { what: "Settings › Booking shows off", until: () => !!app.named("bookingOff"), then: () => {
                check(!!app.button(qsTr("Set up booking")), "one action: Set up booking")
                app.click(app.named("bookingSetUp"))
              } },
            { what: "step 1 opens with the defaults", until: () => !!app.named("bookingSetupSlug") && app.named("bookingSlugState")?.text === qsTr("Free"), then: () => {
                check(setup().name === "Hossam Saraya", "the name from the account: " + setup().name)
                check(setup().slug === "hossam", "the first free link: " + setup().slug)
                const field = app.named("bookingSetupSlug")
                field.input.forceActiveFocus()
                field.text = "Meet Me"
              } },
            { what: "typing is cleaned and checked", until: () => app.named("bookingSlugState")?.text === qsTr("Free"), then: () => {
                check(app.named("bookingSetupSlug").text === "meet-me", "spaces became dashes: " + app.named("bookingSetupSlug").text)
                app.named("bookingSetupSlug").text = "meet"
              } },
            { what: "a taken link offers free ones", until: () => app.all(i => i.objectName === "bookingSlugSuggestion").length === 3, then: () => {
                check(!app.named("bookingSetupNext").enabled, "Continue waits for a free link")
                app.click(app.all(i => i.objectName === "bookingSlugSuggestion")[0])
              } },
            { what: "a suggestion is picked", until: () => setup().slug === "hossam" && app.named("bookingSetupNext").enabled,
              then: () => app.click(app.named("bookingSetupNext")) },
            { what: "step 2: the calendars", until: () => !!app.named("bookingCalendarsStep"), then: () => {
                const checks = app.all(i => i.objectName === "bookingCalendarCheck")
                check(checks.length === 8, "every calendar is listed: " + checks.length)
                check(checks.filter(c => c.checked).length === 6, "own writable calendars are on")
                app.click(checks.find(c => c.text === "Family"))
              } },
            { what: "Family is off", until: () => !setup().calendars.find(c => c.name === "Family").checkBusy,
              then: () => app.click(app.all(i => i.objectName === "bookingCalendarCheck").find(c => c.text === "Family")) },
            { what: "Family is on again", until: () => setup().calendars.find(c => c.name === "Family").checkBusy, then: () => {
                check(setup().calendars.filter(c => c.target).map(c => c.name).join() === "Personal", "bookings go into Personal")
                app.click(app.named("bookingFreeNextDay"))
                app.click(app.named("bookingSetupNext"))
              } },
            { what: "step 3: the hours", until: () => !!app.named("bookingHoursStep"), then: () => {
                const wedEnd = app.find(i => i.objectName === "bookingEndTime" && i.dayIndex === 3)
                app.click(wedEnd)
              } },
            { what: "the time list opens", until: () => !!app.find(i => i.text === "4:30 PM" && i.clicked !== undefined), then: () => {
                const early = app.find(i => i.text === "8:45 AM" && i.clicked !== undefined)
                check(!early || early.disabled, "an end before the start is off")
                app.click(app.find(i => i.text === "4:30 PM" && i.clicked !== undefined))
              } },
            { what: "Wednesday ends at 4:30 PM", until: () => setup().schedule.weekly[3][0][1] === 990, then: () => {
                const removes = app.all(i => i.objectName === "bookingRemoveRange")
                app.click(removes[removes.length - 1])
              } },
            { what: "Friday has no hours", until: () => setup().schedule.weekly[5].length === 0, then: () => {
                app.click(app.all(i => i.objectName === "bookingAddRange")[4])
              } },
            { what: "Friday is back, 9 to 5", until: () => setup().schedule.weekly[5].length === 1, then: () => {
                check(setup().schedule.weekly[5][0].join() === "540,1020", "a new day starts 9 to 5")
                const grip = app.find(i => i.Accessible.role === Accessible.Slider && i.Accessible.name === qsTr("Start on %1").arg(qsTr("Monday")))
                grip.forceActiveFocus(Qt.TabFocusReason)
                app.key(Qt.Key_Down, Qt.ShiftModifier)
              } },
            { what: "the grip moved an hour", until: () => setup().schedule.weekly[1][0][0] === 600, then: () => app.click(app.named("bookingSetupNext")) },
            { what: "booking is on", until: () => kit.turnedOn && !!app.named("bookingDone"), then: () => {
                check(kit.eventTypes.length === 1 && kit.eventTypes[0].title === "30 min meeting", "the first event type")
                check(kit.calendars.length === 6 && kit.calendars.filter(c => c.target).length === 1, "the calendars are on the service")
                check(kit.schedules[0].weekly[1][0].join() === "600,1020", "the hours are the ones set")
                app.click(app.named("bookingDoneCopy"))
              } },
            { what: "Copy link says Copied", until: () => app.named("bookingDoneCopy").text === qsTr("Copied"), then: () => app.click(app.named("bookingDoneButton")) },
            { what: "Done opens the booking settings", until: () => !!app.named("bookingHub") && app.named("bookingLinkState")?.text === qsTr("Link is on") }
        ]
    }
}
