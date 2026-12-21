// serial
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Reply on a message opens the reply box inside that
// message's card, with real clicks and keys. Reply on the middle message of the demo thread, type,
// then Reply on the first message: the box moves there with its text, and the toast offers Undo.
// Ctrl Enter sends the reply to the first message; the box closes, focus goes back to that
// message's Reply button, and the ReplyBar waits until the reply has left. Undo send opens the
// box again, in view with its footer and caret. Mail leaves only to the demo source.
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var compose: shell.compose
    readonly property var reply: compose.replyEditor
    readonly property var toast: compose.toast
    readonly property var outbox: JSON.parse(Composer.outboxJson)
    readonly property var messages: shell.messages
    property real firstId: -1
    property real middleId: -1
    property string middleSender
    property string firstSender

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    TestEvent { id: events }
    function click(item) {
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function type(text) {
        for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1)
    }
    function find(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    function card(id) { return find(shell, i => i.messageId === id && i.replying !== undefined) }
    function replyButton(id) {
        const c = card(id)
        return c ? find(c, i => i.objectName === "messageReplyButton") : null
    }
    // The card whose reply slot holds the box.
    function hostOf(item) {
        for (let p = item.parent; p; p = p.parent)
            if (p.messageId !== undefined && p.replying !== undefined) return p
        return null
    }
    // `rect` of `item` (all of it by default) is inside the reader's visible area.
    function shown(item, rect) {
        const r = rect ?? Qt.rect(0, 0, item.width, item.height)
        const f = shell.readerPane.flickable
        const y = item.mapToItem(f.contentItem, r.x, r.y).y
        return y >= f.contentY - 1 && y + r.height <= f.contentY + f.height + 1
    }
    function replyBar() { return find(shell, i => i.forwardClicked !== undefined && i.name !== undefined) }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the demo thread opens with its three messages", until: () => shell.thread?.subject === "Flight change for Friday" && test.messages.length === 3 && card(test.messages[1].id),
              then: () => {
                  test.firstId = test.messages[0].id
                  test.middleId = test.messages[1].id
                  test.firstSender = test.messages[0].from.split(" ")[0]
                  test.middleSender = test.messages[1].from.split(" ")[0]
                  const middle = card(test.middleId)
                  if (middle.collapsed) click(middle)
              } },
            { what: "the middle message is open", until: () => !card(test.middleId).collapsed && replyButton(test.middleId)?.visible && card(test.middleId).openness === 1,
              then: () => click(replyButton(test.middleId)) },
            { what: "Reply opens the box in the middle message", until: () => compose.replying && compose.replyMessage === test.middleId && card(test.middleId).replyOpacity === 1,
              then: () => {
                  check(hostOf(reply) === card(test.middleId), "the box is inside the middle card")
                  check(card(test.middleId).replying && replyButton(test.middleId).active, "the card's Reply button is active")
                  // The middle message is your own (to Lina): a reply goes to its recipient.
                  check(test.messages[1].from === "You" && reply.to.join() === "Lina Haddad", "the reply to your own message goes to Lina, got " + reply.to.join())
                  check(compose.replyState.subject.startsWith("Re: "), "Re: subject, got " + compose.replyState.subject)
                  check(reply.editor.activeFocus, "the focus is in the body")
                  check(card(test.middleId).replyFocus, "the accent ring goes round the card")
                  check(!replyBar().enabled && replyBar().opacity < 1, "the ReplyBar fades out while the box opens")
                  type("See you then")
              } },
            { what: "the text is typed", until: () => reply.editor.content().text === "See you then",
              then: () => {
                  const first = card(test.firstId)
                  if (first.collapsed) click(first)
              } },
            { what: "the first message is open", until: () => !card(test.firstId).collapsed && replyButton(test.firstId)?.visible && card(test.firstId).openness === 1,
              then: () => click(replyButton(test.firstId)) },
            { what: "a second Reply moves the box with its text", until: () => compose.replyMessage === test.firstId && toast.visible && card(test.firstId).replyOpacity === 1,
              then: () => {
                  check(hostOf(reply) === card(test.firstId), "the box is inside the first card")
                  check(reply.editor.content().text === "See you then", "the text moved with it, got " + reply.editor.content().text)
                  check(reply.to.join() === test.messages[0].from, "the reply goes to the first message's sender, got " + reply.to.join())
                  check(!card(test.middleId).replying, "the middle card has no box")
                  check(toast.message === "Reply moved to " + test.firstSender + "’s message" && toast.action === "Undo", "the toast offers Undo, got " + toast.message)
                  check(reply.editor.activeFocus, "the focus stays in the text")
                  events.keyClick(Qt.Key_Return, Qt.ControlModifier, -1)
              } },
            { what: "Ctrl Enter sends the reply to the first message", until: () => !compose.replying && test.outbox.length === 1,
              then: () => {
                  const m = test.outbox[0]
                  check(compose.sends.recordOf(m.id)?.replyTo === test.firstId, "it answers the first message (its In-Reply-To and quote)")
                  check(m.to.join() === test.messages[0].from, "sent to the first sender, got " + m.to.join())
              } },
            { what: "the box fades and collapses; focus goes back to the Reply button", until: () => card(test.firstId).replySpace === 0,
              then: () => {
                  check(test.Window.activeFocusItem === replyButton(test.firstId), "the first message's Reply button has the focus")
                  check(!replyBar().visible && compose.sends.holdsReplyBar(shell.currentThread), "the ReplyBar waits while the reply counts down")
                  check(!replyButton(test.firstId).active, "the Reply button is not active")
                  compose.undo(test.outbox[0].id)
              } },
            { what: "Undo send opens the box again in the same message", until: () => compose.replying && test.outbox.length === 0,
              then: () => {
                  check(compose.replyMessage === test.firstId, "in the first message")
                  check(reply.editor.content().text === "See you then", "with its text, got " + reply.editor.content().text)
              } },
            { what: "the restored box scrolls into view with its footer and caret",
              until: () => reply.editor.activeFocus && shown(reply.sendButton) && shown(reply.editor, reply.editor.cursorRectangle),
              then: () => events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1) },
            { what: "Esc leaves a draft line in the card", until: () => !compose.replying && compose.replyLine?.message === test.firstId,
              then: () => {
                  check(!replyBar().enabled, "the ReplyBar does not come back while a draft exists")
                  check(hostOf(reply) === null, "the box left the card for its line")
                  const line = find(card(test.firstId), i => i.discardClicked !== undefined && i.who !== undefined)
                  check(line?.visible && line.who === "to " + test.messages[0].from, "the line names the recipient, got " + line?.who)
                  check(find(line, i => i.text === "Draft" && i.tone === "accent")?.visible, "the line shows the Draft badge")
                  // Its server copy in the thread shows once, as this line (artboard ThreadDraft).
                  const key = String(compose.closedReply?.draftId ?? "")
                  check(key !== "" && compose.coversDraft({ draft: true, draft_key: key }), "the line covers its server copy")
                  check(!compose.coversDraft({ draft: true, draft_key: "another-draft" }), "a draft of no line stays a card")
                  check(!compose.coversDraft({ draft: false, draft_key: key }), "a message that is no draft always shows")
                  check(test.Window.activeFocusItem === replyButton(test.firstId), "focus goes to the Reply button")
                  click(line)
              } },
            { what: "a click on the line opens the box again", until: () => compose.replying && compose.replyMessage === test.firstId,
              then: () => {
                  check(reply.editor.content().text === "See you then", "with its text")
                  reply.discardClicked()
              } },
            { what: "Discard closes it", until: () => !compose.replying && card(test.firstId).replySpace === 0 && compose.replyLine === null },
            { what: "the toast closes", then: () => toast.close() },
            { what: "the toast is closed", until: () => !toast.visible },
        ]
    }
}
