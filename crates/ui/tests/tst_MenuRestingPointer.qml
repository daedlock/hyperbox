import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. A menu that a key opens under a pointer at rest: its first item
// is current and Enter runs that one, the item under the pointer has no hover look, and the arrows
// go on from the first item. The first move of the pointer makes the item under it current.
Item {
    id: test
    width: 600
    height: 500
    readonly property bool busy: driver.busy
    property var log: []

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function key(k) { events.keyClick(k, Qt.NoModifier, -1) }
    // The pointer is where the third item comes.
    readonly property point place: Qt.point(home.x + 60, home.y + home.height + Theme.space1 + menu.padding + 75)
    function point(dx) { events.mouseMove(test, place.x + dx, place.y, -1, Qt.NoButton, Qt.NoModifier) }
    TestEvent { id: events }

    Button { id: home; x: 40; y: 40; text: "More" }
    Menu {
        id: menu
        MenuItem { id: first; text: "Archive"; onTriggered: test.log.push("first") }
        MenuItem { id: second; text: "Snooze"; onTriggered: test.log.push("second") }
        MenuItem { id: third; text: "Star"; onTriggered: test.log.push("third") }
        MenuItem { id: fourth; text: "Delete"; onTriggered: test.log.push("fourth") }
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the button shows", until: () => home.visible, then: () => {
                  test.point(0)
                  home.forceActiveFocus(Qt.TabFocusReason)
                  menu.popupFromKeyboard(home)
              } },
            // Qt tells the new items of the pointer with a later frame; a move of nothing does so now.
            { what: "the menu is open under the pointer", until: () => menu.opened, then: () => test.point(0) },
            { what: "the pointer rests on the third item", until: () => third.hovered && driver.waited > 100, then: () => {
                  test.check(menu.currentIndex === 0 && first.keyCurrent, "the first item is current, got " + menu.currentIndex)
                  test.check(Qt.colorEqual(third.background.color, "transparent"), "the item under the pointer has no hover look")
                  test.key(Qt.Key_Return)
              } },
            { what: "Enter closes the menu", until: () => !menu.visible, then: () => {
                  test.check(test.log.join() === "first", "Enter runs the first item, got " + test.log)
                  menu.popupFromKeyboard(home)
              } },
            { what: "it opens again", until: () => menu.opened, then: () => test.point(0) },
            { what: "the pointer rests again", until: () => third.hovered && driver.waited > 100, then: () => {
                  test.key(Qt.Key_Down)
                  test.check(menu.currentIndex === 1 && second.keyCurrent, "Down goes from the first item to the second, got " + menu.currentIndex)
                  test.point(3)
              } },
            { what: "a move makes the item under the pointer current", until: () => menu.currentIndex === 2 && !menu.keyboardCurrent, then: () => {
                  test.check(!Qt.colorEqual(third.background.color, "transparent"), "it has the hover look")
                  test.key(Qt.Key_Return)
              } },
            { what: "Enter closes it", until: () => !menu.visible, then: () => {
                  test.check(test.log.join() === "first,third", "Enter runs the pointer's item, got " + test.log)
              } },
        ]
    }
}
