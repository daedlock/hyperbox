import QtCore
import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The reply mode switch, the selection quote and snippets in the demo mail, one state per run:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/ComposeModes.qml <dir>/<state>-dark-1280x900.png 1280 900
// state: modes (a reply in its own window: the mode switch in place of the title) | selection (a
// reply that quotes only the selected words) | snippets (a new message with the snippet list
// open under ";")
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "")
        .match(/^(modes|selection|snippets)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Settings { id: placement; location: AppInfo.settingsFile; category: "window" }
    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Component.onCompleted: {
        look.setValue("mode", test.parts[2])
        look.setValue("theme", "hyperbox")
        placement.setValue("normalBounds", Qt.rect(0, 0, Number(test.parts[3]), Number(test.parts[4])))
        placement.setValue("maximized", false)
        composeFile.setValue("snippets", JSON.stringify([
            { name: "Thanks", subject: "Thanks, {first_name}", text: "Hi {first_name}, thanks for the update.", html: "<p>Hi {first_name}, thanks for the update.</p>" },
            { name: "Travel plan", subject: "", text: "Here is the plan for {date}.", html: "<p>Here is the plan for {date}.</p>" },
            { name: "Intro", subject: "", text: "Meet {name}.", html: "<p>Meet <b>{name}</b>.</p>" },
        ]))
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
            Qt.quit()
        })
    }
    StepDriver {
        id: driver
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
                  if (test.state === "snippets") test.flow.newMessage()
                  else if (test.state === "selection") test.flow.open("reply", test.flow.message, "", null, "Still want me to book the car for 10, or push it to 10:30 to be safe?")
                  else test.flow.open("reply", test.flow.message)
              } },
            { what: "the composer is open", until: () => test.state === "snippets" ? test.flow.sheet.opened : test.flow.replying,
              then: () => {
                  if (test.state === "snippets") {
                      test.flow.editRecipients(false, [{ name: "Lina Haddad", email: "lina@example.com", invalid: false }], "to")
                      const editor = test.flow.sheet.bodyEditor
                      editor.forceActiveFocus()
                      editor.insert(0, "Hi Lina, ")
                      editor.cursorPosition = editor.length
                      editor.insert(editor.length, ";")
                      editor.insert(editor.length, "t")
                      return
                  }
                  if (test.state === "modes") {
                      test.reply.editor.load("<p>Sounds good, <b>Friday</b> it is.</p>", "")
                      test.flow.popOut(test.reply)
                  }
              } },
            { what: "the state shows", until: () => {
                  if (test.state === "snippets") return test.flow.sheet.snippetPicker.opened
                  if (test.state === "selection") return !!test.flow.replyState?.quoteInText
                  return test.flow.windows.length === 1 && test.flow.windows[0].visible
              } },
            { what: "the motion ends", until: () => driver.waited > 900, layout: false,
              then: () => test.save(test.state === "modes" ? test.flow.windows[0] : test.main) },
        ]
    }
}
