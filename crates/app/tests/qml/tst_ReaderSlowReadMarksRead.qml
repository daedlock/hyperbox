import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. An unread thread whose content shows later than the read delay
// (600 ms) is still marked read, 600 ms after its content shows. The test holds the shell's reader
// off the thread for 900 ms, as a slow read does, then lets it show.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 1280
    height: 800
    property real unreadThread: -1
    property real shownAt: 0

    TestEvent { id: input }
    AppShell { id: shell; anchors.fill: parent }
    // The moment the content shows: a step runs only once the layout settles, and the newest card's
    // open motion keeps it busy for a while.
    Connections {
        target: shell
        function onThreadShownChanged() {
            if (shell.threadShown === test.unreadThread && test.shownAt === 0) test.shownAt = Date.now()
        }
    }

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    // The shell's own reader (AppFrame puts the shell's objects in its content).
    function reader(item = shell) {
        if (!item) return null
        if (item.prefetch !== undefined && item.htmlRevision !== undefined) return item
        const list = item.data
        for (let i = 0; i < (list?.length ?? 0); i++) {
            const o = list[i]
            const found = reader(o)
            if (found) return found
        }
        return null
    }
    function row(subject) {
        for (let i = 0; i < shell.threads.threadCount; i++)
            if (shell.threads.data(shell.threads.index(i, 0), 0x0100 + 2) === subject) return i
        return -1
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the newest thread opens", until: () => shell.thread !== null && shell.threads.unreadCount === 1, then: () => {
                check(reader() !== null, "the shell's reader")
                const i = row("Re: March invoice")
                test.unreadThread = shell.threads.threadId(i)
                const item = shell.listPane.listView.itemAtIndex(i)
                input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                // The read has not answered yet: the reader shows nothing.
                reader().open(-1)
            }},
            { what: "the read delay passes while the thread loads", until: () => driver.waited > 900, then: () => {
                check(shell.currentThread === test.unreadThread && shell.thread === null, "the thread is current, its content is not shown")
                check(shell.threads.unreadCount === 1, "nothing is marked read before the content shows")
                reader().open(test.unreadThread)
            }},
            { what: "the content shows", until: () => shell.thread !== null && test.shownAt > 0 },
            { what: "the thread is marked read after the read delay", until: () => shell.threads.unreadCount === 0, then: () => {
                check(Date.now() - test.shownAt >= 550, "marked read 600 ms after its content shows, got " + (Date.now() - test.shownAt) + " ms")
            }},
        ]
    }
}
