import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The command palette in each context of the demo window (example.com accounts, no real mail): a
// thread, a selection, Calendar with a focused event, Settings, and a query. The out file names
// the folder; the stills are <theme>-palette-<name>.png in it:
//   hb capture crates/app/tests/capture/PaletteApp.qml /tmp/palette/x.png 1280 800 light
Item {
    id: test
    property bool busy: driver.busy || pending > 0
    width: 1280
    height: 800

    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property string folder: args[2].replace(/[^/]*$/, "")
    readonly property string theme: args[5] ?? "dark"
    property int pending: 0

    TestEvent { id: events }
    // The app reads its look at load; QtCore Settings writes a changed property later, so
    // setValue() writes it first (docs/agents/qml.md, Settings).
    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Component.onCompleted: {
        look.setValue("theme", test.theme)
        look.sync()
        mainLoader.active = true
    }
    Loader { id: mainLoader; active: false; sourceComponent: Main {} }
    readonly property var main: mainLoader.item
    readonly property var shell: main?.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var center: main?.contentItem.children.find(c => c.commandPalette !== undefined) ?? null
    readonly property var calendarPage: main?.contentItem.children[0].children.find(c => c.objectName === "calendarLoader")?.item ?? null

    function find(item, predicate) {
        if (!item || !item.visible) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const found = find(child, predicate)
            if (found) return found
        }
        return null
    }
    property real since: 0
    function settled(ms) {
        if (!since) since = Date.now()
        if (Date.now() - since < ms) return false
        since = 0
        return true
    }
    function save(name) {
        pending++
        main.contentItem.grabToImage(result => {
            result.saveToFile(folder + theme + "-palette-" + name + ".png")
            pending--
        })
    }
    // Opens the palette, saves it when its rows are in and its enter motion is over, closes it.
    function still(name, setUp, query = "") {
        return [
            { what: name, then: setUp },
            { what: name + ": open", until: () => test.settled(300), then: () => {
                test.center.open()
                for (const c of query) events.keyClickChar(c, Qt.NoModifier, -1)
            } },
            { what: name + ": ready", until: () => test.center.commandPalette.opened && test.settled(500), then: () => test.save(name) },
            { what: name + ": saved", until: () => test.pending === 0, then: () => test.center.commandPalette.close() },
            { what: name + ": closed", until: () => !test.center.opened && test.settled(200) },
        ]
    }

    StepDriver {
        id: driver
        windows: test.main ? [test.main] : []
        timeout: 15000
        steps: [
            { what: "the window is up", until: () => !!test.shell && test.settled(2000), then: () => {
                main.width = test.width // after openWindow, which restores the last saved size
                main.height = test.height
            } },
            ...test.still("thread", () => test.shell.listPane.listView.forceActiveFocus()),
            ...test.still("selection", () => {
                test.shell.threads.toggleChecked(1)
                test.shell.threads.toggleChecked(2)
            }),
            ...test.still("query", () => test.shell.threads.clearChecked(), "theme"),
            ...test.still("calendar", () => main.requestWorkspace(true)),
            ...test.still("event", () => test.find(test.calendarPage, i => i.clicked !== undefined && i.occurrence?.key)?.forceActiveFocus(Qt.TabFocusReason)),
            ...test.still("settings", () => main.showSettings()),
        ]
    }
}
