import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Hyperbox runs in the background (a tray, the macOS menu bar
// item): a close of the main window hides it, and an explicit quit (the tray's or the menu bar
// item's Quit, the Dock menu, Ctrl Q, the app menu) must still end the app. Every one of them is
// Main's requestQuit: it runs the quit flow, and the hidden window lets its close through.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var shell
    property bool ended: false
    readonly property var main: mainWindow.item
    readonly property var compose: shell?.compose ?? null

    Loader { id: mainWindow; source: "qrc:/qt/qml/Hyperbox/qml/Main.qml" }
    Connections {
        target: Qt.application
        function onAboutToQuit() { test.ended = true }
    }
    // The app ends before this fires: it fires only when the window held the quit back.
    Timer {
        id: stillRunning
        interval: 1000
        onTriggered: console.error("FAIL: the explicit quit did not end Hyperbox while it ran in the background")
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
            // Loaded first: Qt warns about each item that a quit destroys half made.
            { what: "the window shows its accounts and the open thread",
              until: () => main?.visible && (test.shell = test.shellOf(main.contentItem))?.nav.accounts.length
                  && test.shell.thread && test.shell.messageStack?.messages.length > 0,
              then: () => {
                  main.runsInBackground = () => true
                  main.close()
              } },
            // The last step quits the app; the driver ends the test on that quit.
            { what: "the close hides the window and Hyperbox runs on", until: () => !main.visible,
              then: () => {
                  check(!test.ended && !compose.quitting, "the window's close did not quit")
                  stillRunning.start()
                  main.requestQuit()
              } },
        ]
    }
}
