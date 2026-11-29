import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// "Your week" (artboard BookAppSetupHours): the hours as blocks on a week, 6 AM to 10 PM. The
// week is the editor too: drag the top or bottom of a block in 15-minute steps, click an empty
// day to add 9 to 5. The grips are sliders for the keyboard: Up and Down move 15 minutes, with
// Shift an hour. A time is never wrong: a block keeps at least 30 minutes.
Surface {
    id: root
    level: Theme.shadow.card
    radius: Theme.radiusLg
    color: Theme.surfaceCard
    objectName: "bookingWeek"
    // Index 0 is Sunday: lists of [start, end] in minutes.
    property var weekly: []
    property bool locked: false
    signal edited(var weekly)
    implicitHeight: column.implicitHeight + 28
    // .wk: 44 px of hour labels and seven day columns; it never gets narrower than 7 × 36.
    implicitWidth: 472
    Layout.minimumWidth: 16 + 44 + 7 * 36 + 6 * 4 + 16

    readonly property int first: 360
    readonly property int last: 1320
    // .wk__body: 384 px for 16 hours.
    readonly property real scale: 0.4

    function setRange(day, index, edge, value) {
        const week = root.weekly.map(rs => rs.map(r => r.slice()))
        const r = week[day][index]
        if (!r) return
        const v = Math.round(value / 15) * 15
        if (edge === "start") r[0] = Math.max(first, Math.min(v, r[1] - 30))
        else r[1] = Math.min(last, Math.max(v, r[0] + 30))
        root.edited(week)
    }

    ColumnLayout {
        id: column
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: 16; bottomMargin: 12 }
        spacing: 6
        // .wk__head: the day names over the columns.
        RowLayout {
            Layout.fillWidth: true
            spacing: 4
            Item { Layout.preferredWidth: 44 }
            Repeater {
                model: BookingKit.weekOrder
                delegate: Label {
                    required property int modelData
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    horizontalAlignment: Text.AlignHCenter
                    style: Theme.text.labelSm
                    color: Theme.fgMuted
                    text: BookingKit.dayShort[modelData]
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: (root.last - root.first) * root.scale
            spacing: 4
            // .wk__gut: every two hours, right-aligned 6 px from the columns.
            Item {
                Layout.preferredWidth: 44
                Layout.fillHeight: true
                Repeater {
                    model: [480, 600, 720, 840, 960, 1080, 1200]
                    delegate: Label {
                        required property int modelData
                        anchors.right: parent.right
                        anchors.rightMargin: 6
                        y: (modelData - root.first) * root.scale - height / 2
                        style: Theme.text.axis
                        color: Theme.fgSubtle
                        text: BookingKit.clock(modelData, true)
                    }
                }
            }
            Repeater {
                model: BookingKit.weekOrder
                delegate: Rectangle {
                    id: day
                    required property int modelData
                    readonly property var ranges: root.weekly[modelData] ?? []
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    Layout.fillHeight: true
                    radius: 5
                    color: BookingKit.well
                    clip: true
                    // A line every two hours (.wk__col's repeating gradient).
                    Repeater {
                        model: 7
                        delegate: Rectangle { required property int index; y: (index + 1) * 48 - 1; width: day.width; height: 1; color: BookingKit.wellLine }
                    }
                    // An empty day: a click adds 9 to 5.
                    TapHandler {
                        enabled: !root.locked && day.ranges.length === 0
                        cursorShape: Qt.DragCopyCursor
                        onTapped: {
                            const week = root.weekly.map(rs => rs.slice())
                            week[day.modelData] = [[540, 1020]]
                            root.edited(week)
                        }
                    }
                    HoverHandler { id: emptyHover; enabled: day.ranges.length === 0 }
                    Tooltip {
                        visible: emptyHover.hovered && day.ranges.length === 0 && !root.locked
                        text: qsTr("Click to add hours on %1").arg(BookingKit.dayLongNames[day.modelData])
                    }
                    // A count, not the list: an edit keeps the blocks (and a drag in progress).
                    Repeater {
                        model: day.ranges.length
                        delegate: Rectangle {
                            id: block
                            required property int index
                            readonly property var modelData: day.ranges[index] ?? [0, 0]
                            readonly property bool dragging: topGrip.dragging || bottomGrip.dragging
                            x: 2
                            width: day.width - 4
                            y: (modelData[0] - root.first) * root.scale
                            height: (modelData[1] - modelData[0]) * root.scale
                            radius: 5
                            color: dragging ? Theme.surfacePressed : Theme.surfaceSelected
                            border.width: dragging || topGrip.activeFocus || bottomGrip.activeFocus ? 1.5 : 1
                            border.color: dragging || topGrip.activeFocus || bottomGrip.activeFocus ? Theme.fg : Theme.controlOff
                            // .wk__lab: the start at the top, the end at the bottom; hidden on a short block.
                            ColumnLayout {
                                anchors { fill: parent; topMargin: 10; bottomMargin: 10 }
                                visible: block.height >= 56
                                spacing: 0
                                Label { Layout.alignment: Qt.AlignHCenter; style: Theme.text.labelSm; text: BookingKit.clock(block.modelData[0], true) }
                                Item { Layout.fillHeight: true }
                                Label { Layout.alignment: Qt.AlignHCenter; style: Theme.text.labelSm; text: BookingKit.clock(block.modelData[1], true) }
                            }
                            Grip { id: topGrip; edge: "start"; anchors.top: parent.top; anchors.topMargin: -1; dayIndex: day.modelData; rangeIndex: block.index; value: block.modelData[0] }
                            Grip { id: bottomGrip; edge: "end"; anchors.bottom: parent.bottom; anchors.bottomMargin: -1; dayIndex: day.modelData; rangeIndex: block.index; value: block.modelData[1] }
                        }
                    }
                }
            }
        }
    }

    // .wk__grip: a 10 px strip with an 18 × 3 px bar; a slider for the keyboard.
    component Grip: Item {
        id: grip
        required property string edge
        required property int dayIndex
        required property int rangeIndex
        required property int value
        readonly property bool dragging: drag.active
        anchors.left: parent.left
        anchors.right: parent.right
        height: 10
        activeFocusOnTab: !root.locked
        Accessible.role: Accessible.Slider
        Accessible.name: (edge === "start" ? qsTr("Start on %1") : qsTr("End on %1")).arg(BookingKit.dayLongNames[dayIndex])
        Accessible.description: BookingKit.clock(value)
        Rectangle {
            anchors.horizontalCenter: parent.horizontalCenter
            y: 3
            width: grip.activeFocus ? 24 : 18; height: 3; radius: 2
            color: grip.activeFocus ? Theme.fg : Theme.fgMuted
        }
        HoverHandler { cursorShape: root.locked ? Qt.ArrowCursor : Qt.SizeVerCursor }
        Tooltip { visible: hover.hovered && !grip.dragging && !root.locked; text: qsTr("Drag, or use the up and down arrow keys") }
        HoverHandler { id: hover }
        property real startValue: 0
        DragHandler {
            id: drag
            enabled: !root.locked
            target: null
            xAxis.enabled: false
            cursorShape: Qt.SizeVerCursor
            onActiveChanged: if (active) grip.startValue = grip.value
            onTranslationChanged: if (active) root.setRange(grip.dayIndex, grip.rangeIndex, grip.edge, grip.startValue + translation.y / root.scale)
        }
        Keys.onPressed: event => {
            if (root.locked || (event.key !== Qt.Key_Up && event.key !== Qt.Key_Down)) return
            const step = (event.modifiers & Qt.ShiftModifier ? 60 : 15) * (event.key === Qt.Key_Up ? -1 : 1)
            root.setRange(dayIndex, rangeIndex, edge, value + step)
            event.accepted = true
        }
    }
}
