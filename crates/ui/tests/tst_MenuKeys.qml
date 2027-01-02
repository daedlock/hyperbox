import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. The menu decisions, with real keys and clicks:
// opened from the keyboard, the first item is current (the tick); Up and Down wrap and skip the
// title; Home and End; a disabled item is reached, shows its reason at once, and ignores Enter and
// a click; an item's own key runs it (no type-ahead: U runs "Mark as read", never "Unstar"); a
// pointer move makes the item under it current with the hover look; Esc gives the focus back.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function same(a, b) {
        return Qt.colorEqual(a, b)
    }
    function key(k) {
        events.keyClick(k, Qt.NoModifier, -1)
    }
    function tooltipOf(item) {
        return item.reasonTooltip
    }
    TestEvent { id: events }

    property var log: []

    Button { id: home; x: 40; y: 40; text: "More" }

    Menu {
        id: menu
        MenuText { text: "3 selected" }
        MenuItem { id: archive; text: "Archive"; icon.name: "archive"; kbd: "E"; onTriggered: test.log.push("archive") }
        MenuItem { id: move; text: "Move to folder"; icon.name: "move"; kbd: "V"; enabled: false; reason: "Pick threads from one account to move them."; onTriggered: test.log.push("move") }
        MenuItem { id: unstar; text: "Unstar"; icon.name: "star"; kbd: "S"; onTriggered: test.log.push("unstar") }
        MenuItem { id: read; text: "Mark as read"; icon.name: "mark-read"; kbd: "U"; onTriggered: test.log.push("read") }
        MenuSeparator {}
        MenuItem { id: del; text: "Delete"; icon.name: "trash"; kbd: "#"; danger: true; onTriggered: test.log.push("delete") }
    }

    Component.onCompleted: {
        home.forceActiveFocus(Qt.TabFocusReason)
        menu.popupFromKeyboard(home)
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the menu opens from the keyboard", until: () => menu.opened,
              then: () => {
                  check(menu.currentIndex === 1 && archive.keyCurrent, "the first item is current, not the title")
                  check(same(archive.background.color, Theme.surfaceRaisedSelected) && archive.background.children[0].visible, "the current item has the palette's look: the fill and the tick")
                  test.key(Qt.Key_Up)
                  check(menu.currentIndex === 6, "Up on the first item wraps to the last; got " + menu.currentIndex)
                  test.key(Qt.Key_Down)
                  check(menu.currentIndex === 1, "Down on the last item wraps to the first, past the title")
                  test.key(Qt.Key_Down)
                  check(menu.currentIndex === 2 && move.keyCurrent, "Down reaches the disabled item")
                  check(same(move.background.color, Theme.surfaceRaisedHover), "a disabled current item: surface-raised-hover and the tick")
                  check(tooltipOf(move).delay === 0, "its reason shows at once (no delay)")
              } },
            { what: "the reason's tooltip opens", until: () => tooltipOf(move).opened,
              then: () => {
                  check(tooltipOf(move).x === move.x + move.width + 12, "the reason sits 12 px to the right of the item")
                  test.key(Qt.Key_Return)
                  test.key(Qt.Key_Space)
                  check(test.log.length === 0 && menu.visible, "Enter and Space on a disabled item do nothing")
                  test.key(Qt.Key_End)
                  check(menu.currentIndex === 6, "End goes to the last item")
                  test.key(Qt.Key_Home)
                  check(menu.currentIndex === 1, "Home goes to the first item")
                  test.key(Qt.Key_V)
                  check(test.log.length === 0 && menu.visible, "the key of a disabled item does nothing")
                  const at = move.mapToItem(test, 20, 15)
                  events.mouseClick(test, at.x, at.y, Qt.LeftButton, Qt.NoModifier, -1)
                  check(test.log.length === 0 && menu.visible, "a click on a disabled item does nothing")
                  // Two moves, as of a real pointer: the first one only brings it over the menu.
                  events.mouseMove(test, at.x, at.y + 28, -1, Qt.NoButton, Qt.NoModifier)
                  events.mouseMove(test, at.x, at.y + 30, -1, Qt.NoButton, Qt.NoModifier)
              } },
            { what: "a pointer move makes the item under it current", until: () => menu.currentIndex === 3,
              then: () => {
                  check(!unstar.keyCurrent && same(unstar.background.color, Theme.surfaceRaisedHover), "the pointer's item has the hover look, no tick")
                  test.key(Qt.Key_U)
              } },
            { what: "U runs Mark as read and closes the menu", until: () => !menu.visible,
              then: () => {
                  check(test.log.join() === "read", "U runs Mark as read, not a jump to Unstar; got " + test.log)
                  check(home.activeFocus, "the focus is back on the button")
                  menu.popupFromKeyboard(home)
              } },
            { what: "the menu opens again", until: () => menu.opened,
              then: () => test.key(Qt.Key_Escape) },
            { what: "Esc closes it", until: () => !menu.visible,
              then: () => check(home.activeFocus && test.log.length === 1, "Esc closes with no action; the focus is back") },
        ]
    }
}
