import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Pinned flush with the bottom of a workspace sidebar or rail.
ColumnLayout {
    id: root

    property bool calendar: false
    property bool compact: false
    property bool showToggle: true
    property bool showMore: true
    property bool settingsCurrent: false
    property bool utilitiesEnabled: true

    signal mailRequested(int reason)
    signal calendarRequested(int reason)
    signal settingsRequested(int reason)
    signal moreRequested(Item button)
    signal toggleRequested(int reason)

    Layout.fillWidth: true
    spacing: 0

    function focusSettings(reason = Qt.TabFocusReason) { settings.item?.forceActiveFocus(reason) }
    function focusDestination(reason = Qt.TabFocusReason) { destinations.focusDestination(reason) }
    function focusToggle(reason = Qt.TabFocusReason) {
        if (showToggle) toggleButton.forceActiveFocus(reason)
        else focusDestination(reason)
    }

    // Track the event that activated a utility, even when Qt keeps its old focus reason.
    component ActivationOrigin: TapHandler {
        property int reason: Qt.TabFocusReason
        onPressedChanged: if (pressed) reason = Qt.MouseFocusReason
    }

    Loader {
        id: more
        enabled: root.utilitiesEnabled
        active: root.showMore
        visible: active
        Layout.fillWidth: !root.compact
        Layout.alignment: Qt.AlignHCenter
        Layout.leftMargin: root.compact ? 0 : Theme.space2
        Layout.rightMargin: Layout.leftMargin
        Layout.bottomMargin: Theme.space1
        sourceComponent: root.compact ? moreRail : moreRow
        Component {
            id: moreRail
            RailItem {
                objectName: "workspaceMore"; icon.name: "more"; text: qsTr("More")
                onClicked: root.moreRequested(this)
            }
        }
        Component {
            id: moreRow
            SidebarItem {
                objectName: "workspaceMore"; icon.name: "more"; text: qsTr("More")
                onClicked: root.moreRequested(this)
            }
        }
    }

    Separator {}

    MailCalendarSwitch {
        id: destinations
        Layout.alignment: Qt.AlignHCenter
        Layout.fillWidth: !root.compact
        Layout.leftMargin: root.compact ? 0 : Theme.space2
        Layout.rightMargin: Layout.leftMargin
        Layout.topMargin: Theme.space2
        Layout.bottomMargin: root.compact ? Theme.space1 : Theme.space1 + 1
        compact: root.compact
        calendar: root.calendar
        onMailRequested: reason => root.mailRequested(reason)
        onCalendarRequested: reason => root.calendarRequested(reason)
    }

    GridLayout {
        Layout.alignment: Qt.AlignHCenter
        Layout.fillWidth: !root.compact
        Layout.leftMargin: root.compact ? 0 : Theme.space2
        Layout.rightMargin: Layout.leftMargin
        Layout.bottomMargin: root.compact ? Theme.space3 : Theme.space2
        columns: root.compact ? 1 : 2
        rowSpacing: Theme.space1
        columnSpacing: Theme.space1

        Loader {
            id: settings
            enabled: root.utilitiesEnabled
            Layout.fillWidth: !root.compact
            Layout.alignment: Qt.AlignHCenter | Qt.AlignVCenter
            sourceComponent: root.compact ? settingsRail : settingsRow
            Component {
                id: settingsRail
                RailItem {
                    ActivationOrigin { id: railPress }
                    Keys.onPressed: event => { railPress.reason = Qt.TabFocusReason; event.accepted = false }
                    objectName: "workspaceSettings"; icon.name: "settings"; text: qsTr("Settings")
                    kbd: Keymap.hint("app.settings"); current: root.settingsCurrent
                    onClicked: root.settingsRequested(railPress.reason)
                }
            }
            Component {
                id: settingsRow
                SidebarItem {
                    ActivationOrigin { id: rowPress }
                    Keys.onPressed: event => { rowPress.reason = Qt.TabFocusReason; event.accepted = false }
                    objectName: "workspaceSettings"; icon.name: "settings"; text: qsTr("Settings")
                    kbd: Keymap.hint("app.settings"); current: root.settingsCurrent
                    onClicked: root.settingsRequested(rowPress.reason)
                }
            }
        }
        IconButton {
            onNav: true
            id: toggleButton
            ActivationOrigin { id: togglePress }
            Keys.onPressed: event => { togglePress.reason = Qt.TabFocusReason; event.accepted = false }
            objectName: "workspaceToggle"
            visible: root.showToggle
            Layout.alignment: Qt.AlignHCenter
            icon.name: "sidebar"
            text: root.compact ? qsTr("Expand sidebar") : qsTr("Collapse sidebar")
            kbd: Keymap.hint("workspace.toggleSidebar")
            tooltipAbove: true
            onClicked: root.toggleRequested(togglePress.reason)
        }
    }
}
