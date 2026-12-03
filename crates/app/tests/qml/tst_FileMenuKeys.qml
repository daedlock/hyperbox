import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. While a file's menu is open, E and # do not archive or delete
// the thread under it; after the menu closes, E archives again.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 1280
    height: 800
    property real opened: -1
    property int threads: 0

    TestEvent { id: input }
    QtObject { id: fakeWindow; signal closing(var event); function close() {} }
    Component.onCompleted: shell.compose.window = fakeWindow
    AppShell { id: shell; anchors.fill: parent }

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        return null
    }
    function tile() { return find(shell.messageStack, c => c.toString().startsWith("AttachmentTile")) }
    function key(k) { input.keyClick(k, Qt.NoModifier, -1) }
    function unchanged() {
        return shell.currentThread === test.opened && shell.threads.threadCount === test.threads
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the first thread opens with its file", until: () => shell.thread?.subject === "Flight change for Friday" && tile()?.width > 0,
              then: () => {
                  test.opened = shell.currentThread
                  test.threads = shell.threads.threadCount
                  input.mouseClick(tile(), 80, 50, Qt.RightButton, Qt.NoModifier, -1)
              } },
            { what: "a right click opens the file's menu", until: () => shell.messageStack.fileMenu.opened,
              then: () => key(Qt.Key_E) },
            { what: "E waits", until: () => driver.waited > 300,
              then: () => {
                  check(unchanged(), "E with the file's menu open does not archive the thread")
                  input.keyClick(Qt.Key_NumberSign, Qt.ShiftModifier, -1)
              } },
            { what: "# waits", until: () => driver.waited > 300,
              then: () => {
                  check(unchanged(), "# with the file's menu open does not delete the thread")
                  check(shell.messageStack.fileMenu.visible, "the menu stays open")
                  key(Qt.Key_Escape)
              } },
            { what: "Escape closes the menu", until: () => !shell.messageStack.fileMenu.visible,
              then: () => key(Qt.Key_E) },
            { what: "E archives after the menu closed, with Undo in a toast",
              until: () => shell.currentThread !== test.opened && shell.toast.visible,
              then: () => shell.toast.close() },
        ]
    }
}
