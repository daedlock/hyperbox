import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. With the tray (Hyperbox runs in the background), the main
// window hides on close, and closing the last compose window then leaves Hyperbox running: the
// compose window's close never counts as the last window's close.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var shell
    property bool quitAsked: false
    property bool ended: false
    readonly property var main: mainWindow.item
    readonly property var compose: shell?.compose ?? null

    Loader { id: mainWindow; source: "qrc:/qt/qml/Hyperbox/qml/Main.qml" }
    Connections {
        target: Qt.application
        function onAboutToQuit() { test.ended = true }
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
        windows: [mainWindow.item].concat(test.compose?.windows ?? [])
        steps: [
            { what: "the window shows its accounts",
              until: () => main?.visible && (test.shell = test.shellOf(main.contentItem))?.nav.accounts.length,
              then: () => {
                  main.runsInBackground = () => true
                  main.quitApp = () => { test.quitAsked = true }
                  compose.newMessageTo("lina@example.com")
              } },
            { what: "the sheet opens", until: () => compose.sheet.opened, then: () => {
                compose.sheet.bodyEditor.insert(0, "kept")
                compose.popOut(compose.sheet)
            } },
            { what: "the window opens", until: () => compose.windows.length === 1 && compose.windows[0].visible,
              then: () => main.close() },
            // The test's own window hides too: the compose window is then the last one on screen.
            { what: "the main window hides", until: () => !main.visible, then: () => {
                test.Window.window.visible = false
                compose.windows[0].close()
            } },
            { what: "the compose window closes", until: () => compose.windows.length === 0 && !compose.windowPool[0].visible },
            { what: "Hyperbox keeps running", until: () => driver.waited >= 300, then: () => {
                check(!test.ended && !test.quitAsked && !compose.quitting, "closing the last compose window did not quit")
                test.Window.window.visible = true
                compose.toast.dismiss()
                main.runsInBackground = () => false
                main.show()
            } },
            { what: "the main window shows again", until: () => main.visible && !compose.toast.visible },
        ]
    }
}
