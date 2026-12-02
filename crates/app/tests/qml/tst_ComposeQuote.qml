import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The quote in the composer, with real keys. A reply opens with
// its quote folded under the text ("•••"); Tab and Space put it in the text under an
// attribution line, after the person's words, with the caret where it was. The person trims it,
// and the send takes what is left (one quote, not a second). Undo send brings the reply back with
// its quote open; a pop out keeps it, deleting all of it sends no quote, and Z in the window takes
// the send back there. A forward folds its
// message the same way, and a saved draft opens again with the message in its text.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var compose: shell.compose
    readonly property var reply: compose.replyEditor
    readonly property var editor: reply.editor
    readonly property var outbox: JSON.parse(Composer.outboxJson)
    readonly property var drafts: JSON.parse(Composer.draftsJson || "[]")
    property var queued: null
    property string kept
    property string forwardId
    property var win: null

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers = Qt.NoModifier) { events.keyClick(k, modifiers, -1) }
    function click(item) { events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function text(edit) { return edit.getText(0, edit.length).replace(/[\u2028\u2029]/g, "\n") }
    function find(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    function fold(item) { return find(item, i => i.objectName === "quoteFold") }
    // The box's open motion and the reader's scroll to it are over: a click lands where it aims.
    function settled() {
        for (let p = reply.parent; p; p = p.parent)
            if (p.replying !== undefined && p.replyOpacity !== undefined) return p.replyOpacity === 1 && driver.waited > 600
        return false
    }
    Connections {
        target: Composer
        function onOutboxRead(id, json) { test.queued = json ? JSON.parse(json) : null }
    }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        windows: compose.windowPool
        timeout: 4000
        steps: [
            { what: "the demo thread opens", until: () => shell.thread !== null && compose.message >= 0, then: () => key(Qt.Key_R) },
            { what: "R opens the reply with its quote folded", until: () => compose.replying && editor.activeFocus && fold(reply)?.visible && settled(), then: () => {
                  check(reply.quoteFolded && fold(reply).text === qsTr("Show quoted text"), "\"•••\" under the text, named Show quoted text")
                  check(text(editor) === "", "the quote is not in the text yet")
                  type("Sounds good")
                  // Tab from the text reaches "•••"; Space opens it.
                  key(Qt.Key_Tab)
                  check(fold(reply).activeFocus, "Tab goes from the text to \"•••\"")
                  key(Qt.Key_Space)
              } },
            { what: "the click puts the quote in the text", until: () => compose.replyState?.quoteInText, then: () => {
                  const t = text(editor)
                  check(t.startsWith("Sounds good\n\nOn ") && t.includes(" wrote:\n"), "the attribution after an empty line: " + JSON.stringify(t))
                  check(editor.format.quoteBars.length === 1, "the original is a quote block")
                  check(!fold(reply).visible && !reply.quoteFolded, "the button goes")
                  check(editor.cursorPosition === "Sounds good".length && editor.activeFocus, "the caret stays after the person's words: " + editor.cursorPosition)
                  // The person trims the quote: its last word goes.
                  const last = t.replace(/\s+$/, "").lastIndexOf(" ")
                  test.kept = t.slice(t.indexOf(" wrote:\n") + 8, last).trim()
                  editor.remove(last, editor.length)
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "the reply is in the Outbox", until: () => test.outbox.length === 1, then: () => Composer.readOutbox(test.outbox[0].id) },
            { what: "it sends the trimmed quote once", until: () => test.queued !== null, then: () => {
                  const sent = test.queued.text
                  check(sent.startsWith("Sounds good\n\nOn ") && sent.split(" wrote:").length === 2, "one attribution line: " + JSON.stringify(sent))
                  const firstLine = test.kept.split("\n")[0]
                  check(sent.includes("> " + firstLine), "the kept quote, quoted: " + JSON.stringify(sent))
                  check(!sent.includes(test.kept + " ") , "the deleted word is not sent")
                  test.queued = null
                  compose.toast.actionClicked()
              } },
            { what: "Undo brings the reply back with its quote open", until: () => compose.replying && test.outbox.length === 0 && text(editor).includes(" wrote:"), then: () => {
                  check(compose.replyState.quoteInText && !reply.quoteFolded, "the quote stays in the text, with no button")
                  check(editor.format.quoteBars.length === 1, "as a quote block")
                  key(Qt.Key_Return, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "a pop out keeps the open quote", until: () => compose.windows.length === 1 && compose.windows[0].visible, then: () => {
                  test.win = compose.windows[0]
                  const form = test.win.form
                  check(test.win.state.quoteInText && !form.quoteFolded && !fold(form).visible, "the window has no fold")
                  check(text(form.bodyEditor).includes(" wrote:") && form.bodyEditor.format.quoteBars.length === 1, "and the quote in its text")
                  // All of the quote deleted: no quote is sent.
                  form.bodyEditor.remove("Sounds good".length, form.bodyEditor.length)
                  form.bodyEditor.forceActiveFocus()
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "the reply leaves the window", until: () => test.outbox.length === 1, then: () => Composer.readOutbox(test.outbox[0].id) },
            { what: "with no quote", until: () => test.queued !== null && test.win.toast.opened, then: () => {
                  check(test.queued.text === "Sounds good\n", "only the person's words: " + JSON.stringify(test.queued.text))
                  test.win.requestActivate()
                  key(Qt.Key_Z)
              } },
            { what: "Z in the window takes it back there, without its quote", until: () => test.outbox.length === 0 && compose.windows.length === 1, then: () => {
                  check(compose.windows[0] === test.win && text(test.win.form.bodyEditor) === "Sounds good", "the same window, the same text")
                  check(test.win.state.quoteInText && !test.win.form.quoteFolded, "a deleted quote stays deleted: no \"•••\"")
                  test.win.form.discardClicked()
              } },
            { what: "the window goes", until: () => !test.win.visible, then: () => {
                  compose.toast.close()
                  shell.Window.window.requestActivate()
              } },
            { what: "the main window is active", until: () => shell.Window.window.active && !compose.toast.visible, then: () => key(Qt.Key_F) },
            { what: "F folds the forwarded message the same way", until: () => compose.replying && compose.replyState.kind === "forward" && fold(reply)?.visible && settled(), then: () => {
                  test.forwardId = compose.replyState.draftId
                  check(fold(reply).text === qsTr("Show forwarded message"), "named Show forwarded message")
                  fold(reply).forceActiveFocus(Qt.TabFocusReason)
                  key(Qt.Key_Space)
              } },
            { what: "the forwarded message is in the text", until: () => compose.replyState?.quoteInText, then: () => {
                  check(text(editor).startsWith("---------- Forwarded message ----------\nFrom: "), "its header first: " + JSON.stringify(text(editor).slice(0, 80)))
                  check(editor.format.quoteBars.length === 0 && !fold(reply).visible, "not quoted, and no button")
                  key(Qt.Key_Escape)
              } },
            { what: "Esc keeps the forward as a draft", until: () => !compose.replying && test.drafts.some(d => d.id === test.forwardId), then: () => {
                  compose.closedReply = null
                  compose.resumeDraft(test.forwardId)
              } },
            { what: "the draft opens with the message in its text", until: () => compose.replying && compose.replyState.draftId === test.forwardId, then: () => {
                  check(compose.replyState.quoteInText && !reply.quoteFolded, "the quote stays open")
                  check(text(editor).startsWith("---------- Forwarded message ----------"), "with its text: " + JSON.stringify(text(editor).slice(0, 60)))
                  compose.toast.close()
              } },
        ]
    }
}
