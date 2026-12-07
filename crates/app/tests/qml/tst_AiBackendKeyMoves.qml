import QtCore
import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The AI backend's Settings key was `ai/tool` before the backend
// had its own name: a saved choice comes back as `ai/backend` when Main starts, and an
// `ai/backend` already set stays as it is.
Item {
    id: test
    readonly property bool busy: driver.busy
    Settings { id: ai; location: AppInfo.settingsFile; category: "ai" }
    Component.onCompleted: {
        ai.setValue("backend", "")
        ai.setValue("tool", "codex")
        ai.sync()
        loader.active = true
    }
    Loader {
        id: loader
        active: false
        sourceComponent: Main { width: 1280; height: 800 }
    }
    StepDriver {
        id: driver
        windows: loader.item ? [loader.item] : []
        steps: [
            { what: "Main is up", until: () => !!loader.item,
              then: () => {
                  if (ai.value("backend", "") !== "codex") driver.fail("the old choice did not move: " + ai.value("backend", ""))
                  loader.item.close()
              } },
        ]
    }
}
