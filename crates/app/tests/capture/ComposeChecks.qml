import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The checks before a send, the default reply and Forward as attachment in the demo mail, one
// state per run:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/ComposeChecks.qml <dir>/<state>-dark-1440x900.png 1440 900
// state: check (a new message that mentions a file and has no subject asks first) | bcc (Reply
// all after Bcc asks) | replyall (Reply all is the default reply: the bar under the thread) |
// menu (the message's More menu with Forward as attachment) | forward (the Forward sheet with
// the message as its .eml file)
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "")
        .match(/^(check|bcc|replyall|menu|forward)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Settings { id: placement; location: AppInfo.settingsFile; category: "window" }
    Settings { id: compose; location: AppInfo.settingsFile; category: "compose" }
    Component.onCompleted: {
        look.setValue("mode", test.parts[2])
        look.setValue("theme", "hyperbox")
        compose.setValue("defaultReply", test.state === "replyall" ? "replyAll" : "reply")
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
    function newestCard() {
        const s = shell()
        return find(s.messageStack, c => c.messageId === s.messages[s.messages.length - 1].id)
    }
    property double mark: 0
    function settle() { test.mark = Date.now() }
    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 20000
        steps: [
            { what: "the window is open", until: () => !!test.main && test.main.visible,
              then: () => {
                  test.main.width = Number(test.parts[3])
                  test.main.height = Number(test.parts[4])
              } },
            { what: "the mail is there", until: () => !!test.shell() && !!test.shell().thread && !!test.newestCard(),
              then: () => {
                  const flow = test.shell().compose
                  if (test.state === "check") flow.newMessage()
                  else if (test.state === "bcc") flow.reply(true)
                  else if (test.state === "menu" || test.state === "forward")
                      test.shell().readerActions.showMessage(test.shell().messages[test.shell().messages.length - 1],
                          test.find(test.newestCard(), i => i.text === "More actions"), 0, 28, false, null)
                  test.settle()
              } },
            { what: "the state is set up", until: () => {
                  const flow = test.shell().compose
                  if (test.state === "check") return flow.sheet.opened
                  if (test.state === "bcc") return flow.replying
                  if (test.state === "menu" || test.state === "forward") return test.shell().readerActions.menu.opened
                  return Date.now() - test.mark > 600
              }, then: () => {
                  const flow = test.shell().compose
                  if (test.state === "check") {
                      flow.editRecipients(false, [{ name: "Lina Haddad", email: "lina@example.com", invalid: false }], "to")
                      flow.sheet.bodyEditor.forceActiveFocus()
                      flow.sheet.bodyEditor.insert(0, "Hi Lina,\n\nI attached the plan for Friday.")
                      flow.send(flow.sheetFields())
                  } else if (test.state === "bcc") {
                      flow.replyState = Object.assign({}, flow.replyState, { inBcc: true })
                      flow.replyEditor.editor.forceActiveFocus()
                      flow.replyEditor.editor.insert(0, "Thanks, all.")
                      flow.send(flow.replyFields())
                  } else if (test.state === "forward") {
                      test.shell().readerActions.run("forwardAttached")
                      test.shell().readerActions.menu.close()
                  }
                  test.settle()
              } },
            { what: "it shows", until: () => {
                  const flow = test.shell().compose
                  if (test.state === "check" || test.state === "bcc") return flow.sendCheck.opened
                  if (test.state === "forward") return flow.sheet.opened && (flow.sheetState?.attachments ?? [])[0]?.mimeType === "message/rfc822"
                  return true
              }, then: () => test.settle() },
            { what: "settled", until: () => Date.now() - test.mark > 900,
              then: () => test.main.contentItem.grabToImage(r => { r.saveToFile(test.args[2]); Qt.quit() }) }
        ]
    }
}
