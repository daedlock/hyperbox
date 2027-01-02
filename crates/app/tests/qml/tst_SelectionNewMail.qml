// env: HYPERBOX_DEMO_COPIES=8
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Threads are checked in a list that is longer than its loaded rows,
// and mail comes in: every thread stays checked, the new one is not, and the action changes
// exactly the checked ones. `device` changes the mail as another device does: the list on screen
// learns of it from the store.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy
    readonly property int timeout: 40000
    readonly property var shell: workspace.shell
    readonly property var threads: shell.threads
    readonly property var view: shell.listPane.listView
    property var later: []
    property var chosen: []
    property var order: []
    property real gone: -1

    function check(ok, what) { if (!ok) driver.fail(what) }
    function key(code, modifiers = Qt.NoModifier) { events.keyClick(code, modifiers, -1) }
    function rows(model, n) { return Array.from({ length: n }, (_, i) => model.threadId(i)) }
    function selected() { return JSON.parse(threads.selectionJson).ids.slice().sort((a, b) => a - b) }
    function stays(what) {
        check(JSON.stringify(selected()) === JSON.stringify(chosen), what + ": " + selected().length + " of " + chosen.length + " are checked")
        check(threads.checkedCount === chosen.length, what + ": the number is " + threads.checkedCount)
        check(chosen.every(id => threads.isChecked(id) && threads.rowOf(id) >= 0), what + ": each checked thread has its row")
        check(shell.actionBar.contentItem.Accessible.name === chosen.length + " selected", what + ": the bar says " + shell.actionBar.contentItem.Accessible.name)
    }
    function comes(at) { return threads.rowOf(later[at]) >= 0 }

    TestEvent { id: events }
    RailedShell { id: workspace; anchors.fill: parent }
    ThreadListModel { id: device }

    StepDriver {
        id: driver
        timeout: 9000
        steps: [
            { what: "a page of a longer list", until: () => test.Window.active && view.count === 50 && device.threadCount > 100 && device.threadCount === threads.threadCount,
              then: () => {
                  later = rows(device, 5)
                  device.archiveThreads(JSON.stringify(later))
              } },
            { what: "five threads are not in the Inbox", until: () => view.count === 50 && later.every(id => threads.rowOf(id) < 0), then: () => {
                view.forceActiveFocus()
                key(Qt.Key_A, Qt.ControlModifier)
                chosen = selected()
                check(chosen.length === 50, "Ctrl A checks the page: " + chosen.length)
                MailService.unarchiveThread(later[0])
            } },
            { what: "one comes", until: () => comes(0), then: () => {
                stays("one new thread")
                check(!threads.isChecked(later[0]), "the new thread is not checked")
                MailService.unarchiveThread(later[1])
            } },
            { what: "one more comes", until: () => comes(1), then: () => {
                stays("two new threads")
                MailService.unarchiveThread(later[2])
                MailService.unarchiveThread(later[3])
            } },
            { what: "two come together", until: () => comes(2) && comes(3), then: () => {
                stays("four new threads")
                check(later.every(id => !threads.isChecked(id)), "no new thread is checked")
                gone = chosen[7]
                device.archive(gone)
            } },
            { what: "a checked thread leaves on another device", until: () => threads.rowOf(gone) < 0, then: () => {
                chosen = chosen.filter(id => id !== gone)
                stays("one thread left")
                order = rows(threads, view.count)
                // The mailbox on screen again: the list starts from its first page.
                threads.setView(-1, "inbox", 0)
                MailService.unarchiveThread(later[4])
            } },
            { what: "the list loads again", until: () => comes(4), then: () => {
                stays("the list loaded again")
                threads.loadMore()
            } },
            { what: "older threads load", until: () => view.count >= 100, then: () => {
                stays("the next page")
                // No thread is missing between the checked ones and the older ones.
                const known = new Set(order)
                check(order.every(id => threads.rowOf(id) >= 0), "every row stays")
                check(rows(threads, order.length + 1).every(id => known.has(id) || id === later[4]), "no gap in the list")
                threads.clearChecked()
                threads.toggleChecked(view.count - 1)
                threads.toggleChecked(view.count - 40)
                chosen = selected()
                device.archiveThreads(JSON.stringify(later))
            } },
            { what: "the mail goes away again", until: () => later.every(id => threads.rowOf(id) < 0), then: () => {
                stays("single rows, less mail")
                for (const id of later) MailService.unarchiveThread(id)
            } },
            { what: "and comes back", until: () => later.every((_, i) => comes(i)), then: () => {
                stays("single rows, new mail")
                threads.setDisplay("none", "people")
            } },
            { what: "a list with a filter", until: () => view.count >= 50 && threads.checkedCount === 0 && !threads.folderLoading, then: () => {
                later = [threads.threadId(0), threads.threadId(1)]
                device.archiveThreads(JSON.stringify(later))
            } },
            { what: "two threads go from it", until: () => later.every(id => threads.rowOf(id) < 0), then: () => {
                view.forceActiveFocus()
                key(Qt.Key_A, Qt.ControlModifier)
                chosen = selected()
                for (const id of later) MailService.unarchiveThread(id)
            } },
            { what: "they come to the filtered list", until: () => comes(0) && comes(1), then: () => {
                stays("a filter")
                check(later.every(id => !threads.isChecked(id)), "no new thread is checked with a filter")
                view.forceActiveFocus()
                key(Qt.Key_E)
            } },
            { what: "E archives the checked ones and no other", until: () => shell.toast.visible && chosen.every(id => threads.rowOf(id) < 0), then: () => {
                check(shell.toast.message === "Archived " + chosen.length + " threads", "the toast: " + shell.toast.message)
                check(later.every(id => threads.rowOf(id) >= 0), "the new threads stay")
                shell.toast.dismiss()
            } },
            { what: "the toast is gone", until: () => !shell.toast.visible }
        ]
    }
}
