import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The steps of a flow in one line, "1 Your link —— 2 Calendars —— 3 Hours" (.bk-steps, the
// Booking app setup): the current step's mark is primary, a done step shows a check, a later one
// is outlined, with a 28 px line between steps.
//     Stepper { labels: [qsTr("Your link"), qsTr("Calendars"), qsTr("Hours")]; current: 1 }
// `current` is the index of the step the person is on; `labels.length` means every step is done.
// A status, not a control: it takes no focus, and each step names its state.
RowLayout {
    id: root

    property var labels: []
    property int current: 0

    spacing: 0
    Accessible.role: Accessible.List
    Accessible.name: qsTr("Steps")

    Repeater {
        model: root.labels
        delegate: RowLayout {
            id: step
            required property string modelData
            required property int index
            readonly property bool done: index < root.current
            readonly property bool here: index === root.current
            spacing: 8
            Accessible.role: Accessible.ListItem
            Accessible.name: modelData + (done ? qsTr(", done") : here ? qsTr(", current step") : "")
            // li + li::before: 28 × 1 px, margin 0 12px 0 4px (the 8 px gap makes the rest).
            Rectangle {
                visible: step.index > 0
                Layout.leftMargin: 4
                Layout.rightMargin: 4
                implicitWidth: 28
                implicitHeight: 1
                color: Theme.lineStrong
            }
            // .bk-steps__mk: 20 px; primary on the current step, surface-selected when done.
            Rectangle {
                implicitWidth: 20
                implicitHeight: 20
                radius: 10
                color: step.here ? Theme.primary : step.done ? Theme.surfaceSelected : "transparent"
                border.width: step.here || step.done ? 0 : 1
                border.color: Theme.lineStrong
                Behavior on color { ColorAnimation { duration: Theme.duration.base * Theme.motionScale } }
                Icon {
                    anchors.centerIn: parent
                    visible: step.done
                    name: "check"
                    size: 12
                    stroke: 2.5
                    color: Theme.fg
                }
                Label {
                    anchors.centerIn: parent
                    visible: !step.done
                    style: Theme.text.initials
                    font.features: { "tnum": 1 }
                    color: step.here ? Theme.fgOnPrimary : Theme.fgSubtle
                    text: step.index + 1
                }
            }
            // 500 13px/20px: fg on the current step, fg-muted when done, fg-subtle later.
            Label {
                style: Theme.text.label
                lineHeight: Theme.px(20)
                color: step.here ? Theme.fg : step.done ? Theme.fgMuted : Theme.fgSubtle
                text: step.modelData
            }
        }
    }
}
