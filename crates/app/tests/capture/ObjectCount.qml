import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The QML objects the window makes, by phase (qmlprofiler's method): start, then Settings (it opens on
// Appearance, not Booking), then a new message, then Settings › Booking. Each phase ends with a marker object (`mark`);
// `tools/qml_objects.py` runs this driver under qmlprofiler and counts the objects made before
// each marker:
//     python3 tools/qml_objects.py
Item {
    id: test
    readonly property bool busy: true
    Loader {
        id: mainLoader
        sourceComponent: Main { width: 1440; height: 900 }
    }
    readonly property var main: mainLoader.item
    // The end of a phase in the trace: start, settings, compose, booking.
    Component { id: mark; QtObject { objectName: "phase" } }
    function phase(name) {
        mark.createObject(test)
        console.log("phase: " + name)
    }
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children ?? []) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function shell() { return main ? find(main.contentItem, i => i.compose !== undefined && i.listPane !== undefined) : null }
    // The window has drawn, and its first work is done.
    property real since: 0
    function settled(ms) {
        if (!since) since = Date.now()
        if (Date.now() - since < ms) return false
        since = 0
        return true
    }

    StepDriver {
        id: driver
        windows: test.main ? [test.main] : []
        timeout: 15000
        steps: [
            { what: "the window is up", until: () => !!test.shell() && test.settled(2000), then: () => test.phase("start") },
            { what: "Settings", then: () => test.main.showSettings() },
            { what: "Settings shows", until: () => test.main.settingsOpen && test.settled(1500), then: () => {
                test.phase("settings")
                test.main.closeSettings()
              } },
            { what: "back to mail", until: () => !test.main.settingsOpen && test.settled(1000), then: () => test.shell().compose.newMessage() },
            { what: "a new message", until: () => !!test.shell().compose.sheetState && test.settled(1500), then: () => {
                test.phase("compose")
                test.main.openSettingsSection(qsTr("Booking"))
              } },
            { what: "Settings › Booking shows", until: () => !!test.find(test.main.contentItem, i => i.objectName === "bookingSettingsPage") && test.settled(1500), then: () => {
                test.phase("booking")
                Qt.quit()
              } }
        ]
    }
}
