import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The search popover in the demo mail, one state per run:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/SearchPopover.qml <dir>/<state>-dark-1440x900.png 1440 900
// state: rest | focus | typing | picker | built | error | blurred
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "")
        .match(/^(rest|focus|typing|picker|built|error|blurred)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Settings { id: search; location: AppInfo.settingsFile; category: "search" }
    Component.onCompleted: {
        look.setValue("mode", test.parts[2])
        look.setValue("theme", "hyperbox")
        search.setValue("recent", JSON.stringify([
            { chips: ['from:lina@example.com', "is:unread"], text: "", names: { "lina@example.com": "Lina Haddad" } },
            { chips: [], text: "invoice march", names: {} },
            { chips: ['in:"Travel"', "has:attachment"], text: "", names: {} }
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
    function field() { return find(main.contentItem, i => i.completionAccepted !== undefined && i.chips !== undefined) }
    function type(text) {
        const f = field()
        f.text = text
        f.input.cursorPosition = text.length
    }
    property double mark: 0
    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 20000
        steps: [
            { what: "the mail is there", until: () => !!test.main && !!test.shell() && !!test.shell().mailboxChosen && !!test.field(),
              then: () => {
                  const f = test.field()
                  if (test.state !== "rest") f.input.forceActiveFocus(Qt.ShortcutFocusReason)
                  if (test.state === "typing") test.type("li")
                  if (test.state === "picker") test.type("from:li")
                  if (test.state === "built") { f.chips = ["from:lina@example.com", "is:unread"]; f.names = { "lina@example.com": "Lina Haddad" } }
                  if (test.state === "error" || test.state === "blurred") test.type("after:soon ")
                  test.mark = Date.now()
              } },
            { what: "typed", until: () => Date.now() - test.mark > 300,
              then: () => {
                  if (test.state === "blurred") test.find(test.main.contentItem, i => i.reuseItems === true && i.currentIndex !== undefined).forceActiveFocus()
                  test.mark = Date.now()
              } },
            { what: "settled", until: () => Date.now() - test.mark > 700,
              then: () => test.main.contentItem.grabToImage(r => { r.saveToFile(test.args[2]); Qt.quit() }) }
        ]
    }
}
