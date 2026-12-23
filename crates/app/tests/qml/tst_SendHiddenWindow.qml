// env: HYPERBOX_DEMO_STATE=send-reject
import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A send whose fate comes while the main window hides (closed to
// the tray during its countdown), and the server refuses every send here: nothing shows it while
// the window hides, and the window shows it as it is when it shows again. A reply's countdown pill
// does not stay with its Undo, and its card says Not sent with its note; a new message's refusal
// comes as the error pill with Open Outbox.
Item {
    id: test
    readonly property bool busy: driver.busy
    // The host's own limit: the steps wait for two countdowns.
    readonly property int timeout: 60000

    readonly property var compose: shell.compose
    readonly property var stage: compose.stage
    readonly property var sends: compose.sends
    readonly property var stack: shell.messageStack
    readonly property var reply: compose.replyEditor
    readonly property var sheet: compose.sheet
    readonly property var toast: compose.toast
    property var sent: null

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function newest() { return sends.records.filter(r => r.mode === "now").slice(-1)[0] ?? null }
    function record() { return test.sent ? sends.recordFor(test.sent.key) : null }
    function shown(r) { return stage.plays[String(r.key)]?.shown || r.shown }
    // A new send counts down in its pill, and nothing moves.
    function counting() {
        const r = test.newest()
        return !!r && r.key !== test.sent?.key && r.shown === "pending" && toast.opened && toast.counting && stage.idle
    }

    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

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
                test.type("Refused while away.")
                test.key(Qt.Key_Return, Qt.ControlModifier)
            } },
            { what: "its pill counts down; the window hides", until: () => test.counting(), then: () => {
                test.sent = test.newest()
                test.Window.window.visible = false
            } },
            { what: "the server refuses it while the window hides", until: () => test.record()?.phase === "failed" && driver.waited >= 500,
              then: () => {
                  test.check(test.shown(test.record()) === "pending", "nothing showed the refusal, got " + test.shown(test.record()))
                  test.Window.window.visible = true
                  test.Window.window.requestActivate()
              } },
            { what: "the window shows the reply as it is", until: () => stage.idle && test.shown(test.record()) === "failed" && test.Window.window.active,
              then: () => {
                const card = stack.outgoingCard(test.record().outbox)
                test.check(!(toast.visible && (toast.counting || toast.action === "Undo")), "no countdown with Undo stays: " + toast.message)
                test.check(card?.status === "failed" && card.banner !== null && card.opacity === 1, "its card shows Not sent with its note")
                compose.newMessageTo("lina@example.com")
            } },
            { what: "a new message", until: () => sheet.opened, then: () => {
                sheet.subject = "Away message"
                sheet.bodyEditor.forceActiveFocus()
                test.type("Refused too.")
                test.key(Qt.Key_Return, Qt.ControlModifier)
            } },
            { what: "its pill counts down; the window hides again", until: () => test.counting(), then: () => {
                test.sent = test.newest()
                test.Window.window.visible = false
            } },
            { what: "refused while the window hides", until: () => test.record()?.phase === "failed" && driver.waited >= 500, then: () => {
                test.check(test.shown(test.record()) === "pending", "nothing showed the refusal, got " + test.shown(test.record()))
                test.Window.window.visible = true
                test.Window.window.requestActivate()
            } },
            { what: "the error pill shows", until: () => stage.idle && toast.opened && toast.error, then: () => {
                test.check(toast.message === "Gmail rejected “Away message”" && toast.action === "Open Outbox",
                           "the refusal, with Open Outbox, got " + toast.message)
                toast.close()
            } },
            { what: "closed", until: () => !toast.visible },
        ]
    }
}
