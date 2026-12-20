import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The checks that account setup runs, in order, while they run (design system SetupSteps,
// artboard SetupAddress):
//     SetupSteps { steps: [{ state: "done", label: qsTr("Known providers"), meta: qsTr("no match") }, { state: "run", label: … }] }
// Each step: a 16 px mark, the label, a quiet meta on the right and an optional detail line.
// Marks: done (check, success), run (spinner), wait (6 px dot, muted label), warn, bad, info.
// A status, not a control: a change is announced once.
T.Control {
    id: root

    // [{ state, label, meta?, detail? }]
    property var steps: []

    implicitWidth: Math.round(implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.round(implicitContentHeight + topPadding + bottomPadding)
    topPadding: 12
    bottomPadding: 12
    leftPadding: 14
    rightPadding: 14
    Accessible.role: Accessible.StatusBar
    Accessible.name: steps.map(s => s.label).join(", ")

    background: Surface {
        level: Theme.shadow.card
        radius: Theme.radiusLg
        color: Theme.surfaceCard
    }

    contentItem: ColumnLayout {
        spacing: 10
        Repeater {
            model: root.steps
            delegate: GridLayout {
                id: step
                required property var modelData
                readonly property string mark: modelData.state
                Layout.fillWidth: true
                columns: 3
                columnSpacing: 10
                rowSpacing: 2

                Item {
                    Layout.preferredWidth: 16
                    Layout.preferredHeight: 18
                    Layout.alignment: Qt.AlignTop
                    // In an Item: a decorative spinner sets its own `visible` (none at motion scale 0).
                    Item {
                        anchors.fill: parent
                        visible: step.mark === "run"
                        Spinner {
                            anchors.centerIn: parent
                            size: 14
                            decorative: true
                        }
                    }
                    Rectangle {
                        anchors.centerIn: parent
                        visible: step.mark === "wait"
                        width: 6
                        height: 6
                        radius: 3
                        color: Theme.lineStrong
                    }
                    Icon {
                        anchors.centerIn: parent
                        visible: ["done", "warn", "bad", "info"].includes(step.mark)
                        name: step.mark === "done" ? "check" : step.mark === "info" ? "info" : "alert"
                        size: 14
                        color: step.mark === "done" ? Theme.success : step.mark === "warn" ? Theme.warning
                            : step.mark === "bad" ? Theme.danger : Theme.fgMuted
                    }
                }
                Label {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    style: Theme.text.row
                    color: step.mark === "wait" ? Theme.fgMuted : Theme.fg
                    wrapMode: Text.WordWrap
                    text: step.modelData.label
                }
                Label {
                    Layout.alignment: Qt.AlignTop
                    style: Theme.text.caption
                    lineHeight: Theme.px(18)
                    color: Theme.fgMuted
                    text: step.modelData.meta ?? ""
                }
                Label {
                    Layout.row: 1
                    Layout.column: 1
                    Layout.columnSpan: 2
                    Layout.fillWidth: true
                    visible: text !== ""
                    style: Theme.text.caption
                    color: Theme.fgMuted
                    wrapMode: Text.WordWrap
                    text: step.modelData.detail ?? ""
                }
            }
        }
    }
}
