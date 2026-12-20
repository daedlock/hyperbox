import QtQuick
import Hyperbox.Ui

// An account by its display name, with its mark and, where it helps, its address:
// AccountName { tone: 1; name: "Gmail"; address: "sam@example.com" }
// With `iconPath` or `letter`, the mark is the account's icon or first letter at 12 px
// (AccountMark), as the reader's header shows it.
Row {
    id: root

    property int tone: 1
    property string iconPath
    property string letter
    property url avatar
    property string name
    property string address
    property QtObject style: Theme.text.caption

    spacing: 6
    Accessible.role: Accessible.StaticText
    Accessible.name: address ? name + ", " + address : name

    AccountMark {
        anchors.verticalCenter: parent.verticalCenter
        tone: root.tone
        glyph: root.iconPath !== "" || root.letter !== ""
        iconPath: root.iconPath
        letter: root.letter
        avatar: root.avatar
        size: root.avatar.toString().length > 0 ? 15 : 12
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
