import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Replies to sent mail and addresses outside my domains, on the
// mail engine (demo), with real keys and clicks:
// - A reply to the third thread with "Remind me if no reply" (In 1 day in the send menu, then a
//   time a second away, as if picked) leaves with Ctrl Enter. After the next sync the engine
//   fires the reminder: the thread is on top of the Inbox with "No reply yet", not unread, and
//   its reader shows the badge. E (archive) ends the reminder.
// - "Cancel if someone replies" in a reply's send menu goes with Send later only, and the toast
//   says which draft went back and who replied.
// - With "Mark addresses outside my domains" on, a chip at another domain shows the warning
//   tone and the checks before a send count it; off, neither does.
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var compose: shell.compose
    readonly property var sheet: compose.sheet
    readonly property var reply: compose.replyEditor
    readonly property var dialog: compose.sendCheck
    readonly property var list: shell.listPane.listView
    readonly property var outbox: JSON.parse(Composer.outboxJson)
    property real chosen: -1
    property real sentAt: 0

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    TestEvent { id: events }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function find(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    function click(item) {
        check(item !== null && item !== undefined, "a control to click")
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function menuItem(name) {
        const m = reply.sendButton.menu
        for (let i = 0; i < m.count; i++)
            if (m.itemAt(i).objectName === name) return m.itemAt(i)
        return null
    }
    function row(i) { return list.itemAtIndex(i) }
    function chip(name) { return find(sheet.recipientEditor, c => c.name === name && c.external !== undefined) }

    QtObject { id: fakeWindow; signal closing(var close); function close() {} }
    // The file the composer reads Undo send from at each send.
    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }
    Component.onCompleted: {
        shell.compose.window = fakeWindow
        composeFile.setValue("undoSend", 0)
    }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the inbox shows", until: () => shell.thread !== null && list.count > 3,
              then: () => test.click(test.row(2)) },
            { what: "the third thread opens", until: () => shell.thread !== null && shell.currentThread === list.itemAtIndex(2).model.threadId,
              then: () => {
                  test.chosen = shell.currentThread
                  check(!test.row(2).unread, "the demo thread is read")
                  key(Qt.Key_R)
              } },
            { what: "R opens the reply", until: () => compose.replying,
              then: () => {
                  reply.editor.insert(0, "Any news?")
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_L, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "Ctrl Shift L opens the send menu", until: () => reply.sendButton.menuOpen && reply.sendButton.menu.opened,
              then: () => {
                  check(test.menuItem("cancelOnReply").visible, "a reply offers Cancel if someone replies")
                  test.click(test.menuItem("remind:1"))
              } },
            { what: "In 1 day is chosen", until: () => !reply.sendButton.menuOpen && reply.sendButton.reminding,
              then: () => {
                  const watch = compose.watchOf(reply.sendButton, null)
                  check(watch.remindAt === Math.floor(reply.sendButton.remindFor(null).getTime() / 1000) && !watch.cancelOnReply,
                        "the send carries the reminder; got " + JSON.stringify(watch))
                  // As if picked: a second away, so the test sees it fire.
                  reply.sendButton.remindDate = new Date(Date.now() + 1000)
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "Ctrl Enter sends it at once (Undo send off)", until: () => !compose.replying && test.outbox.length === 0,
              then: () => {
                  check(!reply.sendButton.reminding, "the reply's choices reset after the send")
                  test.sentAt = Date.now()
              } },
            { what: "its time passes", until: () => Date.now() > test.sentAt + 1500,
              then: () => MailService.retry() },
            { what: "after a sync the thread is on top with No reply yet",
              until: () => test.row(0)?.model.threadId === test.chosen && test.row(0).status === "noReply",
              then: () => {
                  check(!test.row(0).unread, "not marked unread")
                  check(test.find(test.row(0), c => c.objectName === "noReplyStatus") !== null, "the row shows No reply yet")
                  test.click(test.row(0))
              } },
            { what: "its reader shows the badge", until: () => shell.thread?.noReply === true,
              then: () => {
                  const badge = test.find(shell, c => c.objectName === "noReplyBadge" && c.visible)
                  check(badge?.visible === true && badge.text === "No reply yet", "the badge in the header")
                  key(Qt.Key_E)
              } },
            { what: "E archives it and the reminder ends", until: () => {
                  for (let i = 0; i < list.count; i++)
                      if (test.row(i)?.status === "noReply") return false
                  return test.row(0)?.model.threadId !== test.chosen
              },
              then: () => {
                  compose.toast.close()
                  key(Qt.Key_R)
              } },
            { what: "a reply again", until: () => compose.replying,
              then: () => {
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_L, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "the send menu opens", until: () => reply.sendButton.menuOpen && reply.sendButton.menu.opened,
              then: () => test.click(test.menuItem("cancelOnReply")) },
            { what: "Cancel if someone replies is on", until: () => !reply.sendButton.menuOpen && reply.sendButton.cancelOnReply,
              then: () => {
                  check(compose.watchOf(reply.sendButton, new Date(Date.now() + 3600000)).cancelOnReply, "a send later carries it")
                  check(!compose.watchOf(reply.sendButton, null).cancelOnReply, "a send now does not")
                  reply.editor.insert(0, "Any news?")
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_L, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "the send menu opens again", until: () => reply.sendButton.menuOpen && reply.sendButton.menu.opened,
              then: () => test.click(test.menuItem("sendLater:tomorrow")) },
            { what: "the scheduled reply waits with its watch", until: () => !compose.replying && test.outbox.some(m => m.scheduled),
              then: () => {
                  const row = test.outbox.find(m => m.scheduled)
                  check(row.cancelOnReply === true, "the Outbox row says it cancels, got " + JSON.stringify(row))
                  compose.toast.close()
                  Composer.undo(row.id)
              } },
            { what: "Undo brings the reply back with its choice", until: () => compose.replying && test.outbox.length === 0,
              then: () => {
                  check(reply.sendButton.cancelOnReply, "Cancel if someone replies is still on")
                  reply.discardClicked()
              } },
            { what: "the reply is discarded", until: () => !compose.replying,
              then: () => {
                  check(!reply.sendButton.cancelOnReply, "its choice goes with it")
                  compose.toast.close()
              } },
            { what: "the toast closes", until: () => !compose.toast.visible,
              // The engine found a reply first and took the scheduled reply back.
              then: () => Composer.repliedFirst(9999, "Re: Gate", "Lina Haddad") },
            { what: "the toast says which draft and who", until: () => compose.toast.visible,
              then: () => {
                  check(compose.toast.message === "“Re: Gate” went back to Drafts: Lina Haddad replied", "got " + compose.toast.message)
                  compose.toast.close()
                  shell.markExternal = true
                  key(Qt.Key_C)
              } },
            { what: "C opens the sheet", until: () => sheet.opened,
              then: () => {
                  check(JSON.stringify(compose.internalDomains) === JSON.stringify(["example.com", "example.net", "example.org"]),
                        "the default domains are the accounts'; got " + JSON.stringify(compose.internalDomains))
                  sheet.recipientText = "lina@example.com, alex@partner.example"
                  key(Qt.Key_Comma)
              } },
            { what: "two chips, one outside", until: () => sheet.recipients.length === 2 && test.chip("alex@partner.example") !== null,
              then: () => {
                  check(test.chip("alex@partner.example").external, "alex is outside")
                  check(!test.chip("lina@example.com").external, "lina is inside")
                  sheet.subject = "Plan"
                  sheet.bodyEditor.forceActiveFocus()
                  sheet.bodyEditor.insert(0, "See you at 10.")
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "the checks count the outsider", until: () => dialog.opened,
              then: () => {
                  check(JSON.stringify(dialog.details) === JSON.stringify(["1 person is outside example.com, example.net or example.org."]),
                        "got " + JSON.stringify(dialog.details))
                  key(Qt.Key_Escape)
              } },
            { what: "back to the sheet", until: () => !dialog.visible,
              then: () => {
                  shell.markExternal = false
                  check(!test.chip("alex@partner.example").external, "off: no warning tone")
                  sheet.bodyEditor.forceActiveFocus()
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "off: it sends with no question", until: () => !sheet.visible && !dialog.visible,
              then: () => {
                  composeFile.setValue("undoSend", 10)
                  Composer.setUndoWindow(10)
                  compose.toast.close()
              } },
        ]
    }
}
