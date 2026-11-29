import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

Button {
    id: control
    required property bool added
    Layout.fillWidth: true
    variant: "ghost"
    icon.name: added ? "check" : "plus"
    text: added ? qsTr("Google Meet added") : qsTr("Add Google Meet")
    Accessible.checkable: true
    Accessible.checked: added
    leftPadding: 0
    rightPadding: 0
    leftInset: -Theme.space2
    rightInset: -Theme.space2
    contentItem: CalendarFormRow {
        iconName: control.icon.name
        Label {
            Layout.fillWidth: true
            style: Theme.text.control
            color: control.foreground
            text: control.text
        }
    }
}
