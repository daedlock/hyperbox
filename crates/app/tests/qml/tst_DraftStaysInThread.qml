import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A thread shows the draft of a reply to an earlier message, in the
// whole shell on the demo mail: a collapsed message does not show its draft, so it opens. When the
// person collapsed the message and comes back from another thread, and after a restart (a new shell,
// which knows of no thread what was open). Within a visit a message that the person collapses stays so.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property int timeout: 60000
    width: 1280
    height: 800
    readonly property var shell: loader.item
    readonly property var compose: shell?.compose ?? null
    readonly property var stack: shell?.messageStack ?? null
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
    function choose(row) { shell.listPane.listView.currentIndex = row }
    // The thread shows with its pages made: a shell that goes before that prints an error.
    function shows() { return !!shell?.thread && shell.threadShown === shell.currentThread && stack.newestCard?.pageReady === true }
    function opened() { return shows() && shell.thread.subject === test.subject }
    function other() { return shows() && shell.thread.subject !== test.subject }
    // The draft line is in the open card of its message.
    function draftShows() {
        const card = stack.cardOf(test.message)
        return !!card && !card.collapsed && card.reply === stack.draftLine && stack.draftLine.visible && stack.draftLine.text.startsWith("An earlier answer")
    }

    Loader { id: loader; anchors.fill: parent; sourceComponent: AppShell {} }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the list", until: () => shell?.mailKeys && rowOf(test.subject) >= 0, then: () => choose(rowOf(test.subject)) },
            { what: "a thread of four", until: () => opened() && shell.messages.length === 4, then: () => {
                  test.message = shell.messages[2].id
                  check(stack.cardOf(test.message)?.collapsed === true, "the message before the last one starts collapsed")
                  compose.answer("reply", test.message)
              } },
            { what: "a reply to it", until: () => compose.replying && compose.replyEditor.editor.activeFocus, then: () => {
                  test.type("An earlier answer.")
                  compose.closeReply()
              } },
            { what: "its draft", until: () => test.drafts.length === 1 && draftShows(), then: () => stack.collapseClicked(test.message) },
            { what: "the person collapses the message", until: () => stack.cardOf(test.message)?.collapsed === true, then: () => choose(rowOf(test.subject) + 1) },
            { what: "another thread", until: () => other(), then: () => choose(rowOf(test.subject)) },
            { what: "the message shows its draft again", until: () => opened() && draftShows(), then: () => choose(rowOf(test.subject) + 1) },
            { what: "another thread again", until: () => other(), then: () => loader.active = false },
            { what: "a restart", until: () => test.shell === null, then: () => loader.active = true },
            { what: "the list again", until: () => shell?.mailKeys && rowOf(test.subject) >= 0 && shows(), then: () => choose(rowOf(test.subject)) },
            { what: "it shows its draft after a restart", until: () => opened() && draftShows(), then: () => compose.discardLine() },
            { what: "no draft is left", until: () => test.drafts.length === 0, then: () => compose.toast.close() }
        ]
    }
}
