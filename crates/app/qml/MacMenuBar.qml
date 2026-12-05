import QtQuick
import QtWebEngine
import Qt.labs.platform as Platform
import Hyperbox

// The native menu bar on macOS (Main.qml makes it there only): the app menu (About, Settings,
// Quit, which Cocoa places by their roles), File, Edit, View, Window and Help. The items call the
// window's own entry points, so a menu, the keyboard and the palette do the same thing. Edit's
// items forward to the focused text or web view: a menu key equivalent fires before the key
// reaches the window, so without the forward Cmd+C would copy nothing. Menu titles follow the
// macOS convention of title case.
Platform.MenuBar {
    id: bar
    required property var host

    function editFocused(method, webAction) {
        const item = host.activeFocusItem
        if (!item) return
        if (typeof item[method] === "function") item[method]()
        else if (typeof item.triggerWebAction === "function") item.triggerWebAction(webAction)
    }

    Platform.Menu {
        title: qsTr("File")
        Platform.MenuItem { text: qsTr("About Hyperbox"); role: Platform.MenuItem.AboutRole; onTriggered: bar.host.openSettingsSection(qsTr("About")) }
        Platform.MenuItem { text: qsTr("Settings…"); role: Platform.MenuItem.PreferencesRole; shortcut: "Ctrl+,"; onTriggered: bar.host.toggleSettings() }
        Platform.MenuItem { text: qsTr("Quit Hyperbox"); role: Platform.MenuItem.QuitRole; shortcut: "Ctrl+Q"; onTriggered: bar.host.requestQuit() }
        Platform.MenuItem { text: qsTr("New Message"); shortcut: "Ctrl+N"; enabled: bar.host.mailReady; onTriggered: bar.host.composeFromLaunch() }
    }
    Platform.Menu {
        title: qsTr("Edit")
        Platform.MenuItem { text: qsTr("Undo"); shortcut: StandardKey.Undo; onTriggered: bar.editFocused("undo", WebEngineView.Undo) }
        Platform.MenuItem { text: qsTr("Redo"); shortcut: StandardKey.Redo; onTriggered: bar.editFocused("redo", WebEngineView.Redo) }
        Platform.MenuSeparator {}
        Platform.MenuItem { text: qsTr("Cut"); shortcut: StandardKey.Cut; onTriggered: bar.editFocused("cut", WebEngineView.Cut) }
        Platform.MenuItem { text: qsTr("Copy"); shortcut: StandardKey.Copy; onTriggered: bar.editFocused("copy", WebEngineView.Copy) }
        Platform.MenuItem { text: qsTr("Paste"); shortcut: StandardKey.Paste; onTriggered: bar.editFocused("paste", WebEngineView.Paste) }
        Platform.MenuItem { text: qsTr("Select All"); shortcut: StandardKey.SelectAll; onTriggered: bar.editFocused("selectAll", WebEngineView.SelectAll) }
    }
    Platform.Menu {
        title: qsTr("View")
        Platform.MenuItem { text: qsTr("Mail"); enabled: bar.host.mailReady; onTriggered: bar.host.showWorkspaceFromMenu(false) }
        Platform.MenuItem { text: qsTr("Calendar"); enabled: bar.host.mailReady; onTriggered: bar.host.showWorkspaceFromMenu(true) }
        Platform.MenuSeparator {}
        Platform.MenuItem { text: qsTr("Command Palette"); shortcut: "Ctrl+K"; enabled: bar.host.mailReady; onTriggered: bar.host.openPalette() }
        Platform.MenuItem { text: qsTr("Toggle Sidebar"); enabled: bar.host.mailReady; onTriggered: bar.host.toggleNavigation() }
    }
    Platform.Menu {
        title: qsTr("Window")
        Platform.MenuItem { text: qsTr("Minimize"); shortcut: "Ctrl+M"; onTriggered: bar.host.showMinimized() }
        Platform.MenuItem { text: qsTr("Zoom"); onTriggered: bar.host.visibility === Window.Maximized ? bar.host.showNormal() : bar.host.showMaximized() }
    }
    Platform.Menu {
        title: qsTr("Help")
        Platform.MenuItem { text: qsTr("Keyboard Shortcuts"); enabled: bar.host.mailReady; onTriggered: bar.host.openShortcuts() }
        Platform.MenuItem { text: qsTr("Report a Problem"); onTriggered: Qt.openUrlExternally(AppInfo.reportUrl) }
        Platform.MenuItem { text: qsTr("Hyperbox Website"); onTriggered: Qt.openUrlExternally("https://hyperbox.email") }
    }
}
