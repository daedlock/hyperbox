import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The folded quote's "•••" is in view when a reply opens, on the
// demo engine in a 640 px high window: a new reply (its whole box shows), and a draft with a long
// text opened again from its draft line (the box is taller than the reader: the reader scrolls
// past the box's top to show the "•••" under the text).
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var compose: shell.compose
    readonly property var reply: compose.replyEditor
    readonly property var f: shell.readerPane.flickable

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers = Qt.NoModifier) { events.keyClick(k, modifiers, -1) }
    // The "•••" is inside the reader's visible part.
    function foldShown() {
        const fold = reply.quoteFold
        const y = fold.mapToItem(f.contentItem, 0, 0).y
        return fold.visible && y >= f.contentY && y + fold.height <= f.contentY + f.height
    }
    function where() {
        const y = reply.quoteFold.mapToItem(f.contentItem, 0, 0).y
        return "the \"•••\" at " + Math.round(y) + ", the reader shows " + Math.round(f.contentY) + " to " + Math.round(f.contentY + f.height)
    }

    Item {
        width: 1280
        height: 640
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { what: "the demo thread opens", until: () => shell.thread !== null && compose.message >= 0 && driver.waited > 800,
              then: () => key(Qt.Key_R) },
            { what: "a new reply opens in view", until: () => compose.replying && driver.waited > 1200,
              then: () => {
                  check(test.foldShown(), "the new reply's \"•••\": " + test.where())
                  reply.editor.format.insertPlain(Array(24).fill("A line of the reply").join("\n"), 0, 0)
                  compose.closeReply()
              } },
            { what: "Esc leaves the draft line", until: () => !compose.replying && compose.replyLine !== null && driver.waited > 600,
              then: () => {
                  f.contentY = f.originY
                  compose.openLine()
              } },
            { what: "the long draft opens with its \"•••\" in view", until: () => compose.replying && driver.waited > 1200,
              then: () => {
                  check(reply.height > f.height, "the box is taller than the reader")
                  check(test.foldShown(), "the long draft's \"•••\": " + test.where())
                  reply.discardClicked()
              } },
            { what: "done", until: () => !compose.replying, then: () => compose.toast.close() },
        ]
    }
}
