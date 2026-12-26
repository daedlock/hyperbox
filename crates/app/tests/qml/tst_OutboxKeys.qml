import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A scheduled message that is taller than the window, with keys only.
// In full view Enter opens it, and the page has the focus: the arrows and Page Down scroll it and
// Esc goes back to the list. Beside the list, F6 goes to the message and away from it.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var scheduled: JSON.parse(Composer.outboxJson).filter(m => m.scheduled)
    readonly property var focused: shell.Window.activeFocusItem
    readonly property var reader: shell.outboxReader
    readonly property var list: shell.listPane.listView
    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    // F6 goes round: the message gets the focus within `presses`.
    function reaches(presses, modifiers) {
        for (let i = 0; i < presses; i++) {
            key(Qt.Key_F6, modifiers)
            if (focused === reader.flickable) return true
        }
        return false
    }
    TestEvent { id: events }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 5000
        steps: [
            { what: "the inbox loads", until: () => shell.threads.threadCount > 3 && shell.mailKeys, then: () => {
                  Composer.send(91, JSON.stringify({
                      kind: "new", message: -1, account: shell.accounts[0].id, at: Math.floor(Date.now() / 1000) + 2 * 86400,
                      recipients: [{ name: "Lina Haddad", email: "lina@example.com", field: "to", invalid: false }],
                      subject: "The whole plan", text: Array.from({ length: 120 }, (_, i) => "Line " + (i + 1)).join("\n")
                  }))
              } },
            { what: "the message is scheduled", until: () => test.scheduled.length === 1, then: () => {
                  shell.goHere("scheduled")
                  shell.toggleFullView()
              } },
            { what: "Scheduled in full view", until: () => shell.scheduledView && shell.paged && list.count === 1 && shell.outboxMessage !== null, then: () => {
                  shell.showPage(1)
                  list.forceActiveFocus()
                  key(Qt.Key_Return)
              } },
            { what: "Enter opens the message", until: () => shell.page === 2 && reader.visible && reader.flickable.contentHeight > reader.flickable.height + 1000, then: () => {
                  check(focused === reader.flickable, "the page has the focus, got " + focused)
                  key(Qt.Key_PageDown)
              } },
            { what: "Page Down scrolls it", until: () => reader.flickable.contentY > 300, then: () => key(Qt.Key_Escape) },
            { what: "Esc goes back to the list", until: () => shell.page === 1 && list.activeFocus, then: () => shell.toggleFullView() },
            { what: "beside the list", until: () => !shell.paged && shell.listPane.visible, then: () => shell.openReader(false) },
            { what: "the message beside the list", until: () => reader.visible, then: () => {
                  list.forceActiveFocus()
                  check(reaches(3), "F6 goes to the message, got " + focused)
                  key(Qt.Key_F6)
                  check(focused !== reader.flickable, "the next F6 leaves it")
                  check(reaches(1, Qt.ShiftModifier), "Shift F6 goes back to it, got " + focused)
                  check(test.scheduled.length === 1, "nothing was sent")
              } },
        ]
    }
}
