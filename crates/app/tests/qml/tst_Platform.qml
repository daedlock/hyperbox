import QtQuick
import Hyperbox

// Run by crates/app/tests/qml.rs. Platform is the QML side of the Rust platform choice: QML asks
// it, not Qt.platform.os, for what depends on the operating system.
Item {
    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    Component.onCompleted: {
        const mac = Qt.platform.os === "osx"
        check(Platform.nativeMenuBar === mac, "the system draws the menu bar on macOS only")
        check(Platform.trayOptional === mac, "the person chooses the tray item on macOS only")
        check(Platform.dockOptional === mac, "the person chooses whether Hyperbox stays in the Dock on macOS only")
        check(Platform.composeWord === (mac ? "New Message" : "Compose"), "the menu word for a new message, got " + Platform.composeWord)
        check(Platform.systemName.length > 0, "the system has a name")
        check(Platform.installLabel.length > 0, "the install has a label")
    }
}
