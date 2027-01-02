import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A key pressed right after the calendar opens works, also while its
// page is still being made: N opens a new event, and M shows the month.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var main: null
    property var shell: null
    property var loader: null
    readonly property var calendar: loader?.item ?? null

    Component { id: windowComponent; Main {} }
    Component.onCompleted: main = windowComponent.createObject(test)
    TestEvent { id: events }
    function find(item, predicate) {
        if (!item) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const found = find(child, predicate)
            if (found) return found
        }
        return null
    }
    // The mail, and no calendar page: as just after the start.
    function startAgain() {
        main.requestWorkspace(false)
        main.calendarVisited = false
    }
    function openAndPress(letter) {
        main.requestWorkspace(true)
        if (!main.calendarPending) return driver.fail("the calendar page was there before the key")
        events.keyClickChar(letter, Qt.NoModifier, -1)
    }
    readonly property var atStart: () => !main.displayingCalendar && !calendar && shell.mailKeys

    StepDriver {
        id: driver
        windows: test.main ? [test.main] : []
        timeout: 8000
        steps: [
            { what: "the inbox shows", until: () => {
                  main.width = 1440
                  main.height = 900
                  test.shell = find(main.contentItem, item => item.item?.listPane)?.item ?? null
                  test.loader = find(main.contentItem, item => item.objectName === "calendarLoader")
                  return !!shell && shell.threads.threadCount > 3 && shell.currentThread >= 0
              },
              then: () => {
                  Theme.motionScale = 0
                  shell.listPane.listView.forceActiveFocus()
                  startAgain()
              } },
            { what: "no calendar page yet", until: () => test.atStart(), then: () => test.openAndPress("m") },
            { what: "the calendar shows", until: () => main.displayingCalendar && calendar.calendarKeys, then: () => {
                  if (calendar.viewMode !== "month") console.error("FAIL: M was lost, the calendar shows the " + calendar.viewMode)
                  startAgain()
              } },
            { what: "no calendar page, for N", until: () => test.atStart(), then: () => test.openAndPress("n") },
            { what: "N opens a new event", until: () => main.displayingCalendar && calendar?.creating }
        ]
    }
}
