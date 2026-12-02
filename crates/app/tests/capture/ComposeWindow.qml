import QtCore
import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Compose windows in the demo mail, one state per run:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/ComposeWindow.qml <dir>/<state>-dark-1280x800.png 1280 800
// state: sheet (the sheet with its pop-out button) | window (a new message popped out, at its
// 720 × 640) | empty (a new, empty message in a window) | reply (a reply popped out of the reader)
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "")
        .match(/^(sheet|window|empty|reply)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    readonly property string sample: "<p>Hi Lina,</p><p style=\"-qt-paragraph-type:empty;\"><br></p>"
        + "<p>The plan for <b>Friday</b> moved. See <a href=\"https://example.com/plan\">the new plan</a>:</p>"
        + "<ul style=\"-qt-list-indent:1;list-style-type:disc\"><li>Taxi at 07:30</li><li>Gate at 08:15</li></ul>"
        + "<p>Hossam</p>"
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
    function fill(editor) {
        flow.editRecipients(false, [{ name: "Lina Haddad", email: "lina@example.com", invalid: false }], "to")
        flow.sheet.subject = "Friday plan"
        editor.load(test.sample, "")
    }
    // An open compose window keeps Hyperbox open: it goes first.
    function save(window) {
        window.contentItem.grabToImage(r => {
            r.saveToFile(test.args[2])
            for (const w of test.flow.windows.slice()) test.flow.releaseWindow(w)
            Qt.quit()
        })
    }
    StepDriver {
        windows: test.main ? [test.main].concat(test.flow?.windows ?? []) : []
        timeout: 20000
        steps: [
            { what: "the window is open", until: () => !!test.main && test.main.visible,
              then: () => {
                  test.main.width = Number(test.parts[3])
                  test.main.height = Number(test.parts[4])
              } },
            { what: "the mail is there", until: () => !!test.shell() && !!test.shell().thread,
              then: () => test.state === "reply" ? test.flow.reply(false) : test.flow.newMessage() },
            { what: "the composer is open", until: () => test.state === "reply" ? test.flow.replying : test.flow.sheet.opened,
              then: () => {
                  if (test.state === "reply") {
                      test.flow.replyEditor.editor.load("<p>Sounds good, <b>Friday</b> it is.</p>", "")
                      test.flow.popOut(test.flow.replyEditor)
                      return
                  }
                  if (test.state !== "empty") test.fill(test.flow.sheet.bodyEditor)
                  if (test.state !== "sheet") test.flow.popOut(test.flow.sheet)
              } },
            { what: "the state shows", until: () => test.state === "sheet" ? test.flow.sheet.opened : test.flow.windows.length === 1 && test.flow.windows[0].visible,
              then: () => {} },
            { what: "it settles", until: () => test.flow.toast.visible === false || test.state !== "sheet",
              then: () => test.save(test.state === "sheet" ? test.main : test.flow.windows[0]) },
        ]
    }
}
