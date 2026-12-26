import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Delete in Drafts discards the draft and never the thread it
// answers: with the Delete key and the reader toolbar's button after Esc closed the reply, and
// with the key on the highlighted row. The toast's Undo brings the draft back. With no draft left
// in the thread, Delete does nothing.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 1280
    height: 800

    readonly property var compose: shell.compose
    readonly property var toast: compose.toast
    readonly property var reply: compose.replyEditor
    readonly property var drafts: JSON.parse(Composer.draftsJson || "[]")
    readonly property var actions: shell.readerActions
    readonly property var draft: drafts.find(d => d.thread === test.thread) ?? null
    property real thread: -1
    property int messages: 0

    TestEvent { id: events }
    QtObject { id: fakeWindow; signal closing(var event); function close() {} }
    Component.onCompleted: compose.window = fakeWindow
    AppShell { id: shell; anchors.fill: parent }

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function key(k) { events.keyClick(k, Qt.NoModifier, -1) }
    function click(item) { events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function find(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    // The row of the draft, or -1.
    function row() {
        for (let i = 0; draft && i < list.model.count; i++) if (list.model.get(i).draftId === String(draft.id)) return i
        return -1
    }
    readonly property var list: shell.listPane
    function threadStays(how) {
        check(shell.currentThread === test.thread && shell.thread !== null, how + ": the thread stays open")
        check(shell.allMessages.filter(m => !m.draft).length === test.messages, how + ": its messages stay")
    }
    // The discard, then Undo from the toast; the draft opens again and Esc closes it to its line.
    function discarded(how) {
        return [
            { what: how + " discards the draft", until: () => test.draft === null && toast.opened && toast.message === "Draft discarded",
              then: () => {
                  threadStays(how)
                  check(!compose.replying && compose.replyLine === null, how + ": no draft is left in the thread")
                  toast.actionClicked()
              } },
            { what: "Undo brings the draft back after " + how, until: () => test.draft !== null && compose.replying && reply.editor.content().text === "My answer",
              then: () => {
                  if (toast.opened) toast.close()
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Escape)
              } },
            { what: "Esc closes it again after " + how, until: () => !compose.replying && compose.replyLine !== null && !toast.visible && !compose.inlineEditing && shell.readerPane.toolbar.deleteAvailable },
        ]
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the first thread opens", until: () => shell.thread !== null && shell.messages.length > 0,
              then: () => {
                  test.thread = shell.currentThread
                  test.messages = shell.allMessages.length
                  compose.reply(false)
              } },
            { what: "the reply opens", until: () => compose.replying && reply.editor.activeFocus, then: () => type("My answer") },
            { what: "the reply is saved", until: () => test.draft !== null, then: () => key(Qt.Key_Escape) },
            { what: "it closes", until: () => !compose.replying, then: () => shell.go(-1, "drafts", "") },
            { what: "Drafts lists it", until: () => shell.draftsView && row() >= 0 && list.listView.itemAtIndex(row()),
              then: () => click(list.listView.itemAtIndex(row())) },
            { what: "a click opens the draft in its thread", until: () => compose.replying && shell.currentThread === test.thread && shell.thread !== null && reply.editor.activeFocus,
              then: () => key(Qt.Key_Escape) },
            { what: "Esc closes the reply", until: () => !compose.replying && compose.replyLine !== null, then: () => key(Qt.Key_Delete) },
            ...discarded("the Delete key"),
            { what: "the toolbar's Delete", then: () => shell.readerPane.toolbar.deleteClicked() },
            ...discarded("the toolbar"),
            { what: "the list takes the focus", then: () => {
                list.currentIndex = row()
                list.listView.forceActiveFocus()
                key(Qt.Key_Delete)
            } },
            { what: "Delete on the row discards its draft", until: () => test.draft === null && toast.opened, then: () => {
                threadStays("Delete on the row")
                check(!shell.readerPane.toolbar.deleteAvailable, "no Delete button in a thread with no draft")
                shell.readerPane.toolbar.deleteClicked()
                toast.close()
            } },
            { what: "the open thread's menu", until: () => !toast.visible, then: () => actions.showOpen(test.thread, shell.readerPane.toolbar.moreButton) },
            { what: "it has no Delete", until: () => actions.menu.opened, then: () => {
                for (let i = 0; i < actions.menu.count; i++)
                    check(!["delete", "discardDraft"].includes(actions.menu.itemAt(i).entry?.id), "no Delete for the thread in Drafts")
                actions.dismiss()
            } },
            { what: "the Inbox", until: () => !actions.menu.visible, then: () => shell.go(-1, "inbox", "") },
            { what: "it still has the thread", until: () => shell.threads.rowOf(test.thread) >= 0, then: () => list.currentIndex = shell.threads.rowOf(test.thread) },
            { what: "with its messages", until: () => shell.thread !== null && shell.currentThread === test.thread, then: () => threadStays("in the Inbox") },
        ]
    }
}
