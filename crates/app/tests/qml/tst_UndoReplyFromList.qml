import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A reply goes, Esc shows the list, and Z takes the reply back: the thread shows with the reply and
// the caret is in its text. With the focus on the page the next letters ran as shortcuts, and E
// archived the thread.
Item {
    id: test
    width: 1400
    height: 900
    readonly property bool busy: driver.busy
    readonly property var compose: shell.compose
    readonly property var list: shell.listPane

    AppShell { id: shell; fullView: true; anchors.fill: parent }
    TestEvent { id: events }
    function key(k, modifiers = Qt.NoModifier) { events.keyClick(k, modifiers, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function check(ok, reason) { if (!ok) console.error("FAIL: " + reason) }
    readonly property var editor: shell.messageStack.replyEditor.editor
    function text() { return editor.getText(0, editor.length) }
    property double since: 0

    StepDriver {
        id: driver
        interval: 40
        timeout: 15000
        steps: [
            { what: "the Inbox shows", until: () => shell.currentThread >= 0 && shell.mailKeys,
              then: () => {
                  list.listView.forceActiveFocus()
                  key(Qt.Key_Return)
              } },
            { what: "Enter opens the thread", until: () => shell.page === 2 && compose.message >= 0, then: () => key(Qt.Key_R) },
            { what: "R has the caret in the reply", until: () => compose.replying && test.editor.activeFocus,
              then: () => {
                  type("Dinner is fine.")
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "the reply goes", until: () => !compose.replying && compose.toast.visible, then: () => key(Qt.Key_Escape) },
            { what: "Esc shows the list", until: () => shell.page === 1 && list.listView.activeFocus || list.listView.currentItem?.activeFocus, then: () => key(Qt.Key_Z) },
            { what: "Z brings the reply back", until: () => shell.page === 2 && compose.replying && test.text().includes("Dinner is fine."), then: () => { test.since = Date.now() } },
            { what: "the caret is in the reply", until: () => test.editor.activeFocus && Date.now() - test.since > 600, then: () => type(" See you") },
            { what: "the letters go in the text", until: () => test.text().includes("Dinner is fine. See you"), then: () => {} }
        ]
    }
}
