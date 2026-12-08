// env: HYPERBOX_NO_ANALYTICS=1
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs, with HYPERBOX_NO_ANALYTICS=1. Settings › General › Usage data
// shows the switch off and disabled, with the text that names the variables; a click on it changes
// nothing.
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
    property var row: null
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
                  test.row = test.findBy(test.pages, c => c.objectName === "usageDataRow")
                  test.usageSwitch = test.findBy(test.pages, c => c.objectName === "usageDataSwitch")
                  check(test.row && test.usageSwitch, "the usage data row and its switch")
                  check(Analytics.blocked && !Analytics.enabled, "the environment blocks analytics")
                  check(!test.usageSwitch.checked && !test.usageSwitch.enabled, "the switch is off and disabled")
                  check(test.row.description === "HYPERBOX_NO_ANALYTICS or DO_NOT_TRACK is set, so Hyperbox sends no usage data.",
                        "the blocked text, got " + test.row.description)
                  Scroll.reveal(test.usageSwitch)
                  events.mouseClick(test.usageSwitch, test.usageSwitch.width / 2, test.usageSwitch.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click changes nothing", until: () => true,
              then: () => {
                  check(!Analytics.enabled && !test.usageSwitch.checked, "still off")
                  check(!test.pages.toast.visible, "no toast")
              } }
        ]
    }
}
