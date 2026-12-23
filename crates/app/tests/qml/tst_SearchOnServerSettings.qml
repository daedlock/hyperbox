import QtQuick
import QtCore
import QtTest
import Hyperbox
import "../../../ui/tests/support"

Item {
    id: test
    readonly property bool busy: driver.busy
    Main { id: main; width: 1280; height: 900 }
    TestEvent { id: events }
    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    Settings { id: reader; location: AppInfo.settingsFile; category: "advanced" }
    function find(item) {
        if (!item.visible) return null
        if (item.objectName === "searchOnServerSwitch") return item
        for (const child of item.children) {
            const found = find(child)
            if (found) return found
        }
        return null
    }
    StepDriver {
        id: driver
        windows: [main]
        steps: [
            { what: "mail opens", until: () => main.visible && test.shell !== null,
              then: () => main.openSettingsSection("Advanced") },
            { what: "search defaults on", until: () => test.find(main.contentItem)?.checked && test.shell.searchOnServer,
              then: () => test.find(main.contentItem).forceActiveFocus() },
            { what: "the switch is ready for a click", until: () => test.find(main.contentItem)?.activeFocus,
              then: () => {
                  const control = test.find(main.contentItem)
                  events.mouseClick(control, control.width / 2, control.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "global setting persists", until: () => {
                  reader.sync()
                  return !test.shell.searchOnServer && String(reader.value("searchOnServer", true)) === "false"
              } },
        ]
    }
}
