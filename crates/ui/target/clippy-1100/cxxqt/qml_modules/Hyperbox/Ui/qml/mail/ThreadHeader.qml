import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The subject of an open thread, its account and its folders.
// ThreadHeader { subject: "Flight change for Friday"; tone: 1; account: "Gmail"; address: "…"; folders: ["Inbox", "Travel"] }
// `starred`: a filled star after the subject, on its first line.
ColumnLayout {
    id: root

    property string subject
    property int tone: 1
    property string account
    property string address
    property var folders: []
    property bool starred: false

    // .hb-threadhead: gap 8px; margin-bottom 14px (the parent's spacing comes on top).
    spacing: 8

    RowLayout {
        Layout.fillWidth: true
        spacing: 8
        Label {
            Layout.fillWidth: true
            Layout.maximumWidth: Math.ceil(implicitWidth)
            style: Theme.text.title
            wrapMode: Text.Wrap
            text: root.subject
            Accessible.role: Accessible.Heading
        }
        Icon {
            objectName: "headerStar"
            visible: root.starred
            Layout.alignment: Qt.AlignTop
            Layout.topMargin: (Theme.text.title.lineHeight - size) / 2
            name: "star-fill"
            size: 16
        }
        Item { Layout.fillWidth: true }
    }
    // .hb-threadhead__meta: gap 6px; the account name has 4 px more after it.
    RowLayout {
        Layout.fillWidth: false
        Layout.bottomMargin: 14
        spacing: 6
        AccountName {
            Layout.rightMargin: 4
            // The window font (.hb-window: 13px), which the meta line inherits.
            style: Theme.text.control
            tone: root.tone
            name: root.account
            address: root.address
        }
        Repeater {
            model: root.folders
            delegate: Badge {
                required property string modelData
                text: modelData
            }
        }
    }
}
