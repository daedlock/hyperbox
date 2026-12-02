import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Replies to sent mail and addresses outside my domains in the demo mail, one state per run:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/Reminders.qml <dir>/<state>-dark-1440x900.png 1440 900
// state: menu (a reply's send menu with "Cancel if someone replies" and "In 3 days" on) |
// button (the "Remind in 3 days" button before Send) | noreply (a fired reminder: the thread on
// top of the Inbox and its reader) | chips (a new message to an address outside my domains) |
// check (the checks before a send count it) | settings (Settings › Appearance › Compose)
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "")
        .match(/^(menu|button|noreply|chips|check|settings)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Settings { id: placement; location: AppInfo.settingsFile; category: "window" }
    Settings { id: compose; location: AppInfo.settingsFile; category: "compose" }
    Component.onCompleted: {
        look.setValue("mode", test.parts[2])
        look.setValue("theme", "hyperbox")
        placement.setValue("normalBounds", Qt.rect(0, 0, Number(test.parts[3]), Number(test.parts[4])))
        placement.setValue("maximized", false)
        const marking = ["chips", "check", "settings"].includes(test.state)
        compose.setValue("markExternal", marking)
        compose.setValue("internalDomains", "")
        compose.setValue("undoSend", test.state === "noreply" ? 0 : 10)
        look.sync()
        loader.active = true
    }
    Loader { id: loader; active: false; sourceComponent: Main { width: Number(test.parts[3]); height: Number(test.parts[4]) } }
    readonly property var main: loader.item
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const c of item.children ?? []) { const hit = find(c, match); if (hit) return hit }
        return null
    }
    function shell() { return find(main.contentItem, i => i.compose !== undefined && i.go !== undefined) }
    property double mark: 0
    property real chosen: -1
    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 20000
        steps: [
            { what: "the window is open", until: () => !!test.main && test.main.visible,
              then: () => {
                  test.main.width = Number(test.parts[3])
                  test.main.height = Number(test.parts[4])
              } },
            { what: "the mail is there", until: () => !!test.shell() && !!test.shell().thread,
              then: () => {
                  const shell = test.shell()
                  const flow = shell.compose
                  if (test.state === "settings") {
                      test.main.openSettingsSection(qsTr("Appearance"))
                  } else if (test.state === "chips" || test.state === "check") {
                      flow.newMessage()
                  } else if (test.state === "noreply") {
                      // A reply to the third thread whose reminder is due at once.
                      const list = shell.listPane.listView
                      test.chosen = list.itemAtIndex(2).model.threadId
                      shell.go(-1, "inbox", "")
                      Composer.setUndoWindow(0)
                      list.currentIndex = 2
                  } else {
                      flow.reply(false)
                  }
                  test.mark = Date.now()
              } },
            { what: "the state is set up", until: () => {
                  if (test.state === "settings")
                      return !!test.find(test.main.contentItem, i => i.objectName === "markExternalSwitch")
                  const flow = test.shell().compose
                  return test.state === "noreply" ? test.shell().currentThread === test.chosen && test.shell().thread !== null
                      : test.state === "chips" || test.state === "check" ? flow.sheet.opened : flow.replying
              }, then: () => {
                  test.mark = Date.now()
                  if (test.state === "settings") {
                      Scroll.reveal(test.find(test.main.contentItem, i => i.objectName === "internalDomainsField"))
                      return
                  }
                  const shell = test.shell()
                  const flow = shell.compose
                  if (test.state === "noreply") {
                      flow.reply(false)
                  } else if (test.state === "chips" || test.state === "check") {
                      flow.editRecipients(false, [{ name: "Lina Haddad", email: "lina@example.com", invalid: false },
                                                  { name: "Sam Okafor", email: "sam@partner.example", invalid: false }], "to")
                      flow.sheet.subject = "Friday plan"
                      flow.sheet.bodyEditor.forceActiveFocus()
                      flow.sheet.bodyEditor.insert(0, "The car is booked for 10:30. I will send the gate number tomorrow.")
                      if (test.state === "check") flow.send(flow.sheetFields())
                  } else {
                      const button = flow.replyEditor.sendButton
                      button.remindDays = 3
                      flow.replyEditor.editor.forceActiveFocus()
                      flow.replyEditor.editor.insert(0, "Sounds good. I will be at the gate at 10:30.")
                      if (test.state === "menu") {
                          button.cancelOnReply = true
                          flow.replyEditor.openSendMenu()
                      }
                  }
                  test.mark = Date.now()
              } },
            { what: "the reminder is sent", until: () => test.state !== "noreply" || test.shell().compose.replying,
              then: () => {
                  if (test.state !== "noreply") return
                  const flow = test.shell().compose
                  flow.replyEditor.editor.insert(0, "Any news on the gate?")
                  flow.replyEditor.sendButton.remindDate = new Date(Date.now() + 1000)
                  flow.send(flow.replyFields())
                  test.mark = Date.now()
              } },
            { what: "its time passes", until: () => (test.state !== "noreply" && test.state !== "settings") || Date.now() - test.mark > 1600,
              then: () => {
                  if (test.state === "noreply") MailService.retry()
                  // The page has its full height now: the Compose group's end shows.
                  if (test.state === "settings")
                      Scroll.reveal(test.find(test.main.contentItem, i => i.objectName === "internalDomainsField"))
              } },
            { what: "the reminder fired", until: () => test.state !== "noreply"
                  || test.shell().listPane.listView.itemAtIndex(0)?.status === "noReply",
              then: () => {
                  if (test.state === "noreply") test.shell().listPane.listView.currentIndex = 0
                  test.mark = Date.now()
              } },
            { what: "settled", until: () => Date.now() - test.mark > 1200 && (test.state !== "noreply" || test.shell().thread?.noReply === true),
              then: () => test.main.contentItem.grabToImage(r => { r.saveToFile(test.args[2]); Qt.quit() }) }
        ]
    }
}
