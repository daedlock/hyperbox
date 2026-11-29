import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// One setting: its name and what it does on the left, its control on the right, a line above.
//     SettingRow { title: qsTr("Theme"); description: qsTr("…"); Segmented { … } }
// The controls stack top-left with 12 px between them.
ColumnLayout {
    id: root

    property string title
    property string description
    default property alias controls: control.data
    property alias labelContent: labelColumn.data

    Layout.fillWidth: true
    Layout.maximumWidth: 880
    spacing: 0

    Separator { Layout.fillWidth: true }

    // .hb-setting: columns minmax(0, 300px) and minmax(0, 1fr), gap 32px, padding 18px 0.
    RowLayout {
        Layout.fillWidth: true
        Layout.topMargin: 18
        Layout.bottomMargin: 18
        spacing: 32

        ColumnLayout {
            id: labelColumn
            Layout.preferredWidth: 300
            Layout.maximumWidth: 300
            Layout.alignment: Qt.AlignTop
            spacing: 4
            // .hb-setting__title: 600 14px/20px.
            Label {
                Layout.fillWidth: true
                visible: root.title !== ""
                style: Theme.text.heading
                color: Theme.fg
                wrapMode: Text.WordWrap
                text: root.title
            }
            // .hb-setting__desc: 400 12px/16px, fg-muted.
            Label {
                Layout.fillWidth: true
                visible: root.description !== ""
                style: Theme.text.caption
                color: Theme.fgMuted
                wrapMode: Text.WordWrap
                text: root.description
            }
        }

        ColumnLayout {
            id: control
            Layout.fillWidth: true
            Layout.alignment: Qt.AlignTop
            spacing: 12
        }
    }
}
