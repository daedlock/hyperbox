import QtQuick
import Hyperbox.Ui

// The agent mark of Settings › AI (.ag-tile): an icon on the Avatar's fill and ring, so it
// matches the account marks. 32 px (a list row, radius-md), 40 px (a page head, radius-lg) or
// 28 px (a column of the access table, round).
//     AgentTile { size: 40 }
Rectangle {
    id: root

    property int size: 32
    property string icon: "bot"

    implicitWidth: size
    implicitHeight: size
    radius: size === 28 ? 14 : size === 40 ? Theme.radiusLg : Theme.radiusMd
    color: Theme.surfacePressed
    border.width: 1
    border.color: Theme.line

    Icon {
        anchors.centerIn: parent
        name: root.icon
        size: root.size === 28 ? 14 : root.size === 40 ? 18 : 15
        color: Theme.fgMuted
    }
}
