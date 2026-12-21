import QtQuick
import QtQuick.Window
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Settings › General › Show Hyperbox in, walked on the real window (Main.qml) in the demo: each
// place is chosen in the row, the window closes and opens again, and the run ends with the quit
// flow while Hyperbox is in the menu bar only and has no window. It needs the real Dock and menu
// bar, so it runs on macOS in the GUI session, in an app bundle, with the cocoa platform:
//     python3 packaging/macos/bundle.py target/debug/hyperbox-capture target/debug/HyperboxCapture.app --version 0.0.0-dev --dev Devel
//     open -n target/debug/HyperboxCapture.app --env HYPERBOX_CAPTURE_PLATFORM=cocoa --env HYPERBOX_QML_SOURCE=1 \
//          --env TMPDIR=$(mktemp -d) -o out.log --args file://$PWD/crates/app/tests/capture/DockModes.qml out.png 400 300
// Each phase prints "DOCK <phase>" and holds for `hold` ms, so a script can read the Dock from
// outside (`lsappinfo info -only ApplicationType <pid>`: "Foreground" in the Dock, "UIElement" out
// of it) and take a screenshot. "DOCK quit" is the last line; the process then ends.
Item {
    id: test
    width: 400; height: 300
    readonly property bool busy: true
    readonly property int timeout: 240000
    readonly property int hold: Number(Qt.application.arguments.find(a => a.startsWith("--hold="))?.slice(7) ?? 8000)

    // The host's own window would count as a Hyperbox window that stays open: only Main shows.
    Component.onCompleted: Qt.callLater(() => Window.window.hide())
    Loader {
        id: loader
        sourceComponent: Main { width: 1280; height: 820 }
    }
    readonly property var main: loader.item

    function findIn(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children ?? []) {
            const hit = findIn(child, match)
            if (hit) return hit
        }
        return null
    }
    property var select: null
    function choose(place) {
        test.select.activated(place)
        console.log("DOCK chose " + place + ", shown " + test.select.value)
    }
    function phase(name) { console.log("DOCK " + name + " at " + Date.now()) }

    property real since: 0
    function held() {
        if (!since) since = Date.now()
        if (Date.now() - since < hold) return false
        since = 0
        return true
    }

    StepDriver {
        id: driver
        windows: test.main ? [test.main] : []
        timeout: 30000
        steps: [
            { what: "the app is up", until: () => !!test.main && test.main.visible && test.main.mailOpen,
              then: () => test.main.openSettingsSection(qsTr("General")) },
            { what: "General shows", until: () => !!test.findIn(test.main.contentItem, i => i.objectName === "showIn"),
              then: () => {
                  test.select = test.findIn(test.main.contentItem, i => i.objectName === "showIn")
                  test.choose("menuBar")
                  Tray.setBadge(7)
                  test.phase("menuBar-open")
              } },
            { what: "menu bar only, window open", until: () => test.held(),
              then: () => { test.main.close(); test.phase("menuBar-closed") } },
            { what: "menu bar only, no window", until: () => test.held(),
              then: () => { test.main.bringToFront(); test.phase("menuBar-reopened") } },
            { what: "menu bar only, window again", until: () => test.held(),
              then: () => { test.choose("dock"); test.phase("dock-open") } },
            { what: "Dock only, window open", until: () => test.held(),
              then: () => { test.main.close(); test.phase("dock-closed") } },
            { what: "Dock only, no window", until: () => test.held(),
              then: () => { test.main.bringToFront(); test.choose("dockAndMenuBar"); test.phase("both-open") } },
            { what: "both, window open", until: () => test.held(),
              then: () => { test.main.close(); test.phase("both-closed") } },
            { what: "both, no window", until: () => test.held(),
              then: () => { test.main.bringToFront(); test.choose("menuBar"); test.main.close(); test.phase("menuBar-closed-again") } },
            { what: "menu bar only, no window, before the quit", until: () => test.held(),
              then: () => { test.phase("quit"); test.main.requestQuit() } }
        ]
    }
}
