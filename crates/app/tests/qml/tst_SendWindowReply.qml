// env: HYPERBOX_DEMO_STATE=send-slow
import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A reply written in a compose window while the main window shows
// its thread: the window's own pill counts down and says what happens, and the main window shows
// no pill for it. At the launch its card comes into the thread with a fade and shows there (no
// veil waits for a rise that never comes), and it stays with the window's send (the server takes
// each send 3 s here).
Item {
    id: test
    readonly property bool busy: driver.busy
    // The host's own limit: the steps wait for a countdown and a send.
    readonly property int timeout: 40000

    readonly property var compose: shell.compose
    readonly property var stage: compose.stage
    readonly property var sends: compose.sends
    readonly property var stack: shell.messageStack
    readonly property var reply: compose.replyEditor
    readonly property var toast: compose.toast
    property var win: null
    property var sent: null

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function record() { return test.sent ? sends.recordFor(test.sent.key) : null }
    function card() { return test.record()?.outbox >= 0 ? stack.outgoingCard(test.record().outbox) : null }
    // The card hides behind a veil of the card motions.
    function veiled(card) {
        const run = stage.cards.children.find(c => c.veils !== undefined)
        return run.veils.some(v => v.taken && v.card === card)
    }

    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        windows: test.compose.windowPool
        timeout: 15000
        steps: [
            { what: "the demo thread opens", until: () => shell.thread?.subject === "Flight change for Friday" && compose.message >= 0 && stage !== null,
              then: () => {
                  composeFile.setValue("undoSend", 5)
                  test.key(Qt.Key_R)
              } },
            { what: "a reply, popped out to its window", until: () => compose.replying && reply.editor.activeFocus, then: () => {
                test.type("From its own window.")
                compose.popOut(reply)
            } },
            { what: "its window", until: () => compose.windows.length === 1 && compose.windows[0].visible, then: () => {
                test.win = compose.windows[0]
                test.win.requestActivate()
            } },
            { what: "the window sends it", until: () => test.win.active, then: () => test.key(Qt.Key_Return, Qt.ControlModifier) },
            { what: "the window's pill counts down", until: () => test.win.toast.opened && test.win.toast.counting && !test.win.pills.busy,
              then: () => {
                  test.sent = sends.records.find(r => r.origin === "window") ?? null
                  test.check(!toast.visible, "no pill in the main window")
              } },
            { what: "at its launch its card fades into the thread", timeout: 10000,
              until: () => test.card()?.opacity === 1 && test.win.toast.message.startsWith("Sending") && stage.idle, then: () => {
                  const card = test.card()
                  test.check(!test.veiled(card) && card.visible, "the card shows, with no veil")
                  test.check(card.status === "sending", "it says Sending, got " + card.status)
                  test.check(!toast.visible, "still no pill in the main window")
              } },
            { what: "the window's send ends", timeout: 10000, until: () => !test.win.visible && stage.idle, then: () => {
                const card = test.card()
                test.check(!card || (!test.veiled(card) && card.opacity === 1), "its card still shows")
                test.check(!toast.visible, "no pill in the main window")
            } },
        ]
    }
}
