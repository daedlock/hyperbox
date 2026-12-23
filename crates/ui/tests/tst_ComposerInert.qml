import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. A composer whose Send waits for the app (`inert` on InlineReply,
// ComposeForm and ComposeSheet): nothing typed reaches it and a letter is no shortcut, as in the
// editor; no click reaches its controls; Ctrl Enter and Esc do nothing; its look stays as it was,
// focus ring and caret too; when it ends, the focus is back where it was. The sheet stays open
// while inert, also on a press outside it. `arriveQuietly()` and `leaveQuietly()` open and close the sheet with no motion of
// its own and its dim at once; a normal open after them still moves.
Item {
    id: test
    width: 1000
    height: 760
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, pred) {
        if (!item) return null
        if (pred(item)) return item
        for (const child of item.children) {
            const found = find(child, pred)
            if (found) return found
        }
        return null
    }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function click(item) { events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function text(editor) { return editor.getText(0, editor.length) }
    TestEvent { id: events }
    TestResult { id: result }
    // TestResult.grabImage takes an item's place in its parent as its place in the window.
    Item { id: probe }
    function grab(item) {
        const p = item.parent.mapToItem(test, item.x, item.y)
        probe.x = p.x
        probe.y = p.y
        probe.width = item.width
        probe.height = item.height
        return result.grabImage(probe)
    }
    // The sheet's dim, in the overlay.
    function scrim() { return sheet.parent ? sheet.parent.children.find(c => c.instant !== undefined) ?? null : null }
    function runningAnimators(item) {
        const out = []
        for (let i = 0; i < item.data.length; i++) {
            const d = item.data[i]
            if (d instanceof Behavior) {
                for (let j = 0; j < d.data.length; j++) if (d.data[j].running) out.push(d.data[j])
            }
        }
        return out
    }

    property var log: []
    Shortcut { sequence: "J"; onActivated: test.log.push("J") }
    Shortcut { sequence: "Ctrl+Q"; onActivated: test.log.push("quit") }

    InlineReply {
        id: reply
        x: 20
        y: 20
        width: 640
        to: ["Lina Haddad"]
        recipients: [{ name: "Lina Haddad", email: "lina@example.com", field: "to" }]
        onSendClicked: test.log.push("send")
        onCloseRequested: test.log.push("close")
        onDiscardClicked: test.log.push("discard")
        Component.onCompleted: editor.load("", "Thursday is best for me.")
    }
    ComposeForm {
        id: form
        x: 20
        y: 320
        width: 620
        windowed: true
        recipients: [{ name: "Lina Haddad", email: "lina@example.com", field: "to" }]
        subject: "Car for Friday"
        onSendClicked: test.log.push("form send")
    }
    ComposeSheet {
        id: sheet
        subject: "Q4 offsite"
    }

    property var before: null
    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "a reply with the focus in its text", then: () => {
                  // A caret that blinks would draw differently in two grabs.
                  Theme.motionScale = 0
                  reply.editor.forceActiveFocus()
                  reply.editor.cursorPosition = reply.editor.length
              } },
            { what: "the box goes inert", then: () => {
                  test.before = test.grab(reply)
                  reply.inert = true
                  check(!reply.editor.activeFocus && reply.heldFocus === reply.editor, "the keys go to the sink")
                  check(reply.showFocus && reply.editor.cursorVisible, "the focus ring and the caret stay")
              } },
            { what: "its look is the same", then: () => {
                  check(test.grab(reply).equals(test.before), "the box draws as before, to the pixel")
                  test.type("xyz")
                  test.key(Qt.Key_Backspace)
                  test.key(Qt.Key_B, Qt.ControlModifier)
                  test.key(Qt.Key_Tab)
                  test.key(Qt.Key_Return, Qt.ControlModifier)
                  test.key(Qt.Key_Escape)
                  test.key(Qt.Key_J)
              } },
            { what: "nothing typed reaches it", then: () => {
                  check(test.text(reply.editor) === "Thursday is best for me.", "the text is as sent: " + test.text(reply.editor))
                  check(test.log.length === 0, "no send, no close and no shortcut: " + test.log)
                  test.key(Qt.Key_Q, Qt.ControlModifier)
                  check(test.log.join() === "quit", "a shortcut with Ctrl still works: " + test.log)
                  test.log = []
                  test.click(reply.sendButton.sendButton)
                  test.click(test.find(reply, i => i instanceof IconButton && i.text === "Discard draft"))
              } },
            { what: "no click reaches its controls", then: () => {
                  check(test.log.length === 0, "no send and no discard: " + test.log)
                  check(reply.send() === false && test.log.length === 0, "a send asked while inert does not go")
                  reply.inert = false
              } },
            { what: "the focus is back in the text", then: () => {
                  check(reply.editor.activeFocus && reply.heldFocus === null, "the text has the focus again")
                  test.type("!")
                  check(test.text(reply.editor) === "Thursday is best for me.!", "typing works again: " + test.text(reply.editor))
                  const subject = test.find(form, i => i.Accessible.name === "Subject" && i.cursorPosition !== undefined)
                  subject.forceActiveFocus()
              } },
            { what: "the form goes inert with the focus in Subject", then: () => {
                  const subject = test.find(form, i => i.Accessible.name === "Subject" && i.cursorPosition !== undefined)
                  test.before = test.grab(form)
                  form.inert = true
                  check(!subject.activeFocus && subject.cursorVisible, "Subject keeps its caret")
                  test.type("abc")
                  test.key(Qt.Key_Return, Qt.ControlModifier)
                  check(form.subject === "Car for Friday" && test.log.length === 0, "nothing typed, no send: " + form.subject + " " + test.log)
              } },
            { what: "the form's look is the same", then: () => {
                  check(test.grab(form).equals(test.before), "the form draws as before, to the pixel")
                  form.inert = false
                  const subject = test.find(form, i => i.Accessible.name === "Subject" && i.cursorPosition !== undefined)
                  check(subject.activeFocus, "the focus is back in Subject")
                  sheet.open()
              } },
            { what: "an inert sheet stays", until: () => sheet.opened, then: () => {
                  sheet.inert = true
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc does not close it", then: () => {
                  check(sheet.visible && sheet.opened, "Esc leaves the sheet")
                  events.mouseClick(test, 8, test.height - 8, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a press outside does not close it", then: () => {
                  check(sheet.visible && sheet.opened, "a press outside leaves the sheet")
                  sheet.inert = false
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc closes it again once the send went on", until: () => !sheet.visible, then: () => {
                  check(sheet.contentItem.opacity === 0, "its last exit left the form faded out")
                  sheet.arriveQuietly()
                  check(sheet.visible && sheet.opened, "a quiet arrival is open at once")
                  check(sheet.contentItem.opacity === 1 && sheet.contentItem.scale === 1, "the form whole")
                  const scrim = test.scrim()
                  check(scrim && scrim.opacity === 1 && test.runningAnimators(scrim).length === 0, "its dim at once")
              } },
            { what: "a quiet leave", then: () => {
                  sheet.leaveQuietly()
                  check(!sheet.visible, "closed at once")
                  const scrim = test.scrim()
                  check(!scrim || scrim.opacity === 0 || !scrim.visible, "its dim gone at once")
                  sheet.open()
                  check(!sheet.opened, "a normal open still moves in")
              } },
            { what: "the normal open lands", until: () => sheet.opened, then: () => sheet.close() },
            { what: "closed", until: () => !sheet.visible },
        ]
    }
}
