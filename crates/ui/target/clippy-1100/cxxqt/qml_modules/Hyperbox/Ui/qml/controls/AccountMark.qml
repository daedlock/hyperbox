import QtQuick
import Hyperbox.Ui

// The colored mark of an account: a dot (tones 1 … 4, acct-1 … acct-4) or, for a fifth to eighth
// account, a 2 px ring in the same colors (tones 5 … 8, .hb-acct--5 …). With `label`, the account's
// name follows it.
Row {
    id: root

    property int tone: 1
    // A calendar's own color (HB-201), a dot in place of the tone's mark.
    property color color: "transparent"
    property string label
    property int dotSize: 8

    spacing: 6
    Accessible.role: Accessible.StaticText
    Accessible.name: label

    Rectangle {
        anchors.verticalCenter: parent.verticalCenter
        width: root.dotSize
        height: root.dotSize
        radius: root.dotSize / 2
        readonly property bool own: root.color.a > 0
        readonly property color tint: own ? root.color
            : [Theme.acct1, Theme.acct2, Theme.acct3, Theme.acct4][(root.tone - 1) % 4] ?? Theme.acct1
        readonly property bool ring: root.tone > 4 && !own
        color: ring ? "transparent" : tint
        border.width: ring ? 2 : 0
        border.color: tint
    }

    Label {
        visible: root.label !== ""
        anchors.verticalCenter: parent.verticalCenter
        style: Theme.text.caption
        color: Theme.fgMuted
        text: root.label
    }
}
