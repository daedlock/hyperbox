import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The window goes in the same turn in which a reply opens in its
// thread, and while the page still follows the reply that opened. What waits a turn (the scroll that
// shows the box or the caret) must go with the window: it printed "replyRevealTarget is not a function".
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property int timeout: 60000
    width: 1280
    height: 800
    readonly property var shell: loader.item
    readonly property var compose: shell?.compose ?? null
    readonly property var stack: shell?.messageStack ?? null
    property int turn: 0
    TestEvent { id: events }

    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    // The thread's pages are made: a shell that goes before that prints an error.
    function atRest() { return !!shell?.thread && shell.threadShown === shell.currentThread && stack.newestCard?.pageReady === true }

    Loader { id: loader; anchors.fill: parent; sourceComponent: AppShell {} }

    StepDriver {
        id: driver
        timeout: 15000
        steps: [
            { what: "a thread", until: () => test.atRest(), then: () => compose.answer("reply", stack.keyTarget()) },
            { what: "its reply", until: () => compose.replying && compose.replyEditor.editor.activeFocus, then: () => {
                  test.type("A reply.")
                  compose.closeReply()
              } },
            { what: "it is a draft line", until: () => stack.draftLine.visible && test.atRest(), then: () => {
                  compose.openLine()
                  if (!compose.replying) driver.fail("the reply opens at once")
                  loader.active = false
              } },
            { what: "the window goes as the reply opens", until: () => test.shell === null, then: () => loader.active = true },
            { what: "the thread again", until: () => test.atRest() && stack.draftLine.visible, then: () => compose.openLine() },
            { what: "the reply is back", until: () => compose.replying && compose.replyEditor.editor.activeFocus, then: () => {
                  // The page gets longer, as a card does that takes its height, and the caret moves.
                  shell.readerPane.flickable.contentHeightChanged()
                  compose.replyEditor.editor.cursorRectangleChanged()
                  loader.active = false
              } },
            { what: "the window goes while the page follows the reply", until: () => test.shell === null },
            { what: "and nothing runs after it", until: () => ++test.turn > 10 }
        ]
    }
}
