import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Compose, reply and forward on the mail engine, with
// real key events: C, a suggested recipient, Ctrl Enter, the undo toast and Z; Esc keeps the text;
// R and reply all; F; and the quit warning while mail waits in the Outbox (Cancel, Send now and
// quit, Quit anyway), on a stand-in window. Mail leaves only to the demo source, in memory.
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var compose: shell.compose
    readonly property var sheet: compose.sheet
    readonly property var toast: compose.toast
    readonly property var reply: compose.replyEditor
    readonly property var outbox: JSON.parse(Composer.outboxJson)

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function key(k, modifiers) {
        events.keyClick(k, modifiers ?? Qt.NoModifier, -1)
    }
    function bodyText() {
        return sheet.bodyEditor.getText(0, sheet.bodyEditor.length)
    }
    TestEvent { id: events }

    // The window close that the quit warning guards; `close()` counts.
    QtObject {
        id: fakeWindow
        property int closed: 0
        signal closing(var close)
        function close() { closed += 1 }
    }
    // The app's quit, which Main.qml does; here it only counts.
    property int quits: 0
    Connections {
        target: shell.compose
        function onQuitRequested() { test.quits += 1 }
    }
    // A QObject, as the window's QQuickCloseEvent: from Qt 6.12 a handler gets a copy of a JS
    // object, so it could not refuse the close.
    QtObject {
        id: closeEvent
        property bool accepted: true
    }
    function tryClose() {
        closeEvent.accepted = true
        fakeWindow.closing(closeEvent)
    }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }
    // The real window never closes from here, even when a step fails with mail in the Outbox.
    Component.onCompleted: shell.compose.window = fakeWindow

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the first thread opens", until: () => shell.thread && shell.thread.subject === "Flight change for Friday",
              then: () => key(Qt.Key_C) },
            { what: "C opens a new message from the open thread's account", until: () => sheet.opened,
              then: () => {
                  check(sheet.title === "New message", "the title is New message, got " + sheet.title)
                  check(sheet.fromAddress === "hossam@example.com" && sheet.accounts.find(a => a.address === sheet.fromAddress).name === "Gmail", "From is the open thread's account")
                  check(sheet.toInput.activeFocus, "the focus starts in To")
                  sheet.recipientText = "lin"
              } },
            { what: "typing in To suggests people from the store", until: () => sheet.suggestions.length > 0,
              then: () => {
                  check(sheet.suggestions[0].label === "Lina Haddad", "Lina is suggested, got " + JSON.stringify(sheet.suggestions))
                  check(!sheet.suggestions.some(p => p.email.startsWith("noreply")), "no automated senders")
                  const twoWords = JSON.parse(Composer.suggest("LÍNA had", "[]"))
                  check(twoWords.length > 0 && twoWords[0].label === "Lina Haddad", "every word matches, without case and accents; got " + JSON.stringify(twoWords))
                  const own = sheet.accounts.map(a => a.address.toLowerCase())
                  check(!JSON.parse(Composer.suggest("hossam", "[]")).some(p => own.includes(p.email.toLowerCase())), "my own addresses are not suggested")
                  key(Qt.Key_Return)
              } },
            { what: "Enter makes the suggestion a chip", until: () => sheet.recipients.length === 1,
              then: () => {
                  check(sheet.recipients[0].name === "Lina Haddad" && sheet.recipientText === "", "a Lina chip, and the field is empty")
                  sheet.recipientText = "karim@mansour"
                  key(Qt.Key_Comma)
              } },
            { what: "a typed address becomes a chip", until: () => sheet.recipients.length === 2,
              then: () => {
                  check(sheet.recipients[1].invalid, "karim@mansour is not a valid address")
                  key(Qt.Key_Return, Qt.ControlModifier)
                  check(sheet.selectedRecipient === 1 && sheet.opened, "Send selects the invalid chip instead of sending")
                  key(Qt.Key_Backspace)
              } },
            { what: "Backspace removes the selected chip", until: () => sheet.recipients.length === 1,
              then: () => {
                  sheet.subject = "Car for Friday"
                  sheet.bodyEditor.insert(0, "Push the car to 10:30.")
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "Ctrl Enter sends: the undo toast counts down", until: () => !sheet.visible && toast.visible && test.outbox.length === 1,
              then: () => {
                  check(toast.countdown && toast.action === "Undo" && toast.kbd === "Z", "the toast offers Undo (Z)")
                  check(toast.message === "Sending “Car for Friday”", "the toast names the message, got " + toast.message)
                  const m = test.outbox[0]
                  check(m.subject === "Car for Friday" && m.to.join() === "Lina Haddad" && m.state === "queued", "queued in the Outbox: " + JSON.stringify(m))
                  toast.focusIn()
              } },
            { what: "the focused Undo toast holds just this send", until: () => compose.heldOutbox === test.outbox[0]?.id,
              then: () => key(Qt.Key_Z) },
            { what: "Z takes it back into the composer", until: () => sheet.opened && test.outbox.length === 0,
              then: () => {
                  check(sheet.recipients.length === 1 && sheet.recipients[0].name === "Lina Haddad", "the recipient is back")
                  check(sheet.subject === "Car for Friday" && bodyText() === "Push the car to 10:30.", "the subject and text are back, got " + bodyText())
                  check(!toast.opened, "the toast closed")
                  key(Qt.Key_Escape)
              } },
            { what: "Esc closes the sheet", until: () => !sheet.visible,
              then: () => { check(toast.action === "Open", "the saved draft offers Open"); toast.actionClicked() } },
            { what: "Open restores the saved text", until: () => sheet.opened,
              then: () => {
                  check(sheet.subject === "Car for Friday" && bodyText() === "Push the car to 10:30.", "the kept text, got " + bodyText())
                  sheet.discardClicked()
              } },
            { what: "discard closes the sheet with an undo", until: () => !sheet.visible && toast.visible && toast.message === "Draft discarded",
              then: () => {
                  key(Qt.Key_Z)
              } },
            { what: "Z brings the discarded text back", until: () => sheet.opened,
              then: () => {
                  check(bodyText() === "Push the car to 10:30.", "the text is back, got " + bodyText())
                  sheet.discardClicked()
              } },
            { what: "discarded again", until: () => !sheet.visible,
              then: () => key(Qt.Key_R) },
            { what: "R opens the reply in the reader", until: () => compose.replying && reply.visible,
              then: () => {
                  check(reply.to.join() === "Lina Haddad", "a reply goes to Lina, got " + reply.to.join())
                  check(reply.editor.activeFocus, "the focus is in the reply")
                  reply.mode = "replyAll"
              } },
            { what: "reply all adds the others", until: () => reply.to.length === 2,
              then: () => {
                  check(reply.to.join() === "Lina Haddad,Omar Farouk", "reply all: Lina and Omar, not me; got " + reply.to.join())
                  reply.editor.insert(0, "Sounds good.")
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "Ctrl Enter sends the reply", until: () => !compose.replying && test.outbox.length === 1,
              then: () => {
                  const m = test.outbox[0]
                  check(m.subject === "Re: Flight change for Friday" && m.to.join() === "Lina Haddad", "the reply is queued: " + JSON.stringify(m))
                  key(Qt.Key_F)
              } },
            { what: "F opens a forward in the reader", until: () => compose.replying && reply.mode === "forward",
              then: () => {
                  check(compose.replyState.subject.startsWith("Fwd: "), "Forward with Fwd: subject, got " + compose.replyState.subject)
                  check(reply.to.length === 0, "a forward starts without recipients")
                  check(reply.recipientEditor.toInput.activeFocus, "the focus is in To")
                  key(Qt.Key_Escape)
              } },
            { what: "the empty forward closes with no draft", until: () => !compose.replying && compose.replyLine === null,
              then: () => tryClose() },
            { what: "closing with mail in the Outbox asks first", until: () => quitDialogOpen(),
              then: () => {
                  check(!closeEvent.accepted, "the window stays open")
                  check(compose.quitDialog.title === "1 message is waiting to be sent", "the title counts, got " + compose.quitDialog.title)
                  check(compose.quitDialog.confirmText === "Send now and quit" && compose.quitDialog.alternativeText === "Quit anyway", "the choices")
                  check(test.Window.activeFocusItem && test.Window.activeFocusItem.text === "Cancel", "Cancel has the focus")
                  // A plain Enter cancels; it never sends.
                  key(Qt.Key_Return)
              } },
            { what: "Enter cancels and keeps Hyperbox open", until: () => !compose.quitDialog.visible,
              then: () => {
                  check(fakeWindow.closed === 0 && !compose.quitWhenSent, "nothing closes")
                  tryClose()
              } },
            { what: "the warning again", until: () => quitDialogOpen(),
              then: () => {
                  compose.quitDialog.confirm()
                  check(compose.quitDialog.visible && compose.quitDialog.busy, "the dialog stays, Sending…")
              } },
            { what: "Send now and quit: the reply leaves at once, then Hyperbox quits", until: () => fakeWindow.closed === 1 && !compose.quitDialog.visible,
              then: () => {
                  check(test.outbox.length === 0, "the Outbox is empty")
                  check(test.quits === 1, "the app quits, got " + test.quits)
                  compose.quitting = false
                  compose.quitWhenSent = false
                  key(Qt.Key_R)
              } },
            { what: "another reply", until: () => compose.replying,
              then: () => {
                  reply.editor.insert(0, "One more thing.")
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "the reply is queued", until: () => test.outbox.length === 1,
              then: () => tryClose() },
            { what: "the warning a third time", until: () => quitDialogOpen(),
              then: () => compose.quitDialog.chooseAlternative() },
            // The app quits when the warning's exit ends, as after Send now and quit. A key
            // during that exit goes to the closing dialog, not the shortcut.
            { what: "Quit anyway quits now; the reply waits for the next start", until: () => fakeWindow.closed === 2 && !compose.quitDialog.visible,
              then: () => {
                  check(test.outbox.length === 1, "the reply stays in the Outbox")
                  check(test.quits === 2, "the app quits again, got " + test.quits)
                  compose.quitting = false
                  key(Qt.Key_C)
              } },
            { what: "a new message to keep", until: () => sheet.opened,
              then: () => {
                  sheet.bodyEditor.insert(0, "Not sent yet.")
                  key(Qt.Key_Escape)
              } },
            { what: "it is kept", until: () => !sheet.visible,
              then: () => tryClose() },
            { what: "the warning covers the unsent Outbox", until: () => quitDialogOpen(),
              then: () => {
                  check(!compose.quitDialog.body.includes("lost"), "saved drafts are safe on quit")
                  compose.quitDialog.reject()
              } },
            { what: "closed", until: () => !compose.quitDialog.visible,
              then: () => {
                  // Remove the Outbox entry and verify the saved draft alone permits quitting.
                  compose.undo(test.outbox[0].id)
              } },
            { what: "the reply is back in the reader", until: () => compose.replying && test.outbox.length === 0,
              then: () => {
                  reply.discardClicked()
                  tryClose()
              } },
            { what: "a saved draft permits quitting", until: () => closeEvent.accepted,
              then: () => {
                  check(!quitDialogOpen(), "a draft on disk requires no quit warning")
                  check(test.quits === 2, "a window close alone does not quit the app")
              } },
            { what: "the toast closes", then: () => toast.dismiss() },
            { what: "the toast is closed", until: () => !toast.visible },
        ]
    }
    function quitDialogOpen() { return compose.quitDialog.opened }
}
