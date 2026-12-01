import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The card of one settings group: rows on the card surface, a 1 px line-strong edge, radius 12.
// Rows draw their own inset lines between them.
//     SettingCard { SettingRow { … } SettingRow { … } SettingAddRow { text: qsTr("Add account") } }
Rectangle {
    id: root

    default property alias rows: column.data

    Layout.fillWidth: true
    implicitWidth: column.implicitWidth + 2
    implicitHeight: column.implicitHeight + 2
    radius: Theme.radiusLg
    color: Theme.surfaceCard
    border.width: 1
    border.color: Theme.lineStrong

    ColumnLayout {
        id: column
        anchors { fill: parent; margins: 1 }
        spacing: 0
    }
}
