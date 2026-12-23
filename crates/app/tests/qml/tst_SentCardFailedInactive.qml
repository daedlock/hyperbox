// env: HYPERBOX_DEMO_STATE=send-reject
import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A reply whose card the person may not see when its server refuses
// it (send-reject refuses every send): another window is active. The card says Not sent with its
// note, and the pill says it too, "Gmail rejected “x”" with Open Outbox; the send stays with its
// card.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property int timeout: 40000

    readonly property var compose: shell.compose
    readonly property var stage: compose.stage
    readonly property var sends: compose.sends
    readonly property var stack: shell.messageStack
    readonly property var reply: compose.replyEditor
    readonly property var toast: compose.toast
    property string draftId

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function record() { return sends.records.find(r => r.draftId === test.draftId) ?? null }

    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }
    // Another app's window: the offscreen platform moves the activation only to a top-level window
    // with no transient parent.
    Window { id: other; transientParent: null; width: 240; height: 120; visible: false; color: "black" }

    StepDriver {
        id: driver
        timeout: 15000
        steps: [
            { what: "the demo thread opens", until: () => shell.thread?.subject === "Flight change for Friday" && compose.message >= 0 && stage !== null,
              then: () => {
                  composeFile.setValue("undoSend", 5)
                  test.key(Qt.Key_R)
              } },
            { what: "a reply", until: () => compose.replying && reply.editor.activeFocus, then: () => {
                test.draftId = compose.replyState.draftId
                test.type("Refused out of sight.")
                test.key(Qt.Key_Return, Qt.ControlModifier)
            } },
            { what: "it counts down; another window takes the activation", until: () => test.record()?.shown === "pending" && toast.opened && stage.idle,
              then: () => {
                  other.visible = true
                  other.requestActivate()
              } },
            { what: "the window is not active", until: () => !test.Window.window.active },
            { what: "refused: the card and the pill say it", until: () => test.record()?.phase === "failed" && stage.idle && toast.opened && toast.error,
              then: () => {
                  const card = stack.outgoingCard(test.record().outbox)
                  test.check(card?.status === "failed" && card.banner !== null, "the card says Not sent with its note")
                  test.check(toast.message.startsWith("Gmail rejected “"), "the pill says it, got " + toast.message)
                  test.check(toast.action === "Open Outbox", "with Open Outbox")
                  test.check(test.record().presented === "card", "the send stays with its card")
                  other.visible = false
                  toast.close()
              } },
            { what: "closed", until: () => !toast.visible },
        ]
    }
}
