import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The Day and Week views: a fixed hour gutter beside a strip of day panels. The panels move as one
// (CalendarStrip); the gutter stays, as the time does (calendar.md M1–M4, M15, M16).
Item {
    id: rangeView

    // An event delegate: an Item with `required property var occurrence` (CalendarEventBlock).
    required property Component eventDelegate
    required property date today
    property int nowMinute: 0
    property real hourHeight: 52
    property real gutter: 64
    readonly property real headerHeight: 40
    readonly property real laneRow: 26
    property var timeText: minute => ""
    // Search: the events that show.
    property string searchText: ""
    property var matches: event => true
    property var canMove: event => false
    // A delegate that goes back to the pool lets go of the tooltip.
    property var releaseTooltip: block => {}
    // An event that is dropped here gets its new time through the owner; it settles quicker.
    property string settleKey: ""
    signal eventMoved(var occurrence, real startMs, real endMs)

    // Drag to create (M10): the owner keeps the draft.
    property bool canCreate: false
    property bool draftShown: false
    property int draftColumn: 0
    property int draftFirst: 0
    property int draftLast: 0
    property var draftColors: ({})
    property string draftTitle: ""
    signal draftStarted(int column, date day, int minute)
    signal draftRange(int first, int last)
    signal draftPicked(Item slot, point at)

    // The frame on the screen for the owner's neighbour(side) (M3).
    property var neighbour: side => null
    // A sideways swipe or wheel settled `days` days away (M3).
    signal daysRequested(int days, bool settled)
    // The front pane came to rest (the end of M1, M2, M3, M5 or M6).
    signal settled()

    readonly property Item front: strip.front?.body.item ?? null
    readonly property bool moving: strip.moving
    property real contentY: 8 * hourHeight - 11
    property int reservedLanes: 1
    readonly property real laneHeight: Math.min(reservedLanes, 3) * laneRow + 6

    function utcDay(value) { return Date.UTC(value.getFullYear(), value.getMonth(), value.getDate()) }
    function addDays(value, offset) { return new Date(value.getFullYear(), value.getMonth(), value.getDate() + offset, 12) }
    function lanesOf(frame) {
        if (!frame) return 1
        return (frame.data.events ?? []).reduce((n, e) => e.allDay && e.day < frame.first + frame.days
            && e.day + e.span > frame.first && matches(e) ? Math.max(n, e.lane + 1) : n, 1)
    }
    function contentMoved(y) { if (contentY !== y) contentY = y }

    // The motions; each takes a frame { data, start, first, days, motion }.
    function show(frame) { strip.show(frame); settleLanes() }
    function update(frame) { strip.update(frame) }
    function slide(frame, px) { reserve(frame); strip.slide(frame, px) }
    function jump(frame, side) { reserve(frame); strip.jump(frame, side) }
    function crossFade(frame) { reserve(frame); strip.crossFade(frame) }
    function fadeOver(frame) { reserve(frame); strip.fadeOver(frame) }
    function adopt(frame) { strip.adopt(frame); settleLanes() }
    function reserve(frame) { reservedLanes = Math.max(reservedLanes, lanesOf(frame)) }
    // M15: the lane takes its new height once; the grid moves from where the old lane ended.
    function settleLanes() {
        const lanes = front?.lanes ?? 1
        const before = laneHeight
        reservedLanes = lanes
        const dy = laneHeight - before
        if (!dy || strip.moving) return
        front.shiftGrid(dy)
        shiftGutter(dy)
    }
    // M4: Today puts the now line at one third from the top of the grid.
    function scrollToNow() {
        if (!front) return
        const y = nowMinute * hourHeight / 60 - front.grid.height / 3
        front.scrollTo(y)
        const to = Math.max(0, Math.min(front.grid.contentHeight - front.grid.height, y))
        gutterScroll.stop()
        if (Theme.motionScale === 0) { hours.contentY = to; return }
        gutterScroll.from = -hours.contentY
        gutterScroll.to = -to
        gutterScroll.start()
    }
    function shiftGutter(dy) {
        gutterShift.stop()
        if (Theme.motionScale === 0) return
        gutterShift.from = -dy
        gutterShift.start()
    }
    Connections {
        target: rangeView.front
        function onLanesChanged() { if (!strip.moving) rangeView.settleLanes() }
    }

    clip: true

    // The time axis.
    ColumnLayout {
        id: gutterColumn
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
        width: rangeView.gutter
        spacing: 0
        Rectangle {
            z: 1
            Layout.fillWidth: true
            Layout.preferredHeight: rangeView.headerHeight
            color: Theme.pageGround
        }
        Rectangle {
            z: 1
            Layout.fillWidth: true
            Layout.preferredHeight: rangeView.laneHeight
            color: Theme.pageGround
            Label {
                anchors { left: parent.left; right: parent.right; top: parent.top; topMargin: 4; rightMargin: 9 }
                horizontalAlignment: Text.AlignRight
                style: Theme.text.micro; color: Theme.fgMuted
                text: qsTr("All day")
            }
            Separator { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } }
        }
        Item {
            id: axis
            Layout.fillWidth: true
            Layout.fillHeight: true
            Flickable {
                id: hours
                width: axis.width
                height: axis.height
                interactive: false
                contentWidth: width
                contentHeight: rangeView.hourHeight * 24
                onContentYChanged: rangeView.contentMoved(contentY)
                Component.onCompleted: contentY = rangeView.contentY
                Connections {
                    target: rangeView
                    function onContentYChanged() { if (hours.contentY !== rangeView.contentY) hours.contentY = rangeView.contentY }
                }
                readonly property bool nowShown: rangeView.front?.hasToday ?? false
                readonly property real nowY: rangeView.nowMinute * rangeView.hourHeight / 60
                Repeater {
                    model: 24
                    Label {
                        required property int index
                        width: rangeView.gutter - 10
                        y: index * rangeView.hourHeight - implicitHeight / 2
                        horizontalAlignment: Text.AlignRight; style: Theme.text.micro; color: Theme.fgSubtle
                        text: rangeView.timeText(index * 60)
                        // M16: an hour label near the now label fades out.
                        opacity: hours.nowShown && Math.abs(index * rangeView.hourHeight - hours.nowY) <= 10 ? 0 : 1
                        Behavior on opacity {
                            OpacityAnimator { duration: Theme.duration.fast * Theme.motionScale }
                        }
                    }
                }
                Label {
                    visible: hours.nowShown
                    width: rangeView.gutter - 9
                    y: Math.round(hours.nowY) - implicitHeight / 2
                    horizontalAlignment: Text.AlignRight; style: Theme.text.micro; color: Theme.accent
                    text: rangeView.timeText(rangeView.nowMinute)
                }
                WheelScroller { flickable: hours }
            }
        }
    }

    CalendarStrip {
        id: strip
        anchors { left: gutterColumn.right; right: parent.right; top: parent.top; bottom: parent.bottom }
        unit: width / (rangeView.front?.days ?? 7)
        neighbour: side => rangeView.neighbour(side)
        onSnapped: steps => rangeView.daysRequested(steps, true)
        onSettled: { rangeView.settleLanes(); rangeView.settled() }
        pane: CalendarDayPanel {
            view: rangeView
        }
    }

    // M3: sideways touchpad input follows the fingers 1:1; a wheel notch moves one day.
    WheelHandler {
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        target: null
        onWheel: event => {
            const fingers = event.pixelDelta.x !== 0 || event.pixelDelta.y !== 0
            if (event.phase === Qt.ScrollEnd) {
                swipeEnd.stop()
                strip.snap()
                return
            }
            if (fingers && Math.abs(event.pixelDelta.x) > Math.abs(event.pixelDelta.y)) {
                strip.follow(event.pixelDelta.x)
                swipeEnd.restart()
            } else if (!fingers && event.angleDelta.x !== 0) {
                rangeView.daysRequested(event.angleDelta.x > 0 ? -1 : 1, false)
            } else {
                event.accepted = false
            }
        }
    }
    // Some touchpads send no end phase: the fingers lifted when the input stops.
    Timer { id: swipeEnd; interval: 150; onTriggered: strip.snap() }

    YAnimator {
        id: gutterShift
        target: hours
        to: 0
        duration: Theme.duration.base * Theme.motionScale
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.standard
    }
    YAnimator {
        id: gutterScroll
        target: hours.contentItem
        duration: Theme.duration.push * Theme.motionScale
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.enter
    }
}
