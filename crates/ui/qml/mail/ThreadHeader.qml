import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The subject of an open thread, its account and its folders.
// ThreadHeader { subject: "Flight change for Friday"; tone: 1; account: "Gmail"; address: "…"; folders: ["Inbox", "Travel"] }
// `starred`: a filled star after the subject, on its first line. `noReply`: a "No reply yet"
// badge in warning leads the meta line (a "Remind me if no reply" reminder brought it back).
ColumnLayout {
    id: root

    property string subject
    property int tone: 1
    // The account's icon (path data), first letter, or avatar: its mark before its name.
    property string accountIconPath
    property string accountLetter
    property url accountAvatar
    property string account
    property string address
    property var folders: []
    property bool starred: false
    property bool noReply: false
    // The subject line: ReaderPane shows the subject in its toolbar once this has scrolled away.
    readonly property alias title: subjectLine

    // .hb-threadhead: gap 8px; margin-bottom 14px (the parent's spacing comes on top).
    spacing: 8

    RowLayout {
        Layout.fillWidth: true
        spacing: 8
        Label {
            id: subjectLine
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
    // .hb-threadhead__meta: gap 6px; the account name has 4 px more after it. Folders that do
    // not fit go on to a next line, never out of the reader.
    Flow {
        Layout.fillWidth: true
        Layout.bottomMargin: 14
        spacing: 6
        Badge {
            objectName: "noReplyBadge"
            visible: root.noReply
            tone: "warning"
            icon: "bell"
            text: qsTr("No reply yet")
        }
        // As tall as a folder badge, so the name and the badges share their middle line.
        Item {
            implicitWidth: account.implicitWidth + 4
            implicitHeight: Math.max(account.implicitHeight, folders.count ? folders.itemAt(0).implicitHeight : 0)
            AccountName {
                id: account
                anchors.verticalCenter: parent.verticalCenter
                // The window font (.hb-window: 13px), which the meta line inherits.
                style: Theme.text.control
                tone: root.tone
                iconPath: root.accountIconPath
                letter: root.accountLetter
                avatar: root.accountAvatar
                name: root.account
                address: root.address
            }
        }
        Repeater {
            id: folders
            model: root.folders
            delegate: Badge {
                required property string modelData
                text: modelData
            }
        }
    }
}
