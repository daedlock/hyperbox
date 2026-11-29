import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Hold and drag on the checkboxes (HB-166) on the demo engine,
// with mouse events through the window: a drag from an unchecked box checks the rows it passes,
// a drag back gives rows back, a drag from a checked box unchecks, a drag on the rest of the row
// checks nothing, and the list scrolls when the pointer holds at its bottom edge.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real topBefore: 0
    readonly property var view: shell.listPane.listView
    TestEvent { id: input }
    QtObject { id: fakeWindow; signal closing(var event); function close() {} }
    Component.onCompleted: shell.compose.window = fakeWindow
    // Short, so the 16 demo rows do not fit and the list can scroll.
    AppShell {
        id: shell
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        height: 420
    }

    function find(item, predicate) {
        if (!item || !item.visible) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const result = find(child, predicate)
            if (result) return result
        }
        return null
    }
    function row(index) {
        return find(view, c => c.model?.threadId === shell.threads.threadId(index) && c.subject !== undefined)
    }
    function check(ok, detail) { if (!ok) console.error("FAIL: " + detail) }
    function checkedRows() {
        const ids = JSON.parse(shell.threads.selectionJson).ids
        return ids.map(id => shell.threads.rowOf(id)).sort((a, b) => a - b).join(",")
    }
    // A point in the view: on the row's checkbox, or in the middle of the row.
    function onBox(index) { const r = row(index); return r.mapToItem(view, r.leftInset + 10 + 7, r.height / 2) }
    function onBody(index) { const r = row(index); return r.mapToItem(view, r.width / 2, r.height / 2) }
    function press(p) {
        input.mouseMove(view, p.x, p.y, -1, Qt.NoButton, Qt.NoModifier)
        input.mousePress(view, p.x, p.y, Qt.LeftButton, Qt.NoModifier, -1)
    }
    // In 4 px steps, as a hand moves.
    function drag(from, to) {
        const n = Math.max(1, Math.ceil(Math.abs(to.y - from.y) / 4))
        for (let i = 1; i <= n; ++i)
            input.mouseMove(view, from.x, from.y + (to.y - from.y) * i / n, -1, Qt.LeftButton, Qt.NoModifier)
    }
    function release(p) { input.mouseRelease(view, p.x, p.y, Qt.LeftButton, Qt.NoModifier, -1) }

    StepDriver {
        id: driver
        interval: 40
        timeout: 3000
        steps: [
            { what: "list ready", until: () => view.count > 12 && shell.currentThread >= 0,
              then: () => {
                  const a = onBox(1), b = onBox(4), c = onBox(2)
                  press(a)
                  check(!!find(row(1), c => c.objectName === "rowCheckbox"), "the hovered row shows its checkbox")
                  drag(a, b)
                  check(checkedRows() === "1,2,3,4", "the drag checks rows 1 to 4: " + checkedRows())
                  drag(b, c)
                  check(checkedRows() === "1,2", "a drag back gives rows 3 and 4 back: " + checkedRows())
                  drag(c, a)
                  release(a)
              } },
            { what: "a release on the first box does not toggle it", until: () => shell.threads.checkedCount === 1,
              then: () => {
                  check(checkedRows() === "1", "row 1 stays checked: " + checkedRows())
                  const a = onBox(1), b = onBox(0)
                  press(a)
                  drag(a, b)
                  release(b)
              } },
            { what: "a drag from a checked box unchecks", until: () => shell.threads.checkedCount === 0,
              then: () => {
                  const a = onBody(5), b = onBody(8)
                  press(a)
                  drag(a, b)
                  release(b)
              } },
            { what: "a drag on the row body checks nothing", until: () => true,
              then: () => {
                  check(shell.threads.checkedCount === 0, "no row is checked: " + checkedRows())
                  const a = onBox(3)
                  press(a)
                  release(a)
              } },
            { what: "a click on a box still toggles", until: () => shell.threads.checkedCount === 1,
              then: () => {
                  check(checkedRows() === "3", "row 3 is checked: " + checkedRows())
                  const r = row(6)
                  const a = r.mapToItem(view, r.leftInset + 2, r.height / 2)
                  input.mouseClick(view, a.x, a.y, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click in the checkbox area beside the box toggles", until: () => shell.threads.checkedCount === 2,
              then: () => {
                  check(checkedRows() === "3,6", "rows 3 and 6 are checked: " + checkedRows())
                  shell.threads.clearChecked()
                  topBefore = view.contentY
                  const a = onBox(0), b = Qt.point(a.x, view.height - 4)
                  press(a)
                  drag(a, b)
              } },
            { what: "holding at the bottom edge scrolls", until: () => view.contentY > topBefore + 200,
              then: () => {
                  const n = shell.threads.checkedCount
                  const last = view.indexAt(view.width / 2, view.contentY + view.height - 4)
                  check(n > 8 && checkedRows().startsWith("0,1,2"), "the rows from the start to the pointer: " + n)
                  check(last < 0 || n >= last, "the rows under the pointer are checked: " + n + " of " + last)
                  release(Qt.point(onBox(0).x, view.height - 4))
              } },
            { what: "the scroll stops at release", until: () => true,
              then: () => {
                  test.topBefore = view.contentY
              } },
            { what: "still stopped", until: () => driver.waited >= 200,
              then: () => check(view.contentY === topBefore, "the list did not scroll after the release") },
            // The checked rows keep the action bar open past the end of the test.
            { what: "clear the checks", then: () => shell.threads.clearChecked() },
            { what: "the action bar is gone", until: () => !shell.actionBar.visible }
        ]
    }
}
