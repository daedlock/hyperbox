import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Ctrl Q quits while the setup page covers the mail: Add
// account from the app, and the queue of accounts from other mail apps, which keeps the page
// after its first account is saved. The mail's own Ctrl Q cannot see the key there, so Main's
// shortcut must take it (it was off once the mail had loaded). One owner has the key at a time:
// two enabled Ctrl Q shortcuts make it ambiguous, and Qt runs neither. On macOS the native menu
// bar's Quit owns it (Cocoa takes the key before Qt), so no Qt shortcut may have it there; the
// test then sends that menu item's `triggered` (a labs MenuItem has no trigger()).
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var main: mainWindow.item
    property bool quitAsked: false

    Loader { id: mainWindow; source: "qrc:/qt/qml/Hyperbox/qml/Main.qml" }
    TestEvent { id: events }

    function check(ok, what) { if (!ok) driver.fail(what) }
    function shellOf(item) {
        if (item.compose && item.listPane) return item
        for (const child of item.children) {
            const found = shellOf(child)
            if (found) return found
        }
        return null
    }
    // The enabled Qt shortcuts for Ctrl Q in the window.
    function quitKeys(item) {
        let found = []
        for (const object of item.resources)
            if (Array.from(object.sequences ?? []).includes("Ctrl+Q") && object.enabled) found.push(object)
        for (const child of item.children) found = found.concat(quitKeys(child))
        return found
    }
    // The native menu bar's item for Ctrl Q (macOS).
    function quitMenuItem() {
        for (const menu of main.menuBar.menus)
            for (const item of menu.items)
                if (item.shortcut === "Ctrl+Q") return item
        return null
    }
    function checkOneOwner(where) {
        const keys = test.quitKeys(main.contentItem).length
        if (Platform.nativeMenuBar)
            check(keys === 0 && test.quitMenuItem() !== null,
                  `${where}: the menu bar's Quit owns Ctrl Q, ${keys} Qt shortcuts have it too`)
        else
            check(keys === 1, `${where}: ${keys} Qt shortcuts have Ctrl Q, not 1`)
    }

    StepDriver {
        id: driver
        windows: [mainWindow.item]
        steps: [
            { what: "the mail loads with its accounts",
              until: () => main && main.visible && test.shellOf(main.contentItem)?.nav.accounts.length > 0,
              then: () => {
                  test.checkOneOwner("the mail")
                  main.quitApp = () => { test.quitAsked = true }
                  main.adding = true
              } },
            { what: "Add account covers the mail: Ctrl Q quits",
              until: () => main.setupShown && main.activeFocusItem !== null,
              then: () => {
                  test.checkOneOwner("the setup page")
                  main.requestActivate()
                  if (Platform.nativeMenuBar) test.quitMenuItem().triggered()
                  else events.keyClick(Qt.Key_Q, Qt.ControlModifier, -1)
              } },
            { what: "the quit flow ran", until: () => test.quitAsked,
              then: () => main.adding = false },
        ]
    }
}
