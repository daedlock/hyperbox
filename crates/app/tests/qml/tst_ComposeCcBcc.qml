// quarantine: on the CI runner's slower cores, Z after a send leaves the message in the Outbox in 4 runs of 6 (the undo toast shows, the focus is on a thread row)
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Real button and key events feed the normal app composer and the in-memory demo Outbox.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var compose: shell.compose
    readonly property var sheet: compose.sheet
    readonly property var reply: compose.replyEditor
    readonly property var outbox: JSON.parse(Composer.outboxJson)
    property string blind: "private@example.com"

    AppShell { id: shell; anchors.fill: parent }
    TestEvent { id: events }
    function key(k, modifiers = Qt.NoModifier) { events.keyClick(k, modifiers, -1) }
    function button(item, name) {
        if (item.objectName === name) return item
        for (const child of item.children) {
            const result = button(child, name)
            if (result) return result
        }
        return null
    }
    function reveal(editor, name) {
        const target = button(editor, name)
        if (target?.visible) events.mouseClick(target, target.width / 2, target.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        else console.error("FAIL: no visible disclosure " + name)
    }
    function addresses(state, field) { return state.recipients.filter(r => r.field === field).map(r => r.email) }
    function check(ok, reason) { if (!ok) console.error("FAIL: " + reason) }

    StepDriver {
        id: driver
        interval: 35
        timeout: 2800
        steps: [
            { what: "the first thread is open", until: () => shell.thread !== null && compose.message >= 0, then: () => key(Qt.Key_C) },
            { what: "C opens the sheet", until: () => sheet.opened, then: () => reveal(sheet.recipientEditor, "addBcc") },
            { what: "the Bcc row has the focus", until: () => sheet.recipientEditor.bccInput.activeFocus, then: () => {
                sheet.recipientEditor.bccInput.insert(0, blind)
                key(Qt.Key_Return, Qt.ControlModifier)
            }},
            { what: "a message with no subject asks first", until: () => compose.sendCheck.opened,
              then: () => key(Qt.Key_Return, Qt.ControlModifier) },
            // Z is Undo once the focus has left the sheet's fields (in a field it is a letter);
            // on a slow machine the focus comes back a moment after the sheet hides.
            { what: "Ctrl Enter sends anyway: the undo toast shows", until: () => !sheet.visible && outbox.length === 1 && compose.toast.visible
                    && test.Window.activeFocusItem?.cursorPosition === undefined, then: () => key(Qt.Key_Z) },
            { what: "Z takes it back", until: () => sheet.opened && outbox.length === 0, then: () => {
                check(addresses(compose.sheetState, "bcc").join() === blind, "Undo restores the uncommitted Bcc as Bcc")
                check(addresses(compose.sheetState, "to").length === 0 && sheet.recipientEditor.bccInput.visible, "Bcc-only message reopens with Bcc visible")
                reveal(sheet.recipientEditor, "addCc")
            }},
            { what: "the Cc row has the focus", until: () => sheet.recipientEditor.ccInput.activeFocus, then: () => {
                sheet.recipientEditor.ccInput.insert(0, "copy@example.com; second@example.com")
                key(Qt.Key_Escape)
            }},
            { what: "Esc closes the sheet", until: () => !sheet.visible && compose.toast.action === "Open", then: () => compose.toast.actionClicked() },
            { what: "Open restores the draft", until: () => sheet.opened, then: () => {
                check(addresses(compose.sheetState, "cc").join() === "copy@example.com,second@example.com", "close and reopen keeps pasted Cc addresses")
                check(addresses(compose.sheetState, "bcc").join() === blind, "close and reopen keeps Bcc private")
                sheet.discardClicked()
            }},
            { what: "discard closes the sheet", until: () => !sheet.visible, then: () => key(Qt.Key_R, Qt.ShiftModifier) },
            { what: "Shift R opens reply all", until: () => compose.replying && reply.mode === "replyAll", then: () => {
                check(addresses(compose.replyState, "cc").length === 1 && reply.recipientEditor.ccInput.visible, "automatic reply-all Cc is visible")
                test.blind = addresses(compose.replyState, "cc")[0]
                reply.recipientEditor.ccInput.forceActiveFocus()
                key(Qt.Key_Backspace)
                key(Qt.Key_Backspace)
                reply.mode = "reply"
                reply.editor.forceActiveFocus()
                key(Qt.Key_Escape)
            }},
            { what: "Esc closes the reply", until: () => !compose.replying, then: () => key(Qt.Key_R, Qt.ShiftModifier) },
            { what: "Shift R opens reply all again", until: () => compose.replying && reply.mode === "replyAll", then: () => {
                check(addresses(compose.replyState, "cc").length === 0, "closing in Reply mode remembers removed reply-all Cc")
                reveal(reply.recipientEditor, "addBcc")
            }},
            { what: "the Bcc row in the reply has the focus", until: () => reply.recipientEditor.bccInput.activeFocus, then: () => {
                reply.recipientEditor.bccInput.insert(0, blind)
                reply.mode = "reply"
                reply.mode = "replyAll"
                check(!addresses(compose.replyState, "cc").includes(blind), "mode change does not expose a blind recipient")
                check(addresses(compose.replyState, "bcc").join() === blind, "reply modes preserve Bcc")
                reply.editor.forceActiveFocus()
                key(Qt.Key_Return, Qt.ControlModifier | Qt.ShiftModifier)
            }},
            { what: "pop out opens a window", until: () => compose.windows.length === 1 && compose.windows[0].visible, then: () => {
                const win = compose.windows[0]
                check(addresses(win.state, "bcc").join() === blind, "pop out keeps Bcc in its own row")
                check(win.form.recipientEditor.bccInput.visible, "the Bcc row is shown in the window")
                win.form.discardClicked()
            }},
            { what: "the toast closes", then: () => compose.toast.dismiss() },
            { what: "the toast is closed", until: () => !compose.toast.visible },
        ]
    }
}
