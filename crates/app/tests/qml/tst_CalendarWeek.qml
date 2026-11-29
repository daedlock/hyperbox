import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The card is a window overlay. Verify focus across its lifetime using real key events.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var selectedBlock
    property var card

    TestEvent { id: input }
    CalendarWeekPage { id: week; anchors.fill: parent }
    function find(item, predicate) {
        if (!item) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const match = find(child, predicate)
            if (match) return match
        }
        return null
    }
    // The old limit was for the whole test, not for each step.
    Timer { interval: 6000; running: true; onTriggered: if (driver.busy) driver.fail("calendar walkthrough stalled") }
    StepDriver {
        id: driver
        interval: 50
        timeout: 6000
        steps: [
            { what: "a click on Product sync",
              until: () => {
                  test.selectedBlock = test.find(week, i => i.occurrence?.title === "Product sync")
                  return !!test.selectedBlock
              },
              then: () => input.mouseClick(test.selectedBlock, 8, 8, Qt.LeftButton, Qt.NoModifier, -1) },
            { what: "the card opens, then Esc",
              until: () => {
                  test.card = test.find(week, i => i.item?.objectName === "eventDetailsCard")?.item
                  return test.card?.opened && test.card.event.title === "Product sync"
              },
              then: () => input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1) },
            { what: "Esc gives the focus back to the block", until: () => !test.card.visible && test.selectedBlock.activeFocus,
              then: () => input.keyClick(Qt.Key_Return, Qt.NoModifier, -1) },
            { what: "Enter opens the card again", until: () => test.card.opened && test.card.event.title === "Product sync",
              then: () => test.card.close() },
            { what: "the card closes", until: () => !test.card.visible,
              then: () => week.selectDate(week.addDays(week.rangeStart, 7)) },
            { what: "the next week shows cancelled and unanswered events",
              until: () => week.events.some(e => e.cancelled) && week.events.some(e => e.response === "unanswered") },
        ]
    }
}
