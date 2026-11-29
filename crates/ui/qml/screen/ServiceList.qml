import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// What an account syncs and the state of each part (design system ServiceList; artboards
// AccountProvider, Fix*): Mail, Sending, Calendar, in the Services row of the account page.
//     ServiceList { services: [{ name: qsTr("Mail"), state: "paused", detail: qsTr("paused until you sign in") }, …] }
// `state`: ok (a check in success), paused (an alert in danger: the person must act) or info
// (an info mark: it works another way). The detail is one line cut at its end; the whole text
// is its tooltip. A state change swaps the mark and the text in place, with no motion.
ColumnLayout {
    id: root

    property string label: qsTr("Services")
    // [{ name, state?, detail }]
    property var services: []

    Layout.fillWidth: true
    Layout.maximumWidth: 440
    spacing: 0
    Accessible.role: Accessible.List
    Accessible.name: label

    Repeater {
        model: root.services
        delegate: ColumnLayout {
            id: row
            required property var modelData
            required property int index
            readonly property string state: modelData.state ?? "ok"
            Layout.fillWidth: true
            spacing: 0
            Accessible.role: Accessible.ListItem
            Accessible.name: modelData.name + ", " + modelData.detail

            Separator {
                visible: row.index > 0
                Layout.fillWidth: true
            }
            // .hb-service: min-height 36px; columns 16px 72px 1fr auto, gap 10px.
            RowLayout {
                Layout.fillWidth: true
                Layout.minimumHeight: 36
                spacing: 10

                Icon {
                    Layout.preferredWidth: 16
                    name: row.state === "paused" ? "alert" : row.state === "info" ? "info" : "check"
                    size: 14
                    color: row.state === "paused" ? Theme.danger : row.state === "info" ? Theme.fgMuted : Theme.success
                }
                Label {
                    Layout.minimumWidth: 72
                    Layout.preferredWidth: 72
                    Layout.maximumWidth: 72
                    style: Theme.text.row
                    font.weight: Font.Medium
                    color: Theme.fg
                    elide: Text.ElideRight
                    text: row.modelData.name
                }
                Label {
                    id: detail
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    style: Theme.text.caption
                    lineHeight: 18
                    color: Theme.fgMuted
                    elide: Text.ElideRight
                    text: row.modelData.detail
                    HoverHandler { id: detailHover }
                    Loader {
                        active: detailHover.hovered && detail.truncated
                        sourceComponent: Tooltip {
                            visible: true
                            text: row.modelData.detail
                        }
                    }
                }
            }
        }
    }
}
