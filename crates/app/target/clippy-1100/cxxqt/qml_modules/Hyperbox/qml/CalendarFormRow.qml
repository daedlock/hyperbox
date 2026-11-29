import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// All values, including continuation rows without an icon, share this text column.
Item {
    id: row
    property string iconName
    readonly property int contentOffset: 16 + Theme.space3
    default property alias controls: values.data

    Layout.fillWidth: true
    implicitWidth: contentOffset + values.implicitWidth
    implicitHeight: Math.max(Theme.controlMd, values.implicitHeight)
    Icon {
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        name: row.iconName
        visible: name !== ""
        size: 16
        color: Theme.fgMuted
    }
    RowLayout {
        id: values
        anchors.left: parent.left
        anchors.leftMargin: row.contentOffset
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: Theme.space2
    }
}
