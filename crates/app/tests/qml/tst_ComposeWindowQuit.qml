import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Quit with two compose windows open, a moment after typing in
// both: the main window is closed first (the windows keep Hyperbox open), then Quit runs the quit
// flow. Each window's draft is saved before the app ends, and no window holds the quit back.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var shell
    property bool quitAsked: false
    readonly property var main: mainWindow.item
    readonly property var compose: shell?.compose ?? null
    readonly property var drafts: JSON.parse(Composer.draftsJson || "[]")
    property var ids: []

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
    function saved(id, words) {
        const d = test.drafts.find(d => d.id === id)
        return String(d?.snippet ?? "").replace(/\s/g, "").includes(words)
    }
    function write(words) {
        const editor = compose.sheet.bodyEditor
        editor.insert(editor.length, words)
        test.ids = test.ids.concat([compose.sheetState.draftId])
        compose.popOut(compose.sheet)
    }

    StepDriver {
        id: driver
        windows: [mainWindow.item].concat(test.compose?.windows ?? [])
        steps: [
            { what: "the window shows its accounts",
              until: () => main?.visible && (test.shell = test.shellOf(main.contentItem))?.nav.accounts.length,
              then: () => compose.newMessageTo("lina@example.com") },
            { what: "the sheet opens", until: () => compose.sheet.opened, then: () => write("one") },
            { what: "the first window opens", until: () => compose.windows.length === 1 && !compose.sheet.visible,
              then: () => compose.newMessageTo("dana@example.com") },
            { what: "the sheet opens again", until: () => compose.sheet.opened, then: () => write("two") },
            { what: "the second window opens", until: () => compose.windows.length === 2 && compose.windows.every(w => w.visible),
              then: () => main.close() },
            { what: "closing the main window keeps Hyperbox open for the compose windows",
              until: () => !main.visible,
              then: () => {
                  check(compose.windows.length === 2 && compose.windows.every(w => w.visible), "both windows stay")
                  for (const w of compose.windows) w.form.bodyEditor.insert(w.form.bodyEditor.length, "-late")
                  main.quitApp = () => {
                      check(compose.windows.every(w => !w.writer.dirty && !w.writer.running), "every window's draft is saved before the quit")
                      test.quitAsked = true
                  }
                  // Quit (the tray, Ctrl Q): the quit flow, which asks only about the Outbox.
                  if (compose.mayQuit()) compose.quit()
              } },
            // The last step quits the app; the driver ends the test on that quit, and a window
            // that refused to close would hold it back until the time limit.
            { what: "both drafts are saved with their last words",
              until: () => test.quitAsked && test.saved(test.ids[0], "one-late") && test.saved(test.ids[1], "two-late"),
              then: () => Qt.quit() },
        ]
    }
}
