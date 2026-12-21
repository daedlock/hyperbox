// serial
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Swipe actions on the thread rows (RowSwipe), through Qt's
// platform input path (WheelInput): a short swipe to the left opens Delete and Archive and a click
// on Archive archives, on Delete deletes; a full swipe archives; a flick only opens; a full swipe to the right
// toggles read; a vertical scroll closes open actions and the list still scrolls.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, test) {
        for (const c of item.children) {
            if (test(c)) return c
            const found = find(c, test)
            if (found) return found
        }
        return null
    }

    property real clock: 1000
    readonly property var list: shell.listPane.listView
    readonly property var swipe: find(shell.listPane, c => c.objectName === "rowSwipe")
    readonly property int count: shell.threads.threadCount

    function rowItem(i) { return list.itemAtIndex(i) }
    function threadAt(i) { return shell.threads.threadId(i) }
    // A touchpad swipe over row `i`: ScrollBegin, `n` updates of `dx` finger px each `dt` ms
    // apart, then ScrollEnd (unless `lift` is false).
    function swipeRow(i, dx, n, dt, lift = true) {
        const r = rowItem(i)
        const p = r.mapToItem(null, r.width / 2, r.height / 2)
        WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, clock)
        for (let k = 0; k < n; k++) {
            clock += dt
            WheelInput.sendAt(p.x, p.y, dx, 0, 12 * dx, 0, Qt.ScrollUpdate, true, 0, clock)
        }
        if (lift) WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, clock)
        clock += 1000
        return p
    }

    property real thread: -1
    property int before: 0
    property bool wasUnread: false

    Item {
        width: 1280
        height: 520
        AppShell { id: shell; anchors.fill: parent }
        TestEvent { id: input }
    }

    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { what: "the list shows its rows", until: () => test.list.count > 6 && test.swipe !== null && test.list.contentHeight > test.list.height + 100,
              then: () => {
                  Theme.motionScale = 0 // settles land at once: the places are exact
                  test.thread = test.threadAt(3)
                  test.before = test.count
                  // 4 × 10 finger px = 100 content px: past half the actions' width.
                  test.swipeRow(3, -10, 4, 16)
                  check(test.swipe.open && test.swipe.offset === -2 * Theme.rowActionWidth
                        && test.rowItem(3).background.x === test.swipe.backgroundX - 2 * Theme.rowActionWidth,
                        "a short swipe to the left opens Delete and Archive: offset " + test.swipe.offset)
                  check(test.rowItem(3).lifted, "the row aside draws its fill")
                  check(test.count === test.before, "opening runs no action")
                  // Archive is the cell at the row's right edge.
                  const r = test.rowItem(3)
                  const p = r.mapToItem(null, test.swipe.backgroundX + r.background.width - Theme.rowActionWidth / 2, r.height / 2)
                  WheelInput.click(p.x, p.y, Qt.LeftButton)
              } },
            { what: "a click on Archive archives the thread", until: () => shell.threads.rowOf(test.thread) < 0,
              then: () => {
                  check(test.count === test.before - 1, "one thread left the list")
                  check(test.swipe.row === null, "no row stays aside")
                  test.thread = test.threadAt(3)
                  test.before = test.count
                  // Two quick updates: a flick of 2 × 10 finger px opens; it never archives.
                  test.swipeRow(3, -10, 2, 8)
                  check(test.swipe.open && test.count === test.before, "a short flick only opens the actions")
                  const o = test.list.mapToItem(null, test.list.width / 2, test.list.height / 2)
                  WheelInput.movePointer(o.x, o.y)
                  WheelInput.sendAt(o.x, o.y, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, test.clock)
                  WheelInput.sendAt(o.x, o.y, 0, -4, 0, -48, Qt.ScrollUpdate, true, 0, test.clock + 10)
                  WheelInput.sendAt(o.x, o.y, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, test.clock + 10)
                  test.clock += 1000
                  check(test.swipe.row === null && test.list.contentY > 0, "a vertical scroll closes the actions and scrolls the list")
                  test.list.contentY = test.list.originY - test.list.topMargin
                  // A long swipe: past gesture.commit of the row width.
                  const steps = Math.ceil(Theme.gesture.commit * test.list.width / 25) + 1
                  test.swipeRow(3, -10, steps, 16, false)
                  check(test.swipe.past, "past the threshold, Archive takes the whole revealed width")
                  const r = test.rowItem(3)
                  const p = r.mapToItem(null, test.list.width / 2, r.height / 2)
                  WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, test.clock)
                  test.clock += 1000
              } },
            { what: "a full swipe to the left archives the thread", until: () => shell.threads.rowOf(test.thread) < 0,
              then: () => {
                  check(test.count === test.before - 1, "one thread left the list")
              } },
            { what: "the archive toast offers Undo", until: () => shell.toast.visible && shell.toast.action === qsTr("Undo"),
              then: () => input.keyClick(Qt.Key_Z, Qt.NoModifier, -1) },
            { what: "Z undoes the archive: the thread is back and open", until: () => shell.threads.rowOf(test.thread) >= 0,
              then: () => {
                  check(shell.currentThread === test.thread, "the thread is open again")
                  test.thread = test.threadAt(4)
                  test.wasUnread = test.rowItem(4).unread
                  const steps = Math.ceil(Theme.gesture.commit * test.list.width / 25) + 1
                  test.swipeRow(4, 10, steps, 16)
                  check(test.swipe.offset === 0 && !test.rowItem(4).lifted, "the row springs back after Mark read or unread")
              } },
            { what: "a full swipe to the right toggles read", until: () => test.rowItem(4).unread !== test.wasUnread,
              then: () => {
                  check(shell.threads.rowOf(test.thread) === 4, "the thread stays in its place")
                  check(test.swipe.row === null, "no row stays aside")
                  // Delete is the cell beside Archive, on the first row too.
                  test.thread = test.threadAt(0)
                  test.before = test.count
                  test.swipeRow(0, -10, 4, 16)
                  const r = test.rowItem(0)
                  const p = r.mapToItem(null, test.swipe.backgroundX + r.background.width - 1.5 * Theme.rowActionWidth, r.height / 2)
                  WheelInput.click(p.x, p.y, Qt.LeftButton)
              } },
            { what: "a click on Delete deletes the thread", until: () => shell.threads.rowOf(test.thread) < 0,
              then: () => {
                  check(test.count === test.before - 1, "one thread left the list")
                  check(test.swipe.row === null, "no row stays aside")
                  Theme.motionScale = 1
              } },
        ]
    }
}
