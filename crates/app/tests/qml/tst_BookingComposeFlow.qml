import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Booking in a reply (artboards BookAppComposeMenu,
// BookAppComposeShare, BookAppComposeInserted, BookAppComposeMenuOff): More › Insert booking link
// opens its submenu, and an event type puts its link at the caret; the single-use link; Share
// times writes the picked times into the draft while they are picked, and Insert keeps them;
// while booking is off, More › Set up booking… opens Settings › Booking.
Item {
    id: test
    readonly property bool busy: driver.busy
    onBusyChanged: if (!busy) app.close()
    BookingHarness { id: app }
    readonly property var kit: app.kit
    function check(ok, what) { app.check(ok, what) }
    function reply() { return app.shell()?.compose.replyEditor ?? null }
    function draft() { return String(reply()?.text ?? "") }
    function linkItem() { return app.find(i => i.subMenu !== undefined && i.subMenu !== null && i.text === qsTr("Insert booking link")) }
    function count(text, part) { return text.split(part).length - 1 }
    property string before: ""

    StepDriver {
        id: driver
        windows: app.main ? [app.main] : []
        timeout: 8000
        steps: [
            { what: "the app is up", until: () => !!app.main && !!app.shell(), then: () => Booking.useDemo("on") },
            { what: "booking is on", until: () => kit.loaded && kit.turnedOn && !!app.button(qsTr("Reply")),
              then: () => app.click(app.button(qsTr("Reply"))) },
            { what: "the reply opens", until: () => app.settled(app.named("replyMore")) && !!reply()?.visible, then: () => app.click(app.named("replyMore")) },
            { what: "More shows booking", until: () => !!linkItem() && !!app.named("bookingShareTimesItem"), then: () => app.hover(linkItem()) },
            { what: "the submenu opens", until: () => app.all(i => i.objectName === "bookingInsertLink").length === 3, then: () => {
                app.click(app.all(i => i.objectName === "bookingInsertLink").find(i => i.text === "30 min meeting"))
              } },
            { what: "the link is in the draft", until: () => draft().includes(kit.eventTypes.find(t => t.title === "30 min meeting").url) && app.menusClosed(), then: () => {
                check(!linkItem(), "the menus closed")
                app.click(app.named("replyMore"))
              } },
            { what: "More opens again", until: () => !!linkItem(), then: () => app.hover(linkItem()) },
            { what: "the single-use link", until: () => !!app.named("bookingInsertSingleUse"), then: () => app.click(app.named("bookingInsertSingleUse")) },
            { what: "a second link is in the draft", until: () => count(draft(), qsTr("Book a time with me: ")) === 2 && app.menusClosed(), then: () => {
                test.before = draft()
                app.click(app.named("replyMore"))
              } },
            { what: "More for Share times", until: () => !!app.named("bookingShareTimesItem"), then: () => app.click(app.named("bookingShareTimesItem")) },
            { what: "Share times opens", until: () => app.all(i => i.objectName === "bookingShareSlot").length >= 4, then: () => {
                check(!app.named("bookingShareInsert").enabled, "Insert waits for a time")
                const slots = app.all(i => i.objectName === "bookingShareSlot")
                app.click(slots[0])
                app.click(slots[3])
              } },
            { what: "the times are in the draft at once", until: () => draft() !== test.before && app.named("bookingShareInsert").enabled, then: () => {
                check(draft().startsWith(test.before.slice(0, 10)), "the draft keeps its text")
                app.click(app.named("bookingShareInsert"))
              } },
            { what: "Insert keeps them", until: () => !app.named("bookingShareTimes") && draft() !== test.before, then: () => Booking.useDemo("off") },
            { what: "booking is off", until: () => kit.loaded && !kit.turnedOn, then: () => app.click(app.named("replyMore")) },
            { what: "More offers the setup", until: () => !!app.named("bookingSetUpItem"), then: () => {
                check(!linkItem(), "no booking link while off")
                app.click(app.named("bookingSetUpItem"))
              } },
            { what: "Settings › Booking opens", until: () => !!app.named("bookingOff") || !!app.named("bookingSetup") }
        ]
    }
}
