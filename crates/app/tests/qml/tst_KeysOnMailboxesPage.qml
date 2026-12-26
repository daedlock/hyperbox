import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The Mailboxes page of a narrow window hides the list and the
// thread: a key that acts on a thread does nothing there. The keys that need no thread work.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real opened: -1
    property int count: 0

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k) { events.keyClick(k, Qt.NoModifier, -1) }

    Item {
        id: frame
        width: 480
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { what: "a narrow window shows the list", until: () => shell.compact && shell.page === 1 && shell.threads.threadCount > 3 && shell.currentThread >= 0,
              then: () => shell.showPage(0) },
            { what: "the Mailboxes page is on show", until: () => shell.page === 0 && !shell.listPane.visible,
              then: () => {
                  test.opened = shell.currentThread
                  test.count = shell.threads.threadCount
                  for (const k of [Qt.Key_J, Qt.Key_E, Qt.Key_NumberSign, Qt.Key_S, Qt.Key_X, Qt.Key_R]) key(k)
              } },
            { what: "a key would have run by now", until: () => driver.waited > 600,
              then: () => {
                  check(shell.page === 0, "the Mailboxes page stays")
                  check(shell.threads.threadCount === test.count, `no thread leaves the hidden list: ${test.count} -> ${shell.threads.threadCount}`)
                  check(shell.currentThread === test.opened, "the hidden cursor stays")
                  check(!shell.selecting, "nothing is selected")
                  check(!shell.compose.replying, "no reply opens")
                  key(Qt.Key_G)
                  key(Qt.Key_T)
              } },
            { what: "the jumps still work there", until: () => shell.mailbox === "sent" }
        ]
    }
}
