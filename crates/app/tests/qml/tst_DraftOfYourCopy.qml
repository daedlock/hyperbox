import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A saved draft that answers your own message while it is on its way
// has the message's pending id. When the server's copy comes while no composer holds that draft
// (another thread is open), the draft answers the copy from then on, and the copy's thread shows it.
// The demo gives a sent message no copy, so the test tells it (SendTracker.copyFound).
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property int timeout: 60000
    width: 1280
    height: 800
    readonly property var compose: shell.compose
    readonly property var drafts: JSON.parse(Composer.draftsJson || "[]")
    readonly property real pending: -4242
    property string draft: ""
    property real copy: -1
    TestEvent { id: events }

    function check(ok, what) { if (!ok) driver.fail(what) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }

    AppShell { id: shell; anchors.fill: parent }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "a thread", until: () => shell.thread?.subject === "Flight change for Friday" && shell.messages.length === 3, then: () => {
                  test.copy = shell.messages[2].id
                  compose.answer("reply", test.copy)
              } },
            { what: "a reply to its last message", until: () => compose.replying && compose.replyEditor.editor.activeFocus, then: () => {
                  test.type("One more thing.")
                  // The message that it answers is on its way.
                  test.draft = compose.replyState.draftId
                  compose.replyState = Object.assign({}, compose.replyState, { message: test.pending })
                  compose.closeReply(false)
              } },
            { what: "its draft has the pending id", until: () => test.drafts.find(d => d.id === test.draft)?.message === test.pending, then: () => {
                  compose.closedReply = null
                  compose.writes = ({})
                  check(compose.replyLine === null, "the thread does not know the pending id")
                  compose.sends.copyFound(test.pending, test.copy)
              } },
            { what: "the draft answers the copy", until: () => test.drafts.find(d => d.id === test.draft)?.message === test.copy, then: () => {
                  check(compose.replyLine?.message === test.copy, "the thread shows the draft under the copy")
                  compose.discardLine()
              } },
            { what: "no draft is left", until: () => test.drafts.length === 0, then: () => compose.toast.close() }
        ]
    }
}
