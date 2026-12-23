import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The README screenshots: the whole demo app window (example.com accounts, no real mail).
// The out file names the folder; the stills are <theme>-<name>.png in it:
//   hb capture crates/app/tests/capture/Readme.qml $PWD/docs/images/x.png 1440 900 dark
Item {
    id: test
    property bool busy: driver.busy || pending > 0
    width: 1440
    height: 900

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
        look.setValue("layout", "islands")
        look.sync()
        mainLoader.active = true
    }
    Loader { id: mainLoader; active: false; sourceComponent: Main {} }
    readonly property var main: mainLoader.item
    readonly property var shell: main?.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null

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
            result.saveToFile(folder + theme + "-" + name + ".png")
            pending--
        })
    }
    function findRail(item) {
        if (item.moreNote !== undefined && item.profile !== undefined) return item
        for (const child of item.children) {
            const found = findRail(child)
            if (found) return found
        }
        return null
    }
    function pressEscape() {
        main.requestActivate()
        events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
    }
    function still(name, setUp, until) {
        return [
            { what: name, then: setUp },
            { what: name + ": ready", until: () => (until ? until() : true) && test.settled(1500), then: () => test.save(name) },
            { what: name + ": saved", until: () => test.pending === 0 },
        ]
    }

    StepDriver {
        id: driver
        windows: test.main ? [test.main] : []
        timeout: 15000
        steps: [
            { what: "the window is up", until: () => !!test.shell && test.settled(2500), then: () => {
                main.width = test.width // after openWindow, which restores the last saved size
                main.height = test.height
                // The README shows the release app: a debug build's rail has the "DEV" badge.
                const rail = test.findRail(main.contentItem)
                if (rail) rail.profile = ""
            } },
            ...test.still("inbox", () => {}),
            ...test.still("palette", () => test.shell.openCommandPalette()),
            // Esc closes the palette; TestEvent sends a key to the active window, the capture's own
            // until Main asks. An open palette holds globalMenusOpen, and the shortcuts would have
            // opened over it.
            { what: "the palette closes", then: () => test.pressEscape() },
            { what: "the palette closed", until: () => !test.shell.globalMenusOpen && test.settled(800) },
            ...test.still("shortcuts", () => test.shell.openShortcutSheet()),
            { what: "the shortcuts close", then: () => test.pressEscape() },
            { what: "the shortcuts closed", until: () => test.settled(800) },
            ...test.still("calendar", () => main.requestWorkspace(true), () => main.displayingCalendar),
            ...test.still("settings", () => main.openSettingsSection(qsTr("Appearance")), () => main.settingsOpen),
            ...test.still("booking", () => main.openSettingsSection(qsTr("Booking")), () => main.settingsOpen),
        ]
    }
}
