import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. Words typed in a menu, which has no field for them: "tomorrow 9am"
// in the send menu chooses no time with its space or its Enter, and the menu stays open. The arrow
// keys work after that, an item's own key works, and a space that comes first chooses the current item.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 900
    height: 700

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function key(k) { events.keyClick(k, Qt.NoModifier, -1) }
    function type(words) { for (const c of words) events.keyClickChar(c, Qt.NoModifier, -1) }
    TestEvent { id: events }

    property var log: []
    SendButton {
        id: send
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        clock: () => new Date(2026, 10, 11, 9, 20)
        onSendLaterChosen: when => test.log.push(Qt.formatDateTime(when, "d HH:mm"))
    }
    Menu {
        id: menu
        MenuItem { text: "Archive"; kbd: "E"; onTriggered: test.log.push("archive") }
        MenuItem { text: "Unstar"; kbd: "S"; onTriggered: test.log.push("unstar") }
        MenuItem { text: "Mark as read"; kbd: "U"; onTriggered: test.log.push("read") }
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the button is there", until: () => send.width > 0, then: () => send.openMenu(true) },
            { what: "the send menu is on its first time", until: () => send.menu.opened && send.menu.itemAt(send.menu.currentIndex)?.objectName === "sendLater:laterToday", then: () => {
                test.type("tomorrow 9am")
                test.key(Qt.Key_Return)
                check(test.log.length === 0, "words choose no time, got " + test.log)
                check(send.menu.opened, "the menu stays open")
                send.menu.close()
                test.log = []
                menu.popupFromKeyboard(send)
            } },
            { what: "a menu with keys", until: () => menu.opened, then: () => {
                test.type("ab ")
                check(test.log.length === 0 && menu.opened, "a space after letters runs nothing, got " + test.log)
                test.key(Qt.Key_U)
            } },
            { what: "an item's own key runs it", until: () => !menu.visible, then: () => {
                check(test.log.join() === "read", "U is Mark as read, got " + test.log)
                menu.popupFromKeyboard(send)
            } },
            { what: "the menu again", until: () => menu.opened, then: () => {
                check(menu.currentIndex === 0, "it starts on its first item, got " + menu.currentIndex)
                test.type("b")
                test.key(Qt.Key_Down)
                test.key(Qt.Key_Space)
            } },
            { what: "Down and a space after a letter choose the first item", until: () => !menu.visible, then: () => check(test.log.join() === "read,archive", "got " + test.log) }
        ]
    }
}
