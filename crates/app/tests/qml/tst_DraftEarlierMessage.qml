import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A saved reply to a message that is not the last of its thread, in
// the whole shell on the demo mail. After a restart (a new shell, which knows of no thread what was
// open) Enter in Drafts opens it with its message open, the box under it and the caret in the text.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property int timeout: 60000
    width: 1280
    height: 800
    readonly property var shell: loader.item
    readonly property var compose: shell?.compose ?? null
    readonly property var stack: shell?.messageStack ?? null
    readonly property var list: shell?.listPane.listView ?? null
    readonly property var drafts: JSON.parse(Composer.draftsJson || "[]")
    readonly property string subject: "Contract draft v3"
    property real message: -1
    TestEvent { id: events }

    function check(ok, what) { if (!ok) driver.fail(what) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function rowOf(subject) {
        for (let i = 0; i < shell.threads.threadCount; i++)
            if (shell.threads.data(shell.threads.index(i, 0), 0x0100 + 2) === subject) return i
        return -1
    }
    // The thread shows with its pages made: a shell that goes before that prints an error.
    function shows() { return !!shell?.thread && shell.threadShown === shell.currentThread && stack.newestCard?.pageReady === true }
    // The box is in the open card of its message, on the screen, with the caret in the text.
    function replyShows() {
        if (!compose?.replying || compose.replyState.message !== test.message) return false
        const editor = compose.replyEditor.editor
        const card = stack.cardOf(test.message)
        if (!card || card.collapsed || !editor.visible || !editor.activeFocus || !editor.text.includes("An earlier answer.")) return false
        const y = editor.mapToItem(shell.readerPane.flickable, 0, editor.cursorRectangle.y).y
        return y >= 0 && y < shell.readerPane.flickable.height
    }

    Loader { id: loader; anchors.fill: parent; sourceComponent: AppShell {} }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the list", until: () => shell?.mailKeys && rowOf(test.subject) >= 0, then: () => list.currentIndex = rowOf(test.subject) },
            { what: "a thread of four", until: () => shows() && shell.thread.subject === test.subject && shell.messages.length === 4, then: () => {
                  test.message = shell.messages[2].id
                  check(stack.cardOf(test.message)?.collapsed === true, "the message before the last one starts collapsed")
                  compose.answer("reply", test.message)
              } },
            { what: "a reply to it", until: () => compose.replying && compose.replyEditor.editor.activeFocus, then: () => {
                  test.type("An earlier answer.")
                  compose.closeReply()
              } },
            { what: "it is a draft", until: () => test.drafts.length === 1 && !compose.replying, then: () => list.currentIndex = rowOf(test.subject) + 1 },
            { what: "another thread", until: () => shows() && shell.thread.subject !== test.subject, then: () => loader.active = false },
            { what: "a restart", until: () => test.shell === null, then: () => loader.active = true },
            { what: "the list again", until: () => shell?.mailKeys && rowOf(test.subject) >= 0 && shows(), then: () => shell.go(-1, "drafts", "") },
            { what: "Drafts", until: () => shell.draftsView && list.count === 1, then: () => {
                  list.currentIndex = 0
                  list.forceActiveFocus()
                  events.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
              } },
            { what: "the reply opens under its message", until: () => test.replyShows(), then: () => {
                  check(!compose.sheet.visible, "in its thread")
                  compose.discardReply()
              } },
            { what: "no draft is left", until: () => test.drafts.length === 0 && !compose.replying, then: () => compose.toast.close() }
        ]
    }
}
