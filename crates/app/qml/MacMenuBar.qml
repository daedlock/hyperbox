import QtQuick
import Qt.labs.platform as Native
import Hyperbox
import Hyperbox.Ui

// The native menu bar on macOS (Main.qml makes it there only): the app menu (About, Settings,
// Quit, which Cocoa places by their roles), File, Edit, View, Window and Help. The items call the
// window's own entry points, so a menu, the keyboard and the palette do the same thing.
// Menu titles follow the macOS convention of title case.
Native.MenuBar {
    id: bar
    required property var host

    // An item takes an action's first key; the KeyActions with `firstKeyInMenu` take the others.
    function firstKey(action) {
        return Keymap.sequences(action)[0] ?? ""
    }
    // Cocoa takes a menu key before Qt sees it. Keep it only when Edit can run the action.
    // Otherwise the list, the preview or the signature sheet needs the key itself.
    readonly property Item focused: host.frontWindow().activeFocusItem
    component EditItem: Native.MenuItem {
        required property string method
        required property int key
        shortcut: typeof bar.focused?.[method] === "function" ? key : ""
        onTriggered: {
            const item = bar.focused
            if (item && typeof item[method] === "function") item[method]()
        }
    }

    Native.Menu {
        title: qsTr("File")
        Native.MenuItem { text: qsTr("About Hyperbox"); role: Native.MenuItem.AboutRole; onTriggered: bar.host.openSettingsSection(qsTr("About")) }
        Native.MenuItem { text: qsTr("Settings…"); role: Native.MenuItem.PreferencesRole; shortcut: bar.firstKey("app.settings"); onTriggered: bar.host.toggleSettings() }
        Native.MenuItem { text: qsTr("Quit Hyperbox"); role: Native.MenuItem.QuitRole; shortcut: bar.firstKey("app.quit"); onTriggered: bar.host.requestQuit() }
        Native.MenuItem { text: qsTr("New Message"); shortcut: bar.firstKey("app.newMessage"); enabled: bar.host.mailReady; onTriggered: bar.host.composeFromLaunch() }
    }
    Native.Menu {
        title: qsTr("Edit")
        EditItem { text: qsTr("Undo"); key: StandardKey.Undo; method: "undo" }
        EditItem { text: qsTr("Redo"); key: StandardKey.Redo; method: "redo" }
        Native.MenuSeparator {}
        EditItem { text: qsTr("Cut"); key: StandardKey.Cut; method: "cut" }
        EditItem { text: qsTr("Copy"); key: StandardKey.Copy; method: "copy" }
        EditItem { text: qsTr("Paste"); key: StandardKey.Paste; method: "paste" }
        EditItem { text: qsTr("Select All"); key: StandardKey.SelectAll; method: "selectAll" }
    }
    Native.Menu {
        title: qsTr("View")
        Native.MenuItem { text: qsTr("Mail"); enabled: bar.host.mailReady; onTriggered: bar.host.showWorkspaceFromMenu(false) }
        Native.MenuItem { text: qsTr("Calendar"); enabled: bar.host.mailReady; onTriggered: bar.host.showWorkspaceFromMenu(true) }
        Native.MenuSeparator {}
        Native.MenuItem { text: qsTr("Command Palette"); shortcut: bar.firstKey("app.commandPalette"); enabled: bar.host.mailReady; onTriggered: bar.host.openPalette() }
        Native.MenuItem { text: qsTr("Toggle Sidebar"); enabled: bar.host.mailReady; onTriggered: bar.host.toggleNavigation() }
    }
    Native.Menu {
        title: qsTr("Window")
        Native.MenuItem { text: qsTr("Minimize"); shortcut: bar.firstKey("app.minimize"); onTriggered: bar.host.frontWindow().showMinimized() }
        Native.MenuItem {
            text: qsTr("Zoom")
            onTriggered: {
                const front = bar.host.frontWindow()
                if (front.visibility === Window.Maximized) front.showNormal()
                else front.showMaximized()
            }
        }
    }
    Native.Menu {
        title: qsTr("Help")
        Native.MenuItem { text: qsTr("Keyboard Shortcuts"); enabled: bar.host.mailReady; onTriggered: bar.host.openShortcuts("app_menu") }
        Native.MenuItem { text: qsTr("Report a Problem"); onTriggered: Qt.openUrlExternally(AppInfo.reportUrl) }
        Native.MenuItem { text: qsTr("Hyperbox Website"); onTriggered: Qt.openUrlExternally("https://hyperbox.email") }
    }
}
