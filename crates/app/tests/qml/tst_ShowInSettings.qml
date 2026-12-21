import QtCore
import QtQuick
import QtQuick.Templates as T
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. Settings › General › Show Hyperbox in, on the real window in the
// demo. The menu bar switch of an older version (off) becomes "Dock only". Where Hyperbox can
// leave the Dock (macOS), the row shows that choice, and "Menu bar only" is clicked and stored as
// a person does; elsewhere the row does not show.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    // An older version's settings: the notification choices at version 1, the menu bar item off.
    // setValue() writes at once; Main reads them when it loads.
    Settings { id: notifications; location: AppInfo.settingsFile; category: "notifications" }
    Component.onCompleted: {
        notifications.setValue("version", 1)
        notifications.setValue("menuBar", false)
        notifications.setValue("showIn", undefined)
        notifications.sync()
        loader.active = true
    }
    Loader {
        id: loader
        active: false
        sourceComponent: Main { width: 1280; height: 860 }
    }
    readonly property var main: loader.item
    Item { id: probe; parent: test.main ? test.main.contentItem : null; readonly property var overlay: T.Overlay.overlay }
    TestEvent { id: events }

    function findIn(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children ?? []) {
            const hit = findIn(child, match)
            if (hit) return hit
        }
        return null
    }
    function named(name) { return main ? findIn(main.contentItem, i => i.objectName === name) : null }
    function click(item) {
        check(!!item, "a control to click")
        if (!item) return
        Scroll.reveal(item)
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function stored() { return String(notifications.value("showIn", "")) }
    // Found once in a step, never in a binding (a binding that walks the tree re-runs the walk).
    property var select: null

    StepDriver {
        id: driver
        windows: test.main ? [test.main] : []
        timeout: 5000
        steps: [
            { what: "the app is up", until: () => !!test.main && test.main.visible && test.main.mailOpen,
              then: () => test.main.openSettingsSection(qsTr("General")) },
            { what: "the old switch became the Dock only", until: () => test.stored() === "dock",
              then: () => check(Number(notifications.value("version", 0)) === 2, "the choices are at version 2") },
            { what: "General shows", until: () => !!test.named("usageDataRow"),
              then: () => {
                  test.select = test.named("showIn")
                  check(!!test.select === Platform.dockOptional, "the row shows only where Hyperbox can leave the Dock")
                  if (!test.select) return
                  check(test.select.value === "dock", "the row shows the Dock only, got " + test.select.value)
                  check(test.select.items.map(o => o.label).join(",") === "Dock and menu bar,Dock only,Menu bar only",
                        "the three places, got " + test.select.items.map(o => o.label))
                  test.click(test.select)
              } },
            { what: "the list opens", until: () => !test.select || test.select.list?.opened,
              then: () => {
                  if (!test.select) return
                  test.click(test.findIn(test.select.list.contentItem, i => i.text === "Menu bar only"))
              } },
            { what: "the menu bar only is stored", until: () => !test.select || (test.stored() === "menuBar" && !test.select.list.visible),
              then: () => {
                  if (!test.select) return
                  check(test.select.value === "menuBar", "the row shows the menu bar only")
                  // Back to the default, for the other tests that share the settings file.
                  notifications.setValue("showIn", "dockAndMenuBar")
              } }
        ]
    }
}
