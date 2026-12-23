// env: HYPERBOX_DEMO_STATE=search
import QtQuick
import QtCore
import Hyperbox
import "../../../ui/tests/support"

Item {
    id: test
    readonly property bool busy: driver.busy
    Component.onCompleted: {
        reader.setValue("searchOnServer", false)
        reader.sync()
        loader.active = true
    }
    Loader {
        id: loader
        active: false
        sourceComponent: Main { width: 1280; height: 900 }
    }
    readonly property var main: loader.item
    readonly property var shell: main?.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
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
            { what: "saved preference applies before the first search", until: () => test.shell?.threads.threadCount >= 14,
              then: () => {
                  if (test.shell.searchOnServer) console.error("FAIL: server search enabled at startup")
                  test.shell.listPane.search.text = "receipt"
                  test.shell.listPane.search.input.accepted()
              } },
            { what: "only the local receipt appears", until: () => test.shell.threads.searching && test.shell.threads.threadCount === 1,
              then: () => {
                  const state = test.shell.searchState
                  if (state.eligible || state.started || state.remote || state.busy) console.error("FAIL: server search at startup")
                  test.main.openSettingsSection("Advanced")
              } },
            { what: "the switch is off", until: () => test.find(test.main.contentItem)?.checked === false },
        ]
    }
}
