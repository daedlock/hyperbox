import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The sidebar row's keyboard focus ring in one account's view, classic and islands:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/SidebarFocus.qml <dir>/classic-dark-1440x900.png 1440 900
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "").match(/^(classic|islands)-(dark|light)-(\d+)x(\d+)$/)
    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Component.onCompleted: {
        look.setValue("mode", test.parts[2])
        look.setValue("theme", "hyperbox")
        look.setValue("layout", test.parts[1])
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
    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 20000
        steps: [
            { what: "the mail is there", until: () => !!test.main && !!test.shell() && !!test.shell().mailboxChosen,
              then: () => {
                  test.shell().chooseAccount(0)
                  // A narrow window: the sidebar opens over the list.
                  if (Number(test.parts[3]) < 1000) test.shell().toggleSidebar(Qt.OtherFocusReason)
                  test.mark = Date.now()
              } },
            { what: "the account view", until: () => Date.now() - test.mark > 800,
              then: () => {
                  const rows = []
                  ;(function all(item) { if (!item || !item.visible) return; if (item.text === "Inbox" && item.current === true && item.visualFocus !== undefined) rows.push(item); for (const c of item.children ?? []) all(c) })(test.main.contentItem)
                  const row = rows[rows.length - 1]
                  if (!row) console.error("no Inbox row")
                  else row.forceActiveFocus(Qt.TabFocusReason)
                  test.mark = Date.now()
              } },
            { what: "settled", until: () => Date.now() - test.mark > 600,
              then: () => test.main.contentItem.grabToImage(r => { r.saveToFile(test.args[2]); Qt.quit() }) }
        ]
    }
}
