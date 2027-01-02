import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A thread with a draft reply on two of its messages, in the whole
// shell on the demo mail. The thread has one draft line, which shows one of them, so the server copy
// of the other one stays a card. The demo has no server drafts: the test asks for each draft whether
// the thread leaves out its server copy (`coversDraft`).
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property int timeout: 60000
    width: 1280
    height: 800
    readonly property var compose: shell.compose
    readonly property var drafts: JSON.parse(Composer.draftsJson || "[]")
    property string first: ""
    property string second: ""
    TestEvent { id: events }

    function check(ok, what) { if (!ok) driver.fail(what) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function covered(id) { return compose.coversDraft({ draft: true, draft_key: id }) }
    function saved(id) { return test.drafts.some(d => d.id === id) }

    AppShell { id: shell; anchors.fill: parent }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "a thread of three messages", until: () => shell.thread?.subject === "Flight change for Friday" && shell.messages.length === 3,
              then: () => compose.answer("reply", shell.messages[0].id) },
            { what: "a reply to the first message", until: () => compose.replying && compose.replyEditor.editor.activeFocus, then: () => {
                  test.type("To the first.")
                  test.first = compose.replyState.draftId
                  compose.closeReply()
              } },
            { what: "it is a draft", until: () => !compose.replying && saved(test.first), then: () => {
                  check(covered(test.first), "the line shows the draft, so its server copy is no card")
                  compose.answer("reply", shell.messages[2].id)
              } },
            { what: "a reply to the last message", until: () => compose.replying && compose.replyMessage === shell.messages[2].id && compose.replyEditor.editor.activeFocus, then: () => {
                  test.type("To the last.")
                  test.second = compose.replyState.draftId
                  check(covered(test.second), "the box holds its draft")
                  check(!covered(test.first), "while the box shows the second draft, the first one keeps its card")
                  compose.closeReply()
              } },
            { what: "two drafts", until: () => !compose.replying && saved(test.first) && saved(test.second), then: () => {
                  check(covered(test.second), "the line shows the draft that closed last")
                  check(!covered(test.first), "the other draft keeps its card")
                  compose.discardLine()
              } },
            { what: "the second draft is discarded", until: () => !saved(test.second), then: () => {
                  check(covered(test.first), "the line shows the first draft now")
                  compose.discardLine()
              } },
            { what: "no draft is left", until: () => test.drafts.length === 0, then: () => compose.toast.close() }
        ]
    }
}
