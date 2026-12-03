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
    // Zoom past the day view (D7): each step makes the hours Theme.gesture.zoomStep times taller.
    property real hourZoom: 0
    readonly property int maxHourZoom: 2
    readonly property real hourHeight: 52 * Math.pow(Theme.gesture.zoomStep, hourZoom)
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
    // A sideways swipe settled `days` days away (M3).
    signal daysRequested(int days, bool settled)
    // Sideways wheel notches: `steps` ranges later (negative: earlier), as J and K (M1).
    signal rangesRequested(int steps)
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
    // Hours `steps` zoom steps taller (negative: shorter), with the time at `y` (in the view) kept
    // where it is: one eased change over duration-base.
    property real zoomAnchorMinute: 0
    property real zoomAnchorY: 0
    property bool hourZooming: false
    function zoomHours(steps, y) {
        const to = Math.max(0, Math.min(maxHourZoom, Math.round(hourZoom) + steps))
        if (to === Math.round(hourZoom)) return false
        const inGrid = y - headerHeight - laneHeight
        zoomAnchorY = inGrid
        zoomAnchorMinute = (contentY + inGrid) / hourHeight * 60
        hourStep.stop()
        hourZooming = true
        hourStep.to = to
        hourStep.duration = Theme.duration.base * Theme.motionScale
        hourStep.start()
        return true
    }
    onHourHeightChanged: {
        if (!hourZooming) return
        const grid = front?.grid
        const most = Math.max(0, hourHeight * 24 - (grid?.height ?? 0))
        contentY = Math.max(0, Math.min(most, zoomAnchorMinute * hourHeight / 60 - zoomAnchorY))
    }
    NumberAnimation {
        id: hourStep
        target: rangeView
        property: "hourZoom"
        onStopped: rangeView.hourZooming = false
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.standard
    }

    // The motions; each takes a frame { data, start, first, days, motion }.
    function show(frame) { strip.show(frame); settleLanes() }
    function update(frame) { strip.update(frame) }
    function slide(frame, px) { reserve(frame); strip.slide(frame, px) }
    function jump(frame, side) { reserve(frame); strip.jump(frame, side) }
    function crossFade(frame) { reserve(frame); strip.crossFade(frame) }
    function fadeOver(frame) { reserve(frame); strip.fadeOver(frame) }
    function adopt(frame) { strip.adopt(frame); settleLanes() }
    function prepareLater() { strip.prepareLater() }
    // A drag that turned the range keeps its pane on the screen until it ends (S6: held at the
    // edge); the strip hides it then.
    function carryDrag(panel, on) { strip.pin(on ? panel : null) }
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
        neighbour: side => rangeView.neighbour(side)
        onSnapped: steps => rangeView.daysRequested(steps * (rangeView.front?.days ?? 7), true)
        onSettled: { rangeView.settleLanes(); rangeView.settled() }
        pane: CalendarDayPanel {
            view: rangeView
        }
    }

    // M3: a sideways two-finger swipe follows the fingers 1:1 and settles on a whole range (a week,
    // or a day in the day view), from the finger speed; a vertical one scrolls the hours. A tilt
    // wheel or Shift+wheel notch moves one range, as J and K.
    property real swiped: 0
    Gestures.swipe: Qt.Horizontal
    Gestures.onSwipeBegan: (dx, dy) => { swiped = 0; followTo(dx) }
    Gestures.onSwipeMoved: (dx, dy) => followTo(dx)
    Gestures.onSwipeEnded: (vx, vy) => strip.snap(vx)
    Gestures.onWheelStepped: steps => rangesRequested(-steps)
    function followTo(dx) {
        strip.follow(dx - swiped)
        swiped = dx
    }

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
