import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. The Send menu on the mail engine (demo), with real keys and
// clicks: Ctrl Alt Enter sends a reply and archives its thread, and Z (Undo send) brings both back,
// the box scrolled into view with its footer and caret;
// "Send later…" in the More menu opens the send menu; Ctrl Shift L and "Tomorrow morning"
// schedule the reply, which waits in Scheduled (not in the
// Outbox, and the quit warning leaves it out); Scheduled lists it with its time, its reader says
// that Hyperbox sends it when it is open, "Change time" moves it, "Edit" takes it back to a draft
// and "Send now" sends it. Undo send Off sends at once, with a toast and no countdown.
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var compose: shell.compose
    readonly property var toast: compose.toast
    readonly property var reply: compose.replyEditor
    readonly property var outbox: JSON.parse(Composer.outboxJson)
    readonly property var scheduled: outbox.filter(m => m.scheduled)
    // Tomorrow at 08:00 and at 09:15, in Unix seconds.
    function tomorrowAt(hour, minute) {
        const now = new Date()
        return Math.floor(new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, hour, minute).getTime() / 1000)
    }

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function key(k, modifiers) {
        events.keyClick(k, modifiers ?? Qt.NoModifier, -1)
    }
    // The first visible control under `item` whose text or accessible name is `text`.
    function control(item, text) {
        for (const c of item.children) {
            if (!c.visible || c.opacity === 0) continue
            if ((c.text === text || c.Accessible.name === text) && c.clicked !== undefined) return c
            const found = control(c, text)
            if (found) return found
        }
        return null
    }
    function named(item, name) {
        for (const c of item.children) {
            if (c.objectName === name) return c
            const found = named(c, name)
            if (found) return found
        }
        return null
    }
    function click(item) {
        check(item !== null && item !== undefined, "a control to click")
        if (item) Scroll.reveal(item)
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    // `rect` of `item` (all of it by default) is inside the reader's visible area.
    function shown(item, rect) {
        const r = rect ?? Qt.rect(0, 0, item.width, item.height)
        const f = shell.readerPane.flickable
        const y = item.mapToItem(f.contentItem, r.x, r.y).y
        return y >= f.contentY - 1 && y + r.height <= f.contentY + f.height + 1
    }
    // The restored reply shows its footer and its caret.
    function replyShown() {
        return compose.replying && reply.editor.activeFocus && shown(reply.sendButton)
            && shown(reply.editor, reply.editor.cursorRectangle)
    }
    function menuItem(name) {
        const m = reply.sendButton.menu
        for (let i = 0; i < m.count; i++)
            if (m.itemAt(i).objectName === name) return m.itemAt(i)
        return null
    }
    TestEvent { id: events }

    QtObject {
        id: fakeWindow
        property int closed: 0
        signal closing(var close)
        function close() { closed += 1 }
    }
    QtObject {
        id: closeEvent
        property bool accepted: true
    }
    // The file the composer reads Undo send from at each send.
    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }

    Item {
        width: 1280
        height: 800
        AppShell {
            id: shell
            anchors.fill: parent
            Component.onCompleted: sidebarExpanded = true
        }
    }
    Component.onCompleted: shell.compose.window = fakeWindow

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the first thread opens", until: () => shell.thread && shell.thread.subject === "Flight change for Friday" && shell.threads.threadCount === 16,
              then: () => key(Qt.Key_R) },
            { what: "R opens the reply, which can send and archive", until: () => compose.replying && reply.canSendAndArchive,
              then: () => {
                  reply.editor.insert(0, "See you then.")
                  key(Qt.Key_Return, Qt.ControlModifier | Qt.AltModifier)
              } },
            { what: "Ctrl Alt Enter sends the reply and archives the thread",
              until: () => !compose.replying && test.outbox.length === 1 && shell.threads.threadCount === 15,
              then: () => {
                  check(toast.visible && toast.countdown && toast.action === "Undo", "the undo toast counts down")
                  check(toast.message === "Sending “Re: Flight change for Friday”", "the toast names the reply, got " + toast.message)
                  key(Qt.Key_Z)
              } },
            { what: "Z takes the reply back and the thread returns to the inbox",
              until: () => compose.replying && test.outbox.length === 0 && shell.threads.threadCount === 16,
              then: () => check(reply.editor.getText(0, reply.editor.length) === "See you then.", "the text is back") },
            { what: "the restored reply scrolls into view with its footer and caret", until: () => test.replyShown(),
              then: () => test.click(test.named(reply, "replyMore")) },
            { what: "the More menu opens", until: () => compose.bookingMenu().visibleMenu,
              then: () => {
                  const menu = compose.bookingMenu()
                  const open = menu.onMenu.visible ? menu.onMenu : menu.offMenu
                  let later = null
                  for (let i = 0; i < open.count; i++)
                      if (open.itemAt(i).text === "Send later…") later = open.itemAt(i)
                  check(later?.visible === true, "the More menu has Send later…")
                  test.click(later)
              } },
            { what: "Send later… in More opens the send menu", until: () => !compose.bookingMenu().visibleMenu && reply.sendButton.menuOpen && reply.sendButton.menu.opened,
              then: () => key(Qt.Key_Escape) },
            { what: "Esc closes it", until: () => !reply.sendButton.menuOpen,
              then: () => {
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_L, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "Ctrl Shift L opens the send menu", until: () => reply.sendButton.menuOpen && reply.sendButton.menu.opened,
              then: () => {
                  check(test.menuItem("sendAndArchive").visible, "Send and archive is in a reply's menu")
                  test.click(test.menuItem("sendLater:tomorrow"))
              } },
            { what: "Tomorrow morning schedules the reply", until: () => !compose.replying && test.scheduled.length === 1,
              then: () => {
                  check(test.scheduled[0].sendAt === test.tomorrowAt(8, 0), "it leaves tomorrow at 08:00")
                  check(toast.visible && toast.message === "Hyperbox sends it tomorrow at 08:00 when it is open", "the toast says when, got " + toast.message)
                  check(!toast.countdown && toast.action === "Undo", "no countdown; Undo")
                  check(shell.threads.threadCount === 16, "a plain send later does not archive")
              } },
            { what: "the sidebar shows Scheduled, and no Outbox", until: () => test.control(shell, "Scheduled") !== null,
              then: () => {
                  check(test.control(shell, "Scheduled").count === 1, "Scheduled counts 1")
                  check(test.control(shell, "Outbox") === null, "the Outbox is empty: scheduled mail is not in it")
                  closeEvent.accepted = true
                  fakeWindow.closing(closeEvent)
                  check(closeEvent.accepted && !compose.quitDialog.visible, "scheduled mail does not stop a quit")
                  toast.close()
                  test.click(test.control(shell, "Scheduled"))
              } },
            { what: "Scheduled lists it and its reader says when", until: () => shell.scheduledView && shell.listPane.listView.count === 1 && shell.outboxReader.body !== null,
              then: () => {
                  const row = shell.listPane.listView.itemAtIndex(0)
                  check(row.subject === "Re: Flight change for Friday", "the row, got " + row.subject)
                  check(row.time === Format.sendTime(test.tomorrowAt(8, 0), true), "the time column says when, got " + row.time)
                  check(shell.listPane.title === "Scheduled" && shell.listPane.footerEnd === "1 scheduled", "title and footer, got " + shell.listPane.title + " / " + shell.listPane.footerEnd)
                  const banner = test.named(shell.outboxReader, "scheduledBanner")
                  check(banner && banner.visible && banner.text.startsWith("Hyperbox sends this message tomorrow at 08:00 when it is open."),
                        "the banner says when, and that Hyperbox must be open; got " + banner?.text)
                  for (const name of ["Send now", "Change time", "Edit"])
                      check(test.control(shell.outboxReader, name) !== null, name + " is in the toolbar")
                  test.click(test.control(shell.outboxReader, "Change time"))
              } },
            { what: "Change time opens the picker on the send time",
              until: () => shell.outboxReader.picker?.opened === true,
              then: () => {
                  const picker = shell.outboxReader.picker
                  check(picker.minutes === 8 * 60, "it starts on the send time, got " + picker.minutes)
                  picker.setTime(9 * 60 + 15)
                  picker.schedule()
              } },
            { what: "the new time is kept", until: () => test.scheduled.length === 1 && test.scheduled[0].sendAt === test.tomorrowAt(9, 15),
              then: () => test.click(test.control(shell.outboxReader, "Edit")) },
            { what: "Edit takes it back to a draft; Scheduled closes and leaves the sidebar",
              until: () => (compose.replying || compose.sheet.opened) && test.outbox.length === 0 && !shell.scheduledView
                  && test.control(shell, "Scheduled") === null,
              then: () => {
                  if (compose.sheet.opened) compose.sheet.discardClicked()
                  else compose.closeReply()
              } },
            { what: "the draft closes", until: () => !compose.sheet.visible && !compose.replying,
              then: () => {
                  toast.close()
                  Composer.send(71, JSON.stringify({
                      kind: "new", message: -1, account: shell.accounts[0].id, at: test.tomorrowAt(8, 0),
                      recipients: [{ name: "Lina Haddad", email: "lina@example.com", field: "to", invalid: false }],
                      subject: "Car for Friday", text: "Booked the car for 10."
                  }))
              } },
            { what: "the next one is scheduled", until: () => test.scheduled.length === 1 && test.control(shell, "Scheduled") !== null,
              then: () => test.click(test.control(shell, "Scheduled")) },
            { what: "its reader opens", until: () => shell.scheduledView && shell.outboxReader.body !== null,
              then: () => test.click(test.control(shell.outboxReader, "Send now")) },
            { what: "Send now sends it", until: () => test.outbox.length === 0 && !shell.scheduledView,
              then: () => {
                  check(toast.message === "Sending “Car for Friday”", "the toast, got " + toast.message)
                  composeFile.setValue("undoSend", 0)
                  shell.go(-1, "inbox", "")
              } },
            { what: "back in the inbox", until: () => shell.thread && shell.thread.subject === "Flight change for Friday",
              then: () => key(Qt.Key_R) },
            { what: "a reply again", until: () => compose.replying,
              then: () => {
                  reply.editor.insert(0, "Right away.")
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "Undo send Off: a toast with no countdown, and the reply leaves at once",
              until: () => !compose.replying && toast.visible && toast.message.startsWith("Sending"),
              then: () => {
                  check(!toast.countdown && toast.action === "", "no countdown and no Undo, got countdown " + toast.countdown + ", action " + toast.action)
              } },
            { what: "the Outbox empties", until: () => test.outbox.length === 0,
              then: () => {
                  composeFile.setValue("undoSend", 10)
                  Composer.setUndoWindow(10)
                  toast.close()
              } },
        ]
    }
}
