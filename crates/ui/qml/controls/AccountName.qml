import QtQuick
import Hyperbox.Ui

// An account by its display name, with its dot and, where it helps, its address:
// AccountName { tone: 1; name: "Gmail"; address: "hossam@example.com" }
Row {
    id: root

    property int tone: 1
    property string name
    property string address
    property QtObject style: Theme.text.caption

    spacing: 6
    Accessible.role: Accessible.StaticText
    Accessible.name: address ? name + ", " + address : name

    AccountMark {
        anchors.verticalCenter: parent.verticalCenter
        tone: root.tone
    }
    Label {
        anchors.verticalCenter: parent.verticalCenter
        style: root.style
        text: root.name
    }
    Label {
        visible: root.address !== ""
        anchors.verticalCenter: parent.verticalCenter
        style: root.style
        color: Theme.fgSubtle
        text: root.address
    }
}
