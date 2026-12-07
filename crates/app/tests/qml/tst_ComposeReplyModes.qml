import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The mode switch inside a draft, on the demo receipt (it has a
// PDF), with real clicks and keys. The typed text always stays.
// - Reply → Forward: the reply's recipients go and the one added by hand stays, "Fwd:", the PDF
//   as a removable chip and the folded forwarded message. Forward → Reply: the chip goes, "Re:"
//   and the reply's recipients again.
// - An unfolded reply quote becomes the forwarded message and back; once the person edits it, it
//   is their text and stays.
// - The send menu's choices (Remind me if no reply, Cancel if someone replies) go with the pop out
//   and the saved draft.
// - In the window the same switch replaces the title, which follows the mode; a subject the
//   person changed keeps its words and gets the new prefix.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var compose: shell.compose
    readonly property var reply: compose.replyEditor
    readonly property var editor: reply.editor
    readonly property var rs: compose.replyState
    readonly property string subject: "Your receipt from Flyrail"
    property var win: null
    property string draftId
    property var opened: null

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers = Qt.NoModifier) { events.keyClick(k, modifiers, -1) }
    function click(item) {
        check(!!item, "a control to click")
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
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
    function button(root, label) { return find(root, i => i.visible && i.text === label && i.clicked !== undefined) }
    function fold(item) { return find(item, i => i.objectName === "quoteFold" && i.visible) }
    function emails(s) { return s.recipients.map(r => r.email).sort().join() }
    function receiptRow() {
        for (let i = 0; i < shell.threads.threadCount; i++)
            if (shell.threads.data(shell.threads.index(i, 0), 0x0102) === test.subject) return i
        return -1
    }
    function settled() {
        for (let p = reply.parent; p; p = p.parent)
            if (p.replying !== undefined && p.replyOpacity !== undefined) return p.replyOpacity === 1 && driver.waited > 600
        return false
    }
    Connections {
        target: Composer
        function onDraftOpened(json) { test.opened = JSON.parse(json) }
    }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        windows: compose.windowPool
        timeout: 5000
        steps: [
            { what: "the demo receipt is listed", until: () => receiptRow() >= 0,
              then: () => shell.listPane.currentIndex = receiptRow() },
            { what: "the receipt opens", until: () => shell.thread?.subject === test.subject && compose.message >= 0,
              then: () => key(Qt.Key_R) },
            { what: "R opens the reply with the original's files known", until: () => compose.replying && test.rs.originalFiles && settled(),
              then: () => {
                  check(test.rs.kind === "reply" && (test.rs.attachments ?? []).length === 0, "a reply carries no files")
                  editor.forceActiveFocus()
                  type("Hello there")
                  reply.recipientEditor.toInput.forceActiveFocus()
                  type("omar@example.com,")
              } },
            { what: "a recipient added by hand", until: () => test.rs.recipients.some(r => r.email === "omar@example.com"),
              then: () => {
                  test.draftId = test.rs.draftId
                  test.replyEmails = emails(test.rs)
                  click(button(reply, "Forward"))
              } },
            { what: "Forward: the hand-added recipient, Fwd:, the PDF chip and the folded message",
              until: () => test.rs.kind === "forward" && reply.mode === "forward",
              then: () => {
                  check(text(editor) === "Hello there", "the text stays, got " + JSON.stringify(text(editor)))
                  check(emails(test.rs) === "omar@example.com", "only the hand-added recipient, got " + emails(test.rs))
                  check(test.rs.subject === "Fwd: " + test.subject, "Fwd: subject, got " + test.rs.subject)
                  const files = test.rs.attachments ?? []
                  check(files.length === 1 && files[0].forwarded && files[0].name === "receipt-2318-4471.pdf", "the PDF as a chip, got " + JSON.stringify(files))
                  check(reply.attachmentChipAt(0)?.visible, "the chip shows")
                  check(fold(reply)?.text === "Show forwarded message", "the folded forwarded message")
                  check(test.rs.draftId === test.draftId, "the same draft")
                  click(button(reply, "Reply"))
              } },
            { what: "back to Reply: the chip goes, Re: and the reply's recipients again",
              until: () => test.rs.kind === "reply",
              then: () => {
                  check(text(editor) === "Hello there", "the text stays")
                  check((test.rs.attachments ?? []).length === 0, "no forwarded chip in a reply, got " + JSON.stringify(test.rs.attachments))
                  check(test.rs.subject === "Re: " + test.subject, "Re: subject, got " + test.rs.subject)
                  check(emails(test.rs) === test.replyEmails, "the reply's recipients and the hand-added one, got " + emails(test.rs))
                  click(fold(reply))
              } },
            { what: "the reply quote unfolds", until: () => test.rs.quoteInText,
              then: () => {
                  check(text(editor).startsWith("Hello there\n\nOn ") && text(editor).includes(" wrote:"), "the attribution in the text")
                  click(button(reply, "Forward"))
              } },
            { what: "the unfolded quote becomes the forwarded message", until: () => test.rs.kind === "forward" && test.rs.quoteInText,
              then: () => {
                  const t = text(editor)
                  check(t.startsWith("Hello there\n\n---------- Forwarded message ----------"), "the forward block after the text, got " + JSON.stringify(t.slice(0, 80)))
                  check(!t.includes(" wrote:"), "no reply quote left")
                  check(!fold(reply) && !reply.quoteFolded, "nothing folded")
                  check(editor.format.quoteBars.length === 0, "a forward is not a quote block")
                  click(button(reply, "Reply"))
              } },
            { what: "and back to the reply quote", until: () => test.rs.kind === "reply" && test.rs.quoteInText,
              then: () => {
                  const t = text(editor)
                  check(t.startsWith("Hello there\n\nOn ") && t.includes(" wrote:") && !t.includes("Forwarded message"), "the reply quote again, got " + JSON.stringify(t.slice(0, 80)))
                  check(editor.format.quoteBars.length === 1, "in a quote block")
                  // The person trims the quote: it is their text now.
                  editor.remove(editor.length - 1, editor.length)
                  test.trimmed = text(editor)
                  click(button(reply, "Forward"))
              } },
            { what: "an edited quote stays as the person left it", until: () => test.rs.kind === "forward",
              then: () => {
                  check(text(editor) === test.trimmed, "the text is unchanged, got " + JSON.stringify(text(editor).slice(-40)))
                  check(test.rs.quoteInText && !reply.quoteFolded, "no second quote folds under it")
                  // The send choices go with the composition.
                  reply.sendButton.remindDays = 3
                  reply.sendButton.cancelOnReply = true
                  editor.forceActiveFocus()
                  key(Qt.Key_Return, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "a pop out keeps the mode, the text and the send choices", until: () => compose.windows.length === 1 && compose.windows[0].visible,
              then: () => {
                  test.win = compose.windows[0]
                  const form = test.win.form
                  check(form.title === "Forward" && form.modeSwitch.visible && form.mode === "forward", "the window's switch shows Forward, got " + form.title + " / " + form.mode)
                  check(form.modes.map(m => m.value).join() === "reply,forward", "the receipt's modes, got " + form.modes.map(m => m.value))
                  check(text(form.bodyEditor) === test.trimmed, "the text")
                  check(form.sendButton.remindDays === 3 && form.sendButton.cancelOnReply, "the send choices came along")
                  check(!reply.sendButton.reminding, "the reply box let them go")
                  click(button(form.modeSwitch, "Reply"))
              } },
            { what: "Reply in the window: its title, subject and recipients follow", until: () => test.win.state.kind === "reply",
              then: () => {
                  const form = test.win.form
                  check(form.title === "Reply" && form.subject === "Re: " + test.subject, "Reply and Re:, got " + form.title + " / " + form.subject)
                  check(emails(test.win.state) === test.replyEmails, "the reply's recipients, got " + emails(test.win.state))
                  form.subject = "Re: The receipt numbers"
                  click(button(form.modeSwitch, "Forward"))
              } },
            { what: "a subject the person changed keeps its words", until: () => test.win.state.kind === "forward",
              then: () => {
                  check(test.win.form.subject === "Fwd: The receipt numbers", "Fwd: and the person's words, got " + test.win.form.subject)
                  check(test.win.form.title === "Forward", "the title follows")
                  compose.closeWindow(test.win)
              } },
            { what: "closed, the draft keeps the choices", until: () => !test.win.visible && JSON.parse(Composer.draftsJson).some(d => d.id === test.draftId),
              then: () => {
                  compose.toast.close()
                  Composer.openDraft(test.draftId)
              } },
            { what: "the saved draft has them", until: () => test.opened !== null,
              then: () => {
                  check(test.opened.remindDays === 3 && test.opened.cancelOnReply === true, "remind in 3 days and cancel, got " + test.opened.remindDays + " / " + test.opened.cancelOnReply)
                  check(test.opened.kind === "forward" && test.opened.subject === "Fwd: The receipt numbers", "the mode and subject, got " + test.opened.kind + " / " + test.opened.subject)
              } },
            { what: "it opens in its window again", until: () => compose.windows.length === 1 && compose.windows[0].visible,
              then: () => {
                  const form = compose.windows[0].form
                  check(form.sendButton.remindDays === 3 && form.sendButton.cancelOnReply, "the reopened window has the choices")
                  form.discardClicked()
              } },
            { what: "discarded", until: () => compose.windows.length === 0, then: () => compose.toast.close() },
        ]
    }
    property string replyEmails
    property string trimmed
}
