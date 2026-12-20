import QtQuick
import Hyperbox.Ui

// An account's mark (AccountMark README), in its color (tone 1 … 12, Theme.accountColor):
// - a dot (the default), 8 px or `dotSize`;
// - its icon: `iconPath` (the account's icon, saved with it) or `icon` (a name in Icons.qml), drawn
//   at `size` (14 px) in the color, stroke 2;
// - its first letter, `letter`, on a disc of the color, when `glyph` is set and the account has no
//   icon.
// `color` replaces the tone's color with another (a calendar's own). With `label`, the account's
// name follows it.
Row {
    id: root

    property int tone: 1
    property color color: "transparent"
    property string label
    property int dotSize: 8
    // Draws the icon or the letter in place of the dot.
    property bool glyph: false
    property string icon
    property string iconPath
    property string letter
    property url avatar
    property int size: 14

    readonly property color tint: color.a > 0 ? color : Theme.accountColor(tone)
    readonly property bool hasIcon: iconPath !== "" || icon !== ""
    readonly property bool hasAvatar: avatar.toString().length > 0

    spacing: 6
    Accessible.role: Accessible.StaticText
    Accessible.name: label

    Avatar {
        visible: root.hasAvatar
        anchors.verticalCenter: parent.verticalCenter
        size: root.size
        name: root.label !== "" ? root.label : root.letter
        photoSource: root.avatar
    }

    Rectangle {
        visible: !root.hasAvatar && !root.glyph
        anchors.verticalCenter: parent.verticalCenter
        width: root.dotSize
        height: root.dotSize
        radius: root.dotSize / 2
        color: root.tint
        border.width: 0
    }

    Icon {
        visible: !root.hasAvatar && root.glyph && root.hasIcon
        anchors.verticalCenter: parent.verticalCenter
        name: root.icon
        path: root.iconPath
        size: root.size
        stroke: 2
        color: root.tint
    }

    // The letter on a disc of the color, as the rail's disc (600, 64% of the disc).
    Rectangle {
        visible: !root.hasAvatar && root.glyph && !root.hasIcon
        anchors.verticalCenter: parent.verticalCenter
        width: root.size
        height: root.size
        radius: root.size / 2
        color: root.tint
        Text {
            anchors.centerIn: parent
            font.family: Theme.fontSans
            font.pixelSize: Math.round(root.size * 0.64)
            font.weight: 600
            color: Theme.islands ? Theme.island : Theme.canvas
            renderType: Text.NativeRendering
            text: root.letter
        }
    }

    Label {
        visible: root.label !== ""
        anchors.verticalCenter: parent.verticalCenter
        style: Theme.text.caption
        color: Theme.fgMuted
        text: root.label
    }
}
