import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// A double click on a menu item runs it once: the menu fades out after the first click, and the
// second click must not run the item again, nor reach what is under the menu.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 600
    height: 400
    property int hits: 0
    property int chosen: 0

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function place() { return item.mapToItem(test, item.width / 2, item.height / 2) }
    TestEvent { id: events }

    MouseArea { anchors.fill: parent; onClicked: test.hits++ }
    Menu {
        id: menu
        x: 40
        y: 40
        MenuItem { id: item; text: "Archive"; onTriggered: test.chosen++ }
    }

    StepDriver {
        id: driver
        steps: [
            { what: "the menu opens", then: () => menu.open() },
            { what: "it is open", until: () => menu.opened, then: () => {
                  const at = place()
                  events.mouseDoubleClickSequence(test, at.x, at.y, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a double click runs the item once", until: () => !menu.visible, then: () => {
                  check(test.chosen === 1, "the item ran once, got " + test.chosen)
                  check(test.hits === 0, "what is under the menu got no click, got " + test.hits)
                  menu.open()
              } },
            { what: "the menu opens again", until: () => menu.opened, then: () => {
                  const at = place()
                  events.mouseClick(test, at.x, at.y, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "and a click runs the item", until: () => !menu.visible, then: () => check(test.chosen === 2, "the item ran again, got " + test.chosen) },
        ]
    }
}
