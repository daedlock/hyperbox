import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// What an account syncs and the state of each part (design system ServiceList; artboards
// AccountProvider, Fix*): Mail, Sending, Calendar, in the Services row of the account page.
//     ServiceList { services: [{ name: qsTr("Mail"), state: "paused", detail: qsTr("paused until you sign in") }, …] }
// `state`: ok (a check in success), paused (an alert in danger: the person must act), info (an
// info mark: it works another way), off (a quiet dot: not turned on) or run (a spinner: it runs).
// The detail is one line cut at its end; the whole text is its tooltip. A state change swaps the
// mark and the text in place, with no motion.
// A row with `tone` is an account (artboard CalendarOnboard: the accounts to connect): its mark is
// the account dot, unless it runs, and its name takes the width it needs. A row's `action`
// ({ label, variant?, icon?, disabled? }, ghost by default) is a small button at its end.
ColumnLayout {
    id: root

    property string label: qsTr("Services")
    // [{ name, state?, detail, tone?, action? }]
    property var services: []
    readonly property bool accounts: services.some(service => service.tone)
    signal actionClicked(int index)

    // For tests: the action button of a row, by index.
    function actionButton(index) { return rows.itemAt(index)?.button ?? null }

    Layout.fillWidth: true
    Layout.maximumWidth: 440
    spacing: 0
    Accessible.role: Accessible.List
    Accessible.name: label

    Repeater {
        id: rows
        model: root.services
        delegate: ColumnLayout {
            id: row
            required property var modelData
            required property int index
            readonly property string state: modelData.state ?? "ok"
            readonly property var action: modelData.action ?? null
            readonly property alias button: button
            Layout.fillWidth: true
            spacing: 0
            Accessible.role: Accessible.ListItem
            Accessible.name: modelData.name + ", " + modelData.detail

            Separator {
                visible: row.index > 0
                Layout.fillWidth: true
            }
            // .hb-service: min-height 36px; columns 16px 72px 1fr auto (accounts: 16px auto 1fr
            // auto), gap 10px.
            RowLayout {
                Layout.fillWidth: true
                Layout.minimumHeight: 36
                spacing: 10

                Item {
                    Layout.preferredWidth: 16
                    Layout.preferredHeight: 16
                    // At motion scale 0 a running row keeps its account mark: its detail says
                    // what runs, and the spinner's label would not fit here.
                    Spinner {
                        anchors.centerIn: parent
                        visible: row.state === "run" && moving
                        size: 14
                        decorative: true
                    }
                    AccountMark {
                        anchors.centerIn: parent
                        visible: (row.state !== "run" || Theme.motionScale === 0) && !!row.modelData.tone
                        tone: row.modelData.tone ?? 1
                    }
                    Rectangle {
                        anchors.centerIn: parent
                        visible: row.state === "off" && !row.modelData.tone
                        width: 6; height: 6; radius: 3
                        color: Theme.lineStrong
                    }
                    Icon {
                        anchors.centerIn: parent
                        visible: !row.modelData.tone && ["ok", "paused", "info"].includes(row.state)
                        name: row.state === "paused" ? "alert" : row.state === "info" ? "info" : "check"
                        size: 14
                        color: row.state === "paused" ? Theme.danger : row.state === "info" ? Theme.fgMuted : Theme.success
                    }
                }
                Label {
                    Layout.minimumWidth: root.accounts ? -1 : 72
                    Layout.preferredWidth: root.accounts ? -1 : 72
                    Layout.maximumWidth: root.accounts ? Number.POSITIVE_INFINITY : 72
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
                    lineHeight: Theme.px(18)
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
                Button {
                    id: button
                    visible: row.action !== null
                    size: "sm"
                    variant: row.action?.variant ?? "ghost"
                    text: row.action?.label ?? ""
                    icon.name: row.action?.icon ?? ""
                    enabled: !(row.action?.disabled ?? false)
                    Accessible.name: text + " " + row.modelData.name
                    onClicked: root.actionClicked(row.index)
                }
            }
        }
    }
}
