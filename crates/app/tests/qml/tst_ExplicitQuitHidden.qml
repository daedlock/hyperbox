// args: --background
import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Hyperbox started at login (`--background`): the window loaded
// but never showed, and Hyperbox runs in the background (a tray, the macOS menu bar item). An
// explicit quit (the tray's or the menu bar item's Quit, the Dock menu, a quit from the system)
// must end the app, though no window is on show to end it: Main's requestQuit runs the quit flow,
// which ends the app through the platform. On macOS a quit that ended with Qt.quit() came back
// from AppKit as a new request, and the app never ended (2026-12-06).
Item {
    id: test
    readonly property bool busy: driver.busy
    property var shell
    property bool ended: false
    // Main's own 500 ms timer shows the window unless the app started with --background.
    property bool showTimePassed: false
    Timer { interval: 800; running: true; onTriggered: test.showTimePassed = true }
    readonly property var main: mainWindow.item
    readonly property var compose: shell?.compose ?? null

    Loader { id: mainWindow; source: "qrc:/qt/qml/Hyperbox/qml/Main.qml" }
    Connections {
        target: Qt.application
        function onAboutToQuit() { test.ended = true }
    }
    // The app ends before this fires: it fires only when the quit never ended Hyperbox.
    Timer {
        id: stillRunning
        interval: 1000
        onTriggered: console.error("FAIL: the explicit quit did not end Hyperbox while it ran hidden from the start")
    }

    function shellOf(item) {
        if (item.compose && item.listPane) return item
        for (const child of item.children) {
            const found = shellOf(child)
            if (found) return found
        }
        return null
    }
    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }

    StepDriver {
        id: driver
        windows: [mainWindow.item]
        steps: [
            { what: "the shell loads with its accounts while the window stays hidden",
              until: () => main && (test.shell = test.shellOf(main.contentItem))?.nav.accounts.length,
              then: () => main.runsInBackground = () => true },
            // The last step quits the app; the driver ends the test on that quit.
            { what: "the window never showed", until: () => test.showTimePassed,
              then: () => {
                  check(!main.visible, "the window showed: --background did not reach AppInfo.startHidden")
                  check(!main.opened, "the window opened at start")
                  stillRunning.start()
                  main.requestQuit()
              } },
        ]
    }
}
