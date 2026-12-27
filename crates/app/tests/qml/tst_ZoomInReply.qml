import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Ctrl =, Ctrl - and Ctrl 0 zoom the mail also while a reply under it
// has the focus.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var shell: null
    readonly property var stack: shell?.readerPane.stack ?? null

    TestEvent { id: events }
    function press(key, modifiers = Qt.NoModifier) { events.keyClick(key, modifiers, -1) }
    function find(item, wanted) {
        if (wanted(item)) return item
        for (const child of item.children) {
            const found = find(child, wanted)
            if (found) return found
        }
        return null
    }

    Main { id: main; width: 1280; height: 800 }

    StepDriver {
        id: driver
        windows: [main]
        timeout: 5000
        steps: [
            { what: "a thread is open", until: () => {
                  test.shell = find(main.contentItem, item => item.item?.listPane)?.item ?? null
                  return !!shell?.thread && shell.currentThread >= 0 && shell.mailKeys
              }, then: () => {
                  Theme.motionScale = 0
                  press(Qt.Key_Equal, Qt.ControlModifier)
              } },
            { what: "Ctrl = zooms the mail in", until: () => stack.textZoom > 1, then: () => press(Qt.Key_0, Qt.ControlModifier) },
            { what: "Ctrl 0 takes the normal size", until: () => stack.textZoom === 1, then: () => press(Qt.Key_R) },
            { what: "the reply has the focus", until: () => shell.compose.replying && shell.compose.replyEditor.editor.activeFocus, then: () => press(Qt.Key_Equal, Qt.ControlModifier) },
            { what: "Ctrl = zooms the mail in from the reply", until: () => stack.textZoom > 1, then: () => press(Qt.Key_0, Qt.ControlModifier) },
            { what: "Ctrl 0 in the reply takes the normal size", until: () => stack.textZoom === 1, then: () => press(Qt.Key_Minus, Qt.ControlModifier) },
            { what: "Ctrl - zooms the mail out from the reply", until: () => stack.textZoom < 1,
              then: () => {
                  const text = shell.compose.replyEditor.editor
                  if (text.getText(0, text.length).trim()) console.error("FAIL: a zoom key wrote in the reply")
              } }
        ]
    }
}
