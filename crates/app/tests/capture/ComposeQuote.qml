import QtCore
import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The quote, images and window toasts of the composer in the demo mail, one state per run:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/ComposeQuote.qml <dir>/<state>-dark-1280x900.png 1280 900
// state: fold (a reply with its quote folded, "•••") | quote (the quote unfolded in the text) |
// forward (a forward, its message folded) | image (a new message with an image, its menu open) |
// sent (a compose window after a send, with its own "Sending" toast)
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "")
        .match(/^(fold|quote|forward|image|sent)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    readonly property url wide: Qt.resolvedUrl("../../../ui/tests/fixtures/wide-image.png")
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
    readonly property var flow: shell()?.compose ?? null
    readonly property var reply: flow?.replyEditor ?? null
    function save(window) {
        test.flow.quitting = true
        window.contentItem.grabToImage(r => {
            r.saveToFile(test.args[2])
            for (const w of test.flow.windows.slice()) test.flow.releaseWindow(w)
            for (const w of test.flow.windowPool) { w.sentOutbox = -1; w.state = null; w.hide() }
            Qt.quit()
        })
    }
    property bool sent: false
    StepDriver {
        windows: test.main ? [test.main].concat(test.flow?.windowPool ?? []) : []
        timeout: 20000
        steps: [
            { what: "the window is open", until: () => !!test.main && test.main.visible,
              then: () => {
                  test.main.width = Number(test.parts[3])
                  test.main.height = Number(test.parts[4])
              } },
            { what: "the mail is there", until: () => !!test.shell() && !!test.shell().thread,
              then: () => {
                  if (test.state === "image") test.flow.newMessage()
                  else if (test.state === "sent") test.flow.reply(false)
                  else test.flow.open(test.state === "forward" ? "forward" : "reply", test.flow.message)
              } },
            { what: "the composer is open", until: () => test.state === "image" ? test.flow.sheet.opened : test.flow.replying,
              then: () => {
                  if (test.state === "image") {
                      test.flow.editRecipients(false, [{ name: "Lina Haddad", email: "lina@example.com", invalid: false }], "to")
                      test.flow.sheet.subject = "The new gate"
                      test.flow.sheet.bodyEditor.load("<p>Here is the board at the airport:</p><p style=\"-qt-paragraph-type:empty;\"><br></p>", "")
                      test.flow.addImages(false, [test.wide], test.flow.sheet.bodyEditor.length)
                      return
                  }
                  test.reply.editor.load("<p>Sounds good, <b>Friday</b> it is.</p>", "")
                  if (test.state === "quote") test.flow.openQuote(true)
                  if (test.state === "sent") {
                      test.flow.popOut(test.reply)
                  }
              } },
            { what: "the state shows", until: () => {
                  if (test.state === "image") return test.flow.sheet.bodyEditor.format.imageAt(test.flow.sheet.bodyEditor.length - 1).width > 100
                  if (test.state === "quote") return !!test.flow.replyState?.quoteInText
                  if (test.state === "sent") return test.flow.windows.length === 1 && test.flow.windows[0].visible
                  return true
              }, then: () => {
                  if (test.state === "image") {
                      const editor = test.flow.sheet.bodyEditor
                      editor.openImageMenu(editor.format.imageAt(editor.length - 1), false)
                  }
                  if (test.state === "sent") test.flow.send(test.flow.fieldsOf(test.flow.windows[0]))
              } },
            { what: "it settles", until: () => {
                  if (test.state === "image") return !!test.flow.sheet.bodyEditor.imageMenu.item?.opened
                  if (test.state === "sent") return test.flow.windowPool.some(w => w.sentOutbox >= 0 && w.toast.opened)
                  return true
              } },
            { what: "the motion ends", until: () => driver.waited > 900, layout: false,
              then: () => test.save(test.state === "sent" ? test.flow.windowPool.find(w => w.sentOutbox >= 0) : test.main) },
        ]
        id: driver
    }
}
