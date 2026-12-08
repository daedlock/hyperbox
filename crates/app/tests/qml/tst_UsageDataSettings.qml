import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. Settings › General › Usage data on the real window in the demo,
// with real clicks: the switch shows on, a click turns analytics off (Analytics.setEnabled) with
// the toast and the off text, "What Hyperbox sends" opens the list, and a second click turns them
// on again.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function findBy(item, match) {
        for (const c of item.children) {
            if (c.visible && match(c)) return c
            const found = findBy(c, match)
            if (found) return found
        }
        return null
    }
    function find(item, text) {
        return findBy(item, c => c.clicked !== undefined && c.title === undefined && (c.text === text || c.Accessible.name === text))
    }
    function click(item) {
        check(item !== null && item !== undefined, "a control to click")
        if (item) Scroll.reveal(item)
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    TestEvent { id: events }

    Main { id: main }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var pages: settings?.pages ?? null
    // Found once in a step, never in a binding (a binding that walks the tree re-runs the walk).
    property var row: null
    property var toggle: null
    property var list: null
    property var usageSwitch: null

    StepDriver {
        id: driver
        windows: [main]
        timeout: 3000
        steps: [
            { what: "the inbox loads", until: () => test.shell !== null && main.visible,
              then: () => test.click(test.find(main.contentItem, "Settings")) },
            { what: "General opens", until: () => test.settings !== null && test.settings.visible && test.settings.parent.opacity === 1,
              then: () => {
                  check(test.settings.section === "General", "General opens first, got " + test.settings.section)
                  test.row = test.findBy(test.pages, c => c.objectName === "usageDataRow")
                  test.usageSwitch = test.findBy(test.pages, c => c.objectName === "usageDataSwitch")
                  test.toggle = test.findBy(test.pages, c => c.objectName === "usageDataToggle")
                  test.list = test.findBy(test.pages, c => c.objectName === "usageDataList")
                  check(test.row && test.usageSwitch && test.toggle && test.list, "the usage data row, its switch, toggle and list")
                  check(Analytics.enabled && !Analytics.blocked, "analytics are on by default")
                  check(test.usageSwitch.checked && test.usageSwitch.enabled, "the switch shows on")
                  check(test.row.description === "Hyperbox sends which features and settings you use, crashes and system details to find what to fix.",
                        "the on text, got " + test.row.description)
                  check(!test.list.expanded, "the list starts closed")
                  test.click(test.usageSwitch)
              } },
            { what: "the switch turns analytics off", until: () => !Analytics.enabled,
              then: () => {
                  check(!test.usageSwitch.checked, "the switch shows off")
                  check(test.row.description === "Hyperbox sends no usage data.", "the off text, got " + test.row.description)
                  check(test.pages.toast.visible && test.pages.toast.message === "Hyperbox stopped sending usage data",
                        "the toast, got " + test.pages.toast.message)
                  test.click(test.toggle)
              } },
            { what: "What Hyperbox sends opens the list", until: () => test.list.expanded && test.list.item !== null && test.list.height > 0,
              then: () => {
                  const lines = []
                  const walk = item => { for (const c of item.children) { if (c.text !== undefined && c.text !== "") lines.push(c.text); walk(c) } }
                  walk(test.list.item)
                  check(lines.length === 8, "eight lines in the list, got " + lines.length)
                  check(lines[0].startsWith("The app version and your system"), "the first line, got " + lines[0])
                  test.click(test.usageSwitch)
              } },
            { what: "a second click turns analytics on again", until: () => Analytics.enabled,
              then: () => {
                  check(test.usageSwitch.checked, "the switch shows on again")
                  check(test.row.description.startsWith("Hyperbox sends which features"), "the on text again")
                  test.pages.toast.dismiss()
              } },
            { what: "the toast closes", until: () => !test.pages.toast.visible }
        ]
    }
}
