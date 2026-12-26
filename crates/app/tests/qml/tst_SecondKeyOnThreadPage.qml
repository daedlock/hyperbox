import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. With one page at a time, threads are checked and one of them is open.
// E or Delete takes it away and the list comes back: a second press right after it leaves the other
// checked threads. A press after a moment acts on them. On the demo engine, with real keys.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property int timeout: 30000
    property var checked: []
    property real opened: -1
    readonly property var view: shell.listPane.listView
    readonly property var threads: shell.threads
    TestEvent { id: input }
    QtObject { id: fakeWindow; signal closing(var event); function close() {} }
    Component.onCompleted: shell.compose.window = fakeWindow
    AppShell { id: shell; width: 1400; height: 900 }

    function check(ok, detail) { if (!ok) console.error("FAIL: " + detail) }
    function key(value) { input.keyClick(value, Qt.NoModifier, -1) }
    function remaining() { return checked.filter(id => threads.rowOf(id) >= 0).length }

    function stepsOf(name, value, full) {
        return [
            { what: name + ": the list", then: () => {
                  shell.width = full ? 1400 : 420
                  shell.fullView = full
              } },
            { what: name + ": one page", until: () => shell.paged && shell.compact === !full && view.count > 8, then: () => shell.showPage(1) },
            { what: name + ": the list page", until: () => shell.page === 1,
              then: () => { for (const i of [1, 2, 3]) threads.toggleChecked(i) } },
            { what: name + ": three are checked", until: () => threads.checkedCount === 3,
              then: () => {
                  checked = JSON.parse(threads.selectionJson).ids
                  opened = checked[0]
                  view.currentIndex = threads.rowOf(opened)
                  shell.listPane.threadOpened(view.currentIndex, view.currentIndex)
              } },
            { what: name + ": one of them is open", until: () => shell.readerPaged && shell.thread !== null && shell.threadShown === opened,
              then: () => key(value) },
            { what: name + ": the list comes back", until: () => threads.rowOf(opened) < 0 && shell.page === 1, then: () => key(value) },
            { what: name + ": the second key had its time", until: () => driver.waited > 1000,
              then: () => {
                  check(remaining() === 2, name + ": the second key leaves the other checked threads: " + remaining() + " of 2")
                  if (remaining() === 2) key(value)
              } },
            { what: name + ": a key after a moment acts on the selection", until: () => remaining() === 0,
              then: () => { threads.clearChecked(); shell.toast.dismiss() } },
            { what: name + ": all is quiet", until: () => threads.checkedCount === 0 && !shell.toast.visible && shell.removal === null }
        ]
    }
    StepDriver {
        id: driver
        windows: [test.Window.window]
        timeout: 5000
        steps: test.stepsOf("compact, E", Qt.Key_E, false)
            .concat(test.stepsOf("full view, E", Qt.Key_E, true), test.stepsOf("compact, Delete", Qt.Key_Delete, false))
    }
}
