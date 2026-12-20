import QtQuick
import QtCore
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Main reads the person's own keys from the settings file at
// start ([keyboard] keymap) and the mail's shortcuts take them; a key added later is written
// back, and a reset of all empties the entry again.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var main: mainWindow.item
    readonly property string saved: '[{"action":"mail.archive","keys":"Y"}]'

    function check(ok, what) { if (!ok) driver.fail(what) }
    function shellOf(item) {
        if (item.compose && item.listPane) return item
        for (const child of item.children) {
            const found = shellOf(child)
            if (found) return found
        }
        return null
    }
    // The enabled shortcuts of `action` in the shell.
    function shortcutsOf(item, action) {
        let found = []
        for (const object of item.resources)
            if (object.action === action && object.sequences !== undefined) found.push(object)
        for (const child of item.children) found = found.concat(shortcutsOf(child, action))
        return found
    }

    Settings { id: keyboard; location: AppInfo.settingsFile; category: "keyboard" }
    Loader { id: mainWindow; active: false; source: "qrc:/qt/qml/Hyperbox/qml/Main.qml" }
    Component.onCompleted: {
        keyboard.setValue("keymap", test.saved)
        keyboard.sync()
        mainWindow.active = true
    }

    StepDriver {
        id: driver
        windows: [mainWindow.item]
        timeout: 10000
        steps: [
            { what: "the mail loads with the saved key",
              until: () => main && main.visible && test.shellOf(main.contentItem)?.nav.accounts.length > 0,
              then: () => {
                  check(JSON.stringify(Keymap.hints("mail.archive")) === '["E","Y"]', "the saved key is the archive's, got " + JSON.stringify(Keymap.hints("mail.archive")))
                  const archive = test.shortcutsOf(test.shellOf(main.contentItem), "mail.archive")
                  check(archive.length > 0 && archive.every(s => Array.from(s.sequences).join() === "E,Y"), "the shell's archive shortcut takes E and Y")
                  check(JSON.parse(KeymapEngine.add("mail.star", "Ctrl+Shift+S", false)).ok, "a new key is added")
              } },
            { what: "the new key is written to the settings file",
              until: () => String(keyboard.value("keymap", "")).includes("mail.star"),
              then: () => {
                  check(keyboard.value("keymap", "") === '[{"action":"mail.archive","keys":"Y"},{"action":"mail.star","keys":"Ctrl+Shift+S"}]',
                        "both keys are saved, got " + keyboard.value("keymap", ""))
                  KeymapEngine.resetAll()
              } },
            { what: "a reset of all empties the saved keys",
              until: () => keyboard.value("keymap", "x") === "",
              then: () => check(JSON.stringify(Keymap.hints("mail.archive")) === '["E"]', "only the built-in key stays") }
        ]
    }
}
