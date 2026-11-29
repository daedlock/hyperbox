import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

GridLayout {
    id: root

    property bool calendar: false
    property bool compact: false
    signal mailRequested(int reason)
    signal calendarRequested(int reason)

    columns: compact ? 1 : 2
    columnSpacing: 2
    rowSpacing: Theme.space1

    function focusDestination(reason = Qt.TabFocusReason) {
        const current = calendar ? calendarButton : mailButton
        current.forceActiveFocus(reason)
    }

    component ModeButton: T.AbstractButton {
        id: button
        required property bool current
        required property string symbol
        required property string shortcutLabel

        Layout.fillWidth: !root.compact
        Layout.minimumWidth: root.compact ? 36 : 0
        Layout.preferredWidth: root.compact ? 36 : 0
        Layout.preferredHeight: root.compact ? 36 : Theme.controlMd
        padding: 0
        hoverEnabled: true
        focusPolicy: Qt.StrongFocus
        // A click on the already-focused item leaves Qt's focusReason unchanged.
        property int activationReason: Qt.TabFocusReason
        TapHandler { onPressedChanged: if (pressed) button.activationReason = Qt.MouseFocusReason }
        Keys.onPressed: event => { button.activationReason = Qt.TabFocusReason; event.accepted = false }
        Accessible.role: Accessible.PageTab
        Accessible.name: text
        Accessible.selected: current
        Accessible.description: shortcutLabel

        contentItem: Item {
            Row {
                anchors.centerIn: parent
                spacing: Theme.space2
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    name: button.symbol
                    size: 16
                    color: button.current || button.hovered || button.down ? Theme.fg : Theme.fgMuted
                }
                Label {
                    visible: !root.compact
                    anchors.verticalCenter: parent.verticalCenter
                    width: Math.min(implicitWidth, Math.max(0, button.availableWidth - 32))
                    style: Theme.text.label
                    color: button.current || button.hovered || button.down ? Theme.fg : Theme.fgMuted
                    text: button.text
                    elide: Text.ElideRight
                }
            }
        }

        background: Rectangle {
            radius: Theme.radiusMd
            color: button.down ? Theme.navPressed : button.current ? Theme.navSelected
                : button.hovered ? Theme.navHover : "transparent"
            StateFade on color { instant: () => button.down || button.hovered }
            // Compact only: a bar at the left edge marks the current mode.
            Rectangle {
                visible: button.current && root.compact
                width: 2
                height: 14
                anchors.left: parent.left
                anchors.leftMargin: 2
                anchors.verticalCenter: parent.verticalCenter
                radius: 1
                color: Theme.fgSubtle
            }
            FocusRing { visible: button.visualFocus; radius: parent.radius }
        }

        Tooltip {
            x: root.compact ? button.width + Theme.space2 : Math.round((button.width - width) / 2)
            y: root.compact ? Math.round((button.height - height) / 2) : -height - Theme.space1
            visible: button.hovered || button.visualFocus
            text: button.text
            kbd: button.shortcutLabel
        }
    }

    ModeButton {
        id: mailButton
        objectName: "mailModeButton"
        text: qsTr("Mail")
        symbol: "mail"
        shortcutLabel: "G M"
        current: !root.calendar
        onClicked: root.mailRequested(activationReason)
    }
    ModeButton {
        id: calendarButton
        objectName: "calendarModeButton"
        text: qsTr("Calendar")
        symbol: "calendar"
        shortcutLabel: "G C"
        current: root.calendar
        onClicked: root.calendarRequested(activationReason)
    }
}
