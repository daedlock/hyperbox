import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// A settings group: its heading (17/24 at 500), an optional sub line, then its card 12 px below.
//     SettingGroup { title: qsTr("Mail list"); SettingCard { … } }
// No title: the card alone (a link card, a danger card under its own heading is still a group).
ColumnLayout {
    id: root

    property string title
    property string subtitle
    default property alias content: body.data

    Layout.fillWidth: true
    spacing: 0
    Accessible.role: Accessible.Grouping
    Accessible.name: title

    Label {
        visible: root.title !== ""
        Layout.fillWidth: true
        style: Theme.text.subtitle
        font.pixelSize: Theme.px(17)
        font.weight: 500
        lineHeight: Theme.px(24)
        color: Theme.fg
        wrapMode: Text.WordWrap
        text: root.title
        Accessible.role: Accessible.Heading
    }
    Label {
        visible: root.subtitle !== ""
        Layout.fillWidth: true
        Layout.topMargin: 2
        style: Theme.text.row
        color: Theme.fgSubtle
        wrapMode: Text.WordWrap
        text: root.subtitle
    }
    ColumnLayout {
        id: body
        Layout.fillWidth: true
        Layout.topMargin: root.title !== "" ? 12 : 0
        spacing: 0
    }
}
