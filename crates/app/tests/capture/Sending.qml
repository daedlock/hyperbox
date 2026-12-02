import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// From and signatures in the composer, in the demo mail: the Gmail account gets a name, an alias
// and a signature for each address first. One state per run:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/Sending.qml <dir>/<state>-dark-1440x900.png 1440 900
// state: sheet (a new message with its signature, the From list open) | reply (the inline reply
// with its From line, the alias chosen)
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "")
        .match(/^(sheet|reply)-(dark|light)-(\d+)x(\d+)$/)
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
    function gmail() { return JSON.parse(MailService.accountsJson).find(a => a.address === "hossam@example.com") }
    property int updates: 0
    Connections {
        target: test.main ? MailService : null
        function onAccountUpdated() { test.updates += 1 }
    }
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
            { what: "the mail is there", until: () => !!test.shell() && !!test.shell().thread && !!test.gmail(),
              then: () => {
                  const id = test.gmail().id
                  const on = { forNew: true, forReplies: true, aboveQuote: true }
                  MailService.setSenderName(id, "Hossam Ahmed")
                  MailService.saveIdentity(id, "help@example.com", "Hyperbox help")
                  MailService.saveSignature(id, "hossam@example.com", JSON.stringify(Object.assign({ html: "<p><b>Hossam Ahmed</b></p><p>Product, Hyperbox</p>" }, on)))
                  MailService.saveSignature(id, "help@example.com", JSON.stringify(Object.assign({ html: "<p><b>Hyperbox help</b></p><p>We answer within a day.</p>" }, on)))
              } },
            { what: "saved", until: () => test.updates >= 4,
              then: () => {
                  const flow = test.shell().compose
                  if (test.state === "sheet") flow.newMessage()
                  else flow.reply(false)
              } },
            { what: "the composer is open", until: () => {
                  const flow = test.shell().compose
                  return test.state === "sheet" ? flow.sheet.opened : flow.replying
              }, then: () => {
                  const flow = test.shell().compose
                  if (test.state === "sheet") {
                      flow.editRecipients(false, [{ name: "Lina Haddad", email: "lina@example.com", invalid: false }], "to")
                      flow.sheet.subject = "Friday plan"
                      flow.sheet.bodyEditor.insert(0, "See you at 8.")
                      flow.sheet.fromSelect.openList()
                  } else {
                      flow.replyEditor.editor.insert(0, "Sure, 10:30 works.")
                      flow.chooseFrom(true, "help@example.com")
                      flow.replyEditor.editor.forceActiveFocus()
                  }
                  test.mark = Date.now()
              } },
            { what: "settled", until: () => Date.now() - test.mark > 900,
              then: () => test.main.contentItem.grabToImage(r => { r.saveToFile(test.args[2]); Qt.quit() }) }
        ]
    }
}
