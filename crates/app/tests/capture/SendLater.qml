import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Send later, Send and archive and the shortcut sheet in the demo mail, one state per run:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/SendLater.qml <dir>/<state>-dark-1440x900.png 1440 900
// state: replymenu (the reply's send menu, with Send and archive) | sheetmenu (a new message's
// send menu) | picker (Pick a date and time…) | toast (a reply just scheduled) | scheduled (the
// Scheduled list and reader) | shortcuts (the ? sheet)
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "")
        .match(/^(replymenu|sheetmenu|picker|toast|scheduled|shortcuts)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Settings { id: placement; location: AppInfo.settingsFile; category: "window" }
    Component.onCompleted: {
        look.setValue("mode", test.parts[2])
        look.setValue("theme", "hyperbox")
        placement.setValue("normalBounds", Qt.rect(0, 0, Number(test.parts[3]), Number(test.parts[4])))
        placement.setValue("maximized", false)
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
    function tomorrowAt(hour) {
        const now = new Date()
        return Math.floor(new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, hour, 0).getTime() / 1000)
    }
    readonly property bool sheet: state === "sheetmenu" || state === "picker"
    property double mark: 0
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
                  if (test.state === "scheduled") {
                      for (const [subject, hour] of [["Car for Friday", 8], ["Quarterly numbers", 15]])
                          Composer.send(80 + hour, JSON.stringify({
                              kind: "new", message: -1, account: shell.accounts[0].id, at: test.tomorrowAt(hour),
                              recipients: [{ name: "Lina Haddad", email: "lina@example.com", field: "to", invalid: false }],
                              subject: subject, text: "Booked the car for 10. The driver waits at the north gate."
                          }))
                  } else if (test.state === "shortcuts") {
                      shell.openShortcutSheet()
                  } else if (test.sheet) {
                      shell.compose.newMessage()
                  } else {
                      shell.compose.reply(false)
                  }
              } },
            { what: "the state is set up", until: () => {
                  const flow = test.shell().compose
                  return test.state === "scheduled" ? JSON.parse(Composer.outboxJson).filter(m => m.scheduled).length === 2
                      : test.state === "shortcuts" ? true
                      : test.sheet ? flow.sheet.opened : flow.replying
              }, then: () => {
                  const shell = test.shell()
                  const flow = shell.compose
                  if (test.state === "scheduled") {
                      shell.go(-1, "scheduled", "")
                  } else if (test.sheet) {
                      flow.editRecipients(false, [{ name: "Lina Haddad", email: "lina@example.com", invalid: false }], "to")
                      flow.sheet.subject = "Friday plan"
                      flow.sheet.bodyEditor.forceActiveFocus()
                      flow.sheet.bodyEditor.insert(0, "The car is booked for 10:30. I will send the gate number tomorrow.")
                      flow.sheet.openSendMenu()
                  } else if (test.state !== "shortcuts") {
                      flow.replyEditor.editor.forceActiveFocus()
                      flow.replyEditor.editor.insert(0, "Sounds good. I will be at the gate at 10:30.")
                      flow.replyEditor.openSendMenu()
                  }
                  test.mark = Date.now()
              } },
            { what: "the menu or the next state", until: () => Date.now() - test.mark > 700,
              then: () => {
                  const flow = test.shell().compose
                  if (test.state === "picker") {
                      const m = flow.sheet.sendButton.menu
                      for (let i = 0; i < m.count; i++)
                          if (m.itemAt(i).objectName === "sendLater:pick") m.itemAt(i).triggered()
                      m.close()
                  } else if (test.state === "toast") {
                      const m = flow.replyEditor.sendButton.menu
                      for (let i = 0; i < m.count; i++)
                          if (m.itemAt(i).objectName === "sendLater:tomorrow") m.itemAt(i).triggered()
                      m.close()
                  }
                  test.mark = Date.now()
              } },
            { what: "settled", until: () => Date.now() - test.mark > 1100,
              then: () => test.main.contentItem.grabToImage(r => { r.saveToFile(test.args[2]); Qt.quit() }) }
        ]
    }
}
