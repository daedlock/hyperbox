import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Ctrl Q quits while the setup page covers the mail: Add
// account from the app, and the queue of accounts from other mail apps, which keeps the page
// after its first account is saved. The mail's own Ctrl Q cannot see the key there, so Main's
// shortcut must take it (it was off once the mail had loaded).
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

    StepDriver {
        id: driver
        windows: [mainWindow.item]
        steps: [
            { what: "the mail loads with its accounts",
              until: () => main && main.visible && test.shellOf(main.contentItem)?.nav.accounts.length > 0,
              then: () => {
                  main.quitApp = () => { test.quitAsked = true }
                  main.adding = true
              } },
            { what: "Add account covers the mail: Ctrl Q quits",
              until: () => main.setupShown && main.activeFocusItem !== null,
              then: () => {
                  main.requestActivate()
                  events.keyClick(Qt.Key_Q, Qt.ControlModifier, -1)
              } },
            { what: "the quit flow ran", until: () => test.quitAsked,
              then: () => main.adding = false },
        ]
    }
}
