import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Booking in a reply (artboards BookAppComposeMenu,
// BookAppComposeShare, BookAppComposeInserted, BookAppComposeMenuOff): More › Insert booking link
// opens its submenu, and an event type puts its link at the caret; the single-use link; Share
// times writes the picked times into the draft while they are picked, and Insert keeps them;
// while booking is off, More › Set up booking… opens Settings › Booking. A click on More while the
// menus still fade out opens it again; a click on More while it is open closes it.
Item {
    id: test
    readonly property bool busy: driver.busy
    onBusyChanged: if (!busy) app.close()
    BookingHarness { id: app }
    readonly property var kit: app.kit
    function check(ok, what) { app.check(ok, what) }
    function reply() { return app.shell()?.compose.replyEditor ?? null }
    function draft() { return String(reply()?.editor.content().text ?? "") }
    function moreMenu() { return app.named("bookingComposeMenu")?.onMenu ?? null }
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
            { what: "More shows booking", until: () => !!linkItem() && !!app.named("bookingShareTimesItem"), then: () => {
                // The menu is taller on its first open than when popup() placed it.
                check(moreMenu().y + moreMenu().height < 0, "More opens above its button, not over it")
                app.hover(linkItem())
              } },
            { what: "the submenu opens", until: () => app.all(i => i.objectName === "bookingInsertLink").length === 3, then: () => {
                app.click(app.all(i => i.objectName === "bookingInsertLink").find(i => i.text === "30 min meeting"))
                // The menus are in their exit transition now.
                check(moreMenu().visible && !moreMenu().opened, "the menus close")
                app.click(app.named("replyMore"))
              } },
            { what: "the link is in the draft and More opens again", until: () => draft().includes(kit.eventTypes.find(t => t.title === "30 min meeting").url)
                && moreMenu().opened, then: () => app.click(app.named("replyMore")) },
            { what: "a click on More closes it", until: () => !moreMenu().visible, then: () => app.click(app.named("replyMore")) },
            { what: "More opens", until: () => !!linkItem() && moreMenu().opened, then: () => app.hover(linkItem()) },
            { what: "the single-use link", until: () => !!app.named("bookingInsertSingleUse"), then: () => app.click(app.named("bookingInsertSingleUse")) },
            { what: "a second link is in the draft", until: () => count(draft(), qsTr("Book a time with me: ")) === 2 && !moreMenu().visible, then: () => {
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
