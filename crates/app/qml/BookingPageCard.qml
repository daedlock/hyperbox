import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// .pv: the public booking page as people see it, at its real type size: the link in an address
// bar, the host, the event types on the page, "Booked with Hyperbox".
Surface {
    id: root
    level: Theme.shadow.card
    radius: Theme.radiusLg
    color: Theme.surfaceCard
    property string slug
    property string name
    property string welcome: qsTr("Pick a time that works for you.")
    // [{ title, meta, color }]
    property var types: []
    implicitHeight: column.implicitHeight
    // The drawing column of the setup's grid (880 − 360 − 48), never narrower than the week.
    implicitWidth: 472
    Layout.minimumWidth: 352

    ColumnLayout {
        id: column
        anchors { left: parent.left; right: parent.right; top: parent.top }
        spacing: 0
        // .pv__bar: the link in a pill, centered; a line under it.
        Item {
            Layout.fillWidth: true
            implicitHeight: 46
            Rectangle {
                anchors.centerIn: parent
                implicitWidth: urlRow.implicitWidth + 24
                implicitHeight: 26
                radius: 13
                color: BookingKit.well
                RowLayout {
                    id: urlRow
                    anchors.centerIn: parent
                    spacing: 6
                    Icon { name: "lock"; size: 12; color: Theme.fgSubtle }
                    Label {
                        style: Theme.text.caption
                        color: Theme.fgSubtle
                        textFormat: Text.StyledText
                        text: BookingKit.base + "<span style='font-weight:500;color:" + Theme.fg + "'>" + (root.slug || qsTr("your-name")) + "</span>"
                    }
                }
            }
        }
        Separator { Layout.fillWidth: true }
        // .pv__body: padding 28px 28px 20px, gap 20px.
        ColumnLayout {
            Layout.fillWidth: true
            Layout.margins: 28
            Layout.bottomMargin: 20
            spacing: 20
            RowLayout {
                Layout.fillWidth: true
                spacing: 14
                Rectangle {
                    Layout.alignment: Qt.AlignTop
                    implicitWidth: 44; implicitHeight: 44; radius: 22
                    color: Theme.surfaceSelected
                    Label { anchors.centerIn: parent; style: Theme.text.heading; font.pixelSize: Theme.px(15); color: Theme.fg; text: BookingKit.initials(root.name) }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0
                    Label { Layout.fillWidth: true; style: Theme.text.subtitle; font.pixelSize: Theme.px(17); lineHeight: Theme.px(24); font.letterSpacing: -0.17; elide: Text.ElideRight; text: root.name.trim() || qsTr("Your name") }
                    Label { Layout.fillWidth: true; style: Theme.text.row; lineHeight: Theme.px(20); color: Theme.fgMuted; wrapMode: Text.WordWrap; text: root.welcome }
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 8
                Repeater {
                    model: root.types
                    delegate: Rectangle {
                        id: type
                        required property var modelData
                        Layout.fillWidth: true
                        implicitHeight: 56
                        radius: Theme.radiusMd
                        color: "transparent"
                        border.width: 1
                        border.color: Theme.lineStrong
                        clip: true
                        Rectangle { width: 3; height: parent.height; color: BookingKit.color(type.modelData.color) }
                        RowLayout {
                            anchors { fill: parent; leftMargin: 18; rightMargin: 14 }
                            spacing: 12
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                Label { Layout.fillWidth: true; style: Theme.text.heading; elide: Text.ElideRight; text: type.modelData.title }
                                Label { Layout.fillWidth: true; style: Theme.text.caption; color: Theme.fgMuted; elide: Text.ElideRight; text: type.modelData.meta }
                            }
                            Icon { name: "chevron-right"; size: 16; color: Theme.fgSubtle }
                        }
                    }
                }
            }
        }
        Label {
            Layout.alignment: Qt.AlignHCenter
            Layout.bottomMargin: 18
            style: Theme.text.caption
            color: Theme.fgSubtle
            text: qsTr("Booked with Hyperbox")
        }
    }
}
