import QtCore
import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Gravatar photos drew the DiceBear faces too before the faces had
// a setting of their own (`privacy/senderFaces`): a person who had them on keeps the faces when
// Main starts, once. A choice already stored stays as it is.
Item {
    id: test
    readonly property bool busy: driver.busy
    // The window that closed, until Qt has destroyed it (its Settings objects go with it).
    property var window: null
    Settings { id: privacy; location: AppInfo.settingsFile; category: "privacy" }
    Component { id: appWindow; Main { width: 1280; height: 800 } }
    Component.onCompleted: {
        privacy.setValue("gravatar", true)
        privacy.setValue("senderFaces", undefined)
        privacy.sync()
        window = appWindow.createObject(test)
    }
    function close() {
        window.close()
        window.destroy()
    }
    StepDriver {
        id: driver
        windows: test.window ? [test.window] : []
        steps: [
            { what: "Main is up", until: () => !!test.window,
              then: () => {
                  if (privacy.value("senderFaces") !== "notionists-neutral") driver.fail("the faces went: " + privacy.value("senderFaces"))
                  test.close()
              } },
            { what: "the window is gone", until: () => !test.window,
              then: () => {
                  privacy.setValue("senderFaces", "initials")
                  privacy.sync()
                  test.window = appWindow.createObject(test)
              } },
            { what: "Main is up again", until: () => !!test.window,
              then: () => {
                  if (privacy.value("senderFaces") !== "initials") driver.fail("a stored choice changed: " + privacy.value("senderFaces"))
                  privacy.setValue("gravatar", undefined)
                  privacy.setValue("senderFaces", undefined)
                  test.close()
              } },
        ]
    }
}
