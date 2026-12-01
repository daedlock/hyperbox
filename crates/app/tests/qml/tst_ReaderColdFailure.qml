import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A stale list row refers to a missing SQLite thread. Retry reads the same ID,
// and a delayed failure for the old row cannot replace the next selection.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real selected: 900000001
    property int failures: 0
    ThreadListModel { id: inbox }
    ThreadReader {
        id: reader
        onFailedThreadChanged: if (failedThread >= 0) test.failures++
    }
    ReaderLoadStatus {
        id: preview
        x: 40
        y: 40
        width: 600
        reader: reader
        thread: test.selected
        active: reader.shown !== thread
    }
    TestEvent { id: input }
    function button(item) {
        if (item.visible && item instanceof Button && item.text === "Try again") return item
        for (const child of item.children) {
            const found = button(child)
            if (found) return found
        }
        return null
    }
    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    Component.onCompleted: reader.open(selected)
    StepDriver {
        id: driver
        steps: [
            { what: "the missing thread fails with Try again",
              until: () => test.failures === 1 && preview.item instanceof Banner && test.button(preview)?.width > 0, then: () => {
                check(preview.item.text === "Could not load this thread: the mail database did not answer." && preview.item.tone === "danger",
                      "the cause, in danger (old-mail.md R8): " + preview.item.text)
                check(preview.item.Accessible.role === Accessible.StatusBar, "a polite status, not an alert")
                check(preview.seen, "a banner on screen counts as seen: the thread fades in when it loads")
                const retry = test.button(preview)
                input.mouseClick(retry, retry.width / 2, retry.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
            }},
            { what: "Try again reads the same thread",
              until: () => test.failures === 2 && reader.failedThread === test.selected && inbox.threadCount > 0, then: () => {
                reader.open(test.selected + 1)
                test.selected = inbox.threadId(0)
                reader.open(test.selected)
            }},
            { what: "the next selection opens",
              until: () => reader.shown === test.selected && reader.json.length > 0 && !preview.active && driver.waited > 350, then: () => {
                if (reader.failedThread !== -1 || test.failures !== 2)
                    console.error("FAIL: an old read altered the new selection")
            }}
        ]
    }
}
