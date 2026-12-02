import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. With no tray and no permission to run in the background,
// closing the main window while a compose window is open keeps Hyperbox open, as other mail apps
// do; closing that last window then runs the quit flow, and its draft is saved first.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var shell
    property bool quitAsked: false
    property string id
    readonly property var main: mainWindow.item
    readonly property var compose: shell?.compose ?? null
    readonly property var drafts: JSON.parse(Composer.draftsJson || "[]")

    Loader { id: mainWindow; source: "qrc:/qt/qml/Hyperbox/qml/Main.qml" }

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
                  check(!main.runsInBackground(), "the test runs with no tray and no background permission")
                  compose.newMessageTo("lina@example.com")
              } },
            { what: "the sheet opens", until: () => compose.sheet.opened, then: () => {
                test.id = compose.sheetState.draftId
                compose.sheet.bodyEditor.insert(0, "kept")
                compose.popOut(compose.sheet)
            } },
            // Mail waits in the Outbox: closing the main window still asks nothing while a compose
            // window stays open.
            { what: "the window opens", until: () => compose.windows.length === 1 && compose.windows[0].visible, then: () => {
                compose.outbox = [{ id: 1, state: "queued", subject: "Waiting" }]
                main.close()
            } },
            { what: "the main window hides and the compose window stays", until: () => !main.visible, then: () => {
                check(compose.windows.length === 1 && compose.windows[0].visible && !compose.quitting, "Hyperbox stays open")
                check(!compose.quitDialog.visible, "no question about the Outbox yet")
                compose.outbox = []
                compose.windows[0].form.bodyEditor.insert(compose.windows[0].form.bodyEditor.length, "-last")
                main.quitApp = () => { test.quitAsked = true }
                compose.windows[0].close()
            } },
            // The last step quits the app; the driver ends the test on that quit.
            { what: "closing the last window quits, with its draft saved",
              until: () => test.quitAsked && String(test.drafts.find(d => d.id === test.id)?.snippet ?? "").replace(/\s/g, "").includes("kept-last"),
              then: () => {
                  check(compose.quitting && compose.windows.length === 0, "the quit flow ran")
                  Qt.quit()
              } },
        ]
    }
}
