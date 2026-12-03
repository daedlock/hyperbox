import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// One range of days (a day or a week) for one frozen frame: the day header, the all-day lane and
// the hour grid, as one item that a CalendarStrip moves as one (docs/adr/0012). Events are reused
// delegates placed from Rust's fractions; only opacity and position animate (calendar.md M7, M11,
// M12, M14). A new width places them again in the same frame, so they follow a resize.
//   frame: { data: {startDate, events}, start: Date, first: int, days: int, motion: string }
// `motion` names what changed in place: "calendars", "delete", "refresh", "create", "move" or "".
Item {
    id: panel

    property var frame: null
    property bool front: false
    // The CalendarRangeView that holds this panel: shared geometry, the draft and the callbacks.
    required property Item view
    readonly property int days: frame?.days ?? 7
    readonly property int first: frame?.first ?? 0
    readonly property date start: frame?.start ?? new Date()
    readonly property real colWidth: width / days
    // A frame's events in its days that match the search. Handlers read the frame through this
    // function: bindings on `frame` may not have run yet when its change handler does.
    function eventsOf(f) {
        return f ? (f.data.events ?? []).filter(e => e.day < f.first + f.days && e.day + (e.allDay ? e.span : 1) > f.first && view.matches(e)) : []
    }
    function geometry() { return { first: frame?.first ?? 0, days: frame?.days ?? 7, col: width / (frame?.days ?? 7) } }
    readonly property var visibleEvents: eventsOf(frame)
    readonly property var allDay: visibleEvents.filter(e => e.allDay)
    readonly property int lanes: allDay.reduce((n, e) => Math.max(n, e.lane + 1), 1)
    readonly property int todayColumn: Math.round((view.utcDay(view.today) - view.utcDay(start)) / 86400000)
    readonly property bool hasToday: todayColumn >= first && todayColumn < first + days
    readonly property alias grid: timeView
    readonly property alias slot: slot
    readonly property alias slotInput: slotInput
    readonly property alias laneView: allDayView
    property bool picking: false

    function dateAt(column) { return view.addDays(start, column) }
    function blockFor(event) {
        return (event.allDay ? allDayPool : timedPool).live.get(segmentKey(event)) ?? null
    }
    function segmentKey(event) { return event.key + "/" + event.day }

    // Pools of event delegates: one per visible segment, reused as the window or the frame changes.
    component Pool: QtObject {
        required property Item host
        required property bool allDay
        readonly property var live: new Map()
        readonly property var spare: []
    }
    Pool { id: timedPool; host: timeView.contentItem; allDay: false }
    Pool { id: allDayPool; host: allDayView.contentItem; allDay: true }

    function rectFor(e, g = geometry()) {
        if (e.allDay) {
            const from = Math.max(e.day, g.first), to = Math.min(e.day + e.span, g.first + g.days)
            return { x: (from - g.first) * g.col + 2, y: e.lane * view.laneRow + 1,
                     w: Math.max(2, (to - from) * g.col - 5), h: view.laneRow - 2 }
        }
        return { x: (e.day - g.first + e.column / e.columns) * g.col + 2, y: e.startMinute * view.hourHeight / 60 + 1,
                 w: Math.max(2, g.col / e.columns - 5), h: Math.max(20, (e.endMinute - e.startMinute) * view.hourHeight / 60 - 2) }
    }
    // Durations of an in-place change: [fade in, fade out, glide] in ms, or null for none.
    function timing(kind) {
        switch (kind) {
        case "calendars": case "delete": return [Theme.duration.exit, Theme.duration.exit, Theme.duration.base]
        case "refresh": return [Theme.duration.slow, Theme.duration.exit, Theme.duration.slow]
        case "create": return [Theme.duration.fast, Theme.duration.exit, Theme.duration.base]
        case "move": return [Theme.duration.base, Theme.duration.exit, Theme.duration.base]
        default: return null
        }
    }

    // While a scroll runs on the render thread (M4), the events on its way are placed at its start.
    property var reach: null
    readonly property int firstHour: Math.max(0, Math.floor(Math.min(timeView.contentY, reach?.top ?? timeView.contentY) / view.hourHeight) - 1)
    readonly property int lastHour: Math.min(24, Math.ceil(Math.max(timeView.contentY, reach?.top ?? timeView.contentY) / view.hourHeight
                                                       + timeView.height / view.hourHeight) + 1)
    function inWindow(e) { return e.allDay || (e.startMinute < lastHour * 60 && e.endMinute > firstHour * 60) }

    // Places the delegates for the events in view. `kind` animates the change from the last frame.
    function refresh(kind) {
        const motion = timing(kind)
        if (motion) held = null
        const events = eventsOf(frame)
        const g = geometry()
        sync(timedPool, events.filter(e => !e.allDay && inWindow(e)), motion, g, kind)
        sync(allDayPool, events.filter(e => e.allDay), motion, g, kind)
    }
    // A dropped block stays where it was dropped until the frame with its new time arrives.
    property var held: null
    readonly property var motions: new Map()
    function motionOf(block) {
        let motion = motions.get(block)
        if (!motion) {
            motion = motionComponent.createObject(block, { item: block })
            motions.set(block, motion)
        }
        return motion
    }
    function create(pool, e) {
        const block = view.eventDelegate.createObject(pool.host, { occurrence: e })
        if (block.dragMoved) {
            block.dragMoved.connect((delta, resizing) => drag.move(block, delta, resizing))
            block.dragEnded.connect((delta, resizing) => drag.end(block, delta, resizing))
            block.dragCanceled.connect(() => drag.cancel(block))
        }
        return block
    }
    function sync(pool, rows, motion, g, kind) {
        const wanted = new Map()
        for (const e of rows) wanted.set(segmentKey(e), e)
        const removed = []
        pool.live.forEach((block, key) => { if (!wanted.has(key)) removed.push(key) })
        for (const key of removed) {
            const block = pool.live.get(key)
            pool.live.delete(key)
            view.releaseTooltip(block)
            // A leaving block takes no input while it fades out.
            if (motion) { block.enabled = false; motionOf(block).leave(motion[1], () => release(pool, block)) }
            else release(pool, block)
        }
        for (const [key, e] of wanted) {
            let block = pool.live.get(key)
            const known = !!block
            if (!block) {
                block = pool.spare.pop() ?? create(pool, e)
                block.occurrence = e
                block.visible = true
                block.enabled = true
                pool.live.set(key, block)
            } else if (block.occurrence !== e) {
                // M14: an event changed on another device: its old content fades out over the
                // new one, which glides to its new place.
                if (kind === "refresh" && block.visible && changed(block.occurrence, e))
                    fadeCopy(pool, block)
                block.occurrence = e
            }
            if (block.movable !== undefined) block.movable = !e.allDay && view.canMove(e)
            if (drag.block === block || held?.block === block && !motion) continue
            const r = rectFor(e, g)
            const m = motionOf(block)
            block.width = r.w
            block.height = r.h
            if (!motion) m.place(r.x, r.y)
            else if (known) m.glide(r.x, r.y, view.settleKey === e.key ? Theme.duration.fast : motion[2])
            else {
                m.stop()
                block.x = r.x; block.y = r.y
                m.enter(motion[0])
            }
        }
        while (pool.spare.length > 12) {
            const block = pool.spare.pop()
            motions.delete(block)
            block.destroy()
        }
    }
    function changed(a, b) {
        return a.title !== b.title || a.location !== b.location || a.startMinute !== b.startMinute || a.endMinute !== b.endMinute
    }
    // A copy of the block as it is, fading out where it is (old content of a changed event).
    function fadeCopy(pool, block) {
        const copy = view.eventDelegate.createObject(pool.host, { occurrence: block.occurrence, enabled: false,
            x: block.x, y: block.y, width: block.width, height: block.height })
        motionComponent.createObject(copy, { item: copy }).leave(Theme.duration.slow, () => copy.destroy())
        // The glide that follows fades the block in.
        motionOf(block).stop()
        block.opacity = 0
    }
    function release(pool, block) {
        motionOf(block).stop()
        block.visible = false
        block.opacity = 1
        pool.spare.push(block)
    }
    function relayout() {
        for (const pool of [timedPool, allDayPool]) {
            pool.live.forEach(block => {
                if (drag.block === block || held?.block === block) return
                const r = rectFor(block.occurrence)
                motionOf(block).stop()
                block.x = r.x; block.y = r.y; block.width = r.w; block.height = r.h
            })
        }
    }
    onFrameChanged: refresh(frame?.motion ?? "")
    onWidthChanged: relayout()
    onFirstHourChanged: refresh("")
    onLastHourChanged: refresh("")
    Connections {
        target: panel.view
        function onSearchTextChanged() { panel.refresh("") }
    }

    // Opacity and position of one delegate, on the render thread. A new motion starts from the
    // value on the screen.
    Component {
        id: motionComponent
        QtObject {
            id: motion
            required property Item item
            property bool leaving: false
            property var done: null
            property real startedAt: 0
            // Stops where the item is on the screen (the glide runs on the render thread).
            function stop() {
                if (glideX.running || glideY.running) {
                    const x = Motion.value(glideX.from, glideX.to, glideX.easing.bezierCurve, startedAt, glideX.duration)
                    const y = Motion.value(glideY.from, glideY.to, glideY.easing.bezierCurve, startedAt, glideY.duration)
                    glideX.stop(); glideY.stop()
                    item.x = x; item.y = y
                }
                fade.stop()
                leaving = false
                done = null
            }
            // No motion: a running glide to this place goes on; anything else stops here.
            function place(x, y) {
                if ((glideX.running || glideY.running) && glideX.to === x && glideY.to === y) return
                if (fade.running && !leaving) {
                    glideX.stop(); glideY.stop()
                    item.x = x; item.y = y
                    return
                }
                stop()
                item.x = x; item.y = y; item.opacity = 1
            }
            function glide(x, y, ms) {
                const wasLeaving = leaving
                stop()
                if (wasLeaving || item.opacity < 1) run(1, ms, Theme.easing.standard)
                if (Math.abs(item.x - x) < 0.5 && Math.abs(item.y - y) < 0.5) { item.x = x; item.y = y; return }
                if (Theme.motionScale === 0) { item.x = x; item.y = y; return }
                glideX.from = item.x; glideY.from = item.y
                glideX.to = x; glideY.to = y
                glideX.duration = glideY.duration = ms * Theme.motionScale
                startedAt = Date.now()
                glideX.start(); glideY.start()
            }
            function enter(ms) {
                stop()
                item.opacity = 0
                run(1, ms, Theme.easing.standard)
            }
            function leave(ms, then) {
                stop()
                leaving = true
                done = then
                run(0, ms, Theme.easing.exit)
            }
            function run(to, ms, curve) {
                fade.stop()
                fade.to = to
                fade.duration = Theme.fade(ms)
                fade.easing.bezierCurve = curve
                fade.start()
            }
            readonly property XAnimator glideX: XAnimator {
                target: motion.item; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
            }
            readonly property YAnimator glideY: YAnimator {
                target: motion.item; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
            }
            readonly property OpacityAnimator fade: OpacityAnimator {
                target: motion.item; easing.type: Easing.BezierSpline
                onFinished: {
                    if (!motion.leaving) return
                    const then = motion.done
                    motion.leaving = false
                    motion.done = null
                    if (then) then()
                }
            }
        }
    }

    // M11: a block lifted by a drag. It jumps by 15 minutes (and by days when it moves), with a
    // 40 % ghost at its old place; the model changes once, on release.
    QtObject {
        id: drag
        property Item block: null
        property Item ghost: null
        property var origin: null
        property int minutes: 0
        property int dayShift: 0
        // A move held at the left or right edge turns the range after delay-spring, and the
        // block stays under the pointer: `carry` is the days the range turned under it.
        property int carry: 0
        property int edge: 0
        property int turning: 0
        // -1 or 1 when the pointer is at the left or right edge of the range, else 0.
        function edgeOf(block, delta) {
            const x = panel.mapToItem(view, origin.x + (block.grabX ?? block.width / 2) + delta.x, 0).x
            return x < view.gutter + Theme.touchTarget ? -1 : x > view.width - Theme.touchTarget ? 1 : 0
        }
        function turn() {
            if (!drag.block || !edge) return
            turning = edge
            view.carryDrag(panel, true)
            view.rangesRequested(edge)
        }
        // The range turned: the strip slides this pane away by a range, and the block moves the
        // other way with the same motion, so on the screen it stays under the pointer.
        function turned() {
            const side = turning
            turning = 0
            carry += side * days
            dayShift += side * days
            carried.stop()
            carried.target = block
            carried.from = block.x
            carried.to = origin.x + dayShift * colWidth
            carried.duration = Theme.duration.push * Theme.motionScale
            if (carried.duration > 0) carried.start()
            else block.x = carried.to
            if (edge) edgeHold.restart()
        }
        function begin(block) {
            if (drag.block === block) return
            cancel(drag.block)
            drag.block = block
            origin = { x: block.x, y: block.y, h: block.height }
            motionOf(block).stop()
            block.lifted = true
            block.z = 3
            ghost = view.eventDelegate.createObject(block.parent, { occurrence: block.occurrence, enabled: false,
                x: origin.x, y: origin.y, width: block.width, height: block.height, opacity: 0.4 })
        }
        function move(block, delta, resizing) {
            begin(block)
            const e = block.occurrence
            const step = view.hourHeight / 4
            minutes = Math.round(delta.y / step) * 15
            if (resizing) {
                const length = Math.max(15, e.endMinute - e.startMinute + minutes)
                minutes = length - (e.endMinute - e.startMinute)
                block.height = Math.max(20, length * view.hourHeight / 60 - 2)
                return
            }
            minutes = Math.max(-e.startMinute, Math.min(1440 - e.endMinute, minutes))
            dayShift = Math.max(first - e.day + carry, Math.min(first + days - 1 - e.day + carry, Math.round(delta.x / colWidth) + carry))
            block.y = origin.y + minutes * view.hourHeight / 60
            if (!carried.running) block.x = origin.x + dayShift * colWidth
            const side = edgeOf(block, delta)
            if (side !== edge) {
                edge = side
                if (side) edgeHold.restart()
                else edgeHold.stop()
            }
        }
        function end(block, delta, resizing) {
            if (drag.block !== block) return
            move(block, delta, resizing)
            const e = block.occurrence
            const shift = dayShift * 86400000 + minutes * 60000
            const changed = minutes !== 0 || dayShift !== 0
            const startMs = resizing ? e.startMs : e.startMs + shift
            const endMs = e.endMs + shift
            finish(block)
            if (changed) {
                held = { block: block }
                view.eventMoved(e, startMs, endMs)
            }
            else {
                const r = rectFor(e)
                block.height = r.h
                motionOf(block).glide(r.x, r.y, Theme.duration.fast)
            }
        }
        function cancel(block) {
            if (!block || drag.block !== block) return
            finish(block)
            const r = rectFor(block.occurrence)
            block.height = r.h
            motionOf(block).glide(r.x, r.y, Theme.duration.fast)
        }
        function finish(block) {
            block.lifted = false
            block.z = 0
            if (ghost) {
                const g = ghost
                ghost = null
                const fade = motionComponent.createObject(g, { item: g })
                fade.leave(Theme.duration.exit, () => g.destroy())
            }
            drag.block = null
            minutes = 0
            dayShift = 0
            edge = 0
            turning = 0
            edgeHold.stop()
            carried.stop()
            if (carry) view.carryDrag(panel, false)
            carry = 0
        }
    }
    Timer { id: edgeHold; interval: Theme.timing.delaySpring; onTriggered: drag.turn() }
    XAnimator { id: carried; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
    Connections {
        target: panel.view
        enabled: drag.turning !== 0
        function onFrontChanged() { if (panel.view.front !== panel) drag.turned() }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        // The day header: weekday and date, today in the accent. The header and the lane are
        // opaque and above the grid, which is not clipped (M15 moves it under them).
        Rectangle {
            z: 1
            Layout.fillWidth: true
            Layout.preferredHeight: view.headerHeight
            color: Theme.pageGround
            RowLayout {
                anchors.fill: parent
                spacing: 0
                Repeater {
                    model: panel.days
                    Item {
                        id: dayCell
                        required property int index
                        readonly property date day: panel.dateAt(index + panel.first)
                        readonly property bool isToday: index + panel.first === panel.todayColumn
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        Layout.fillHeight: true
                        RowLayout {
                            anchors { left: parent.left; leftMargin: Math.min(10, dayCell.width / 10); verticalCenter: parent.verticalCenter }
                            spacing: 3
                            Label {
                                visible: dayCell.width >= 45
                                text: Format.locale.toString(dayCell.day, "ddd")
                                style: Theme.text.caption
                                color: dayCell.isToday ? Theme.accent : Theme.fgMuted
                            }
                            Rectangle {
                                Layout.preferredWidth: dayCell.isToday ? 24 : dateNumber.implicitWidth + 3
                                Layout.preferredHeight: 24
                                radius: 12
                                color: dayCell.isToday ? Theme.calToday : "transparent"
                                Label {
                                    id: dateNumber
                                    anchors.centerIn: parent
                                    text: dayCell.day.getDate()
                                    style: Theme.text.label
                                    color: dayCell.isToday ? Theme.calOnToday : Theme.fg
                                }
                            }
                        }
                    }
                }
            }
        }
        // The all-day lane: at most three rows show; more scroll.
        Rectangle {
            z: 1
            Layout.fillWidth: true
            Layout.preferredHeight: view.laneHeight
            color: Theme.pageGround
            Flickable {
                id: allDayView
                anchors.fill: parent
                anchors.bottomMargin: 1
                contentHeight: panel.lanes * view.laneRow + 6
                clip: true
                interactive: false
                boundsBehavior: Flickable.StopAtBounds
                WheelScroller { flickable: allDayView; enabled: allDayView.contentHeight > allDayView.height }
            }
            Separator { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } }
        }
        // The hour grid. Its top follows the lane (M15 moves it by a transform first).
        Item {
            id: gridArea
            Layout.fillWidth: true
            Layout.fillHeight: true
            Flickable {
                id: timeView
                objectName: panel.front ? "calendarWeekTimeGrid" : ""
                width: gridArea.width
                height: gridArea.height
                // Not clipped: the panel's strip clips, and the header and the lane above are opaque,
                // so the grid can move by a transform (M15) with no gap.
                interactive: false
                contentWidth: width
                contentHeight: view.hourHeight * 24
                boundsBehavior: Flickable.StopAtBounds
                onContentYChanged: if (panel.front) view.contentMoved(contentY)
                Connections {
                    target: panel.view
                    function onContentYChanged() {
                        if (timeView.contentY !== panel.view.contentY) timeView.contentY = panel.view.contentY
                    }
                }
                Component.onCompleted: contentY = panel.view.contentY
            WheelScroller { flickable: timeView; enabled: panel.front }

                CalendarGridLines {
                    width: timeView.width; height: timeView.contentHeight
                    hourHeight: panel.view.hourHeight; dayCount: panel.days; hourOrigin: 0
                    workingColor: Theme.pageGround; offHoursColor: Theme.calOffHours; lineColor: Theme.line
                }
                // The input plane sits below the event buttons, so a busy slot always opens its event.
                MouseArea {
                    id: slotInput
                    objectName: panel.front ? "calendarSlotInput" : ""
                    width: timeView.width; height: timeView.contentHeight
                    enabled: panel.front && panel.view.canCreate
                    acceptedButtons: Qt.LeftButton
                    preventStealing: true
                    property int originMinute: 0
                    property real pressY: 0
                    property real pointerY: 0
                    property bool dragged: false
                    function updateRange(y) {
                        if (!panel.picking || !dragged) return
                        const edge = Math.max(0, Math.min(1440, Math.round(y / panel.view.hourHeight * 4) * 15))
                        panel.view.draftRange(Math.min(originMinute, edge), edge === originMinute ? originMinute + 15 : Math.max(originMinute, edge))
                    }
                    onPressed: mouse => {
                        slotInput.forceActiveFocus(Qt.MouseFocusReason)
                        pressY = mouse.y
                        pointerY = mouse.y - timeView.contentY
                        dragged = false
                        originMinute = Math.min(1425, Math.max(0, Math.floor(mouse.y / panel.view.hourHeight * 4) * 15))
                        const column = panel.first + Math.min(panel.days - 1, Math.max(0, Math.floor(mouse.x / panel.colWidth)))
                        panel.view.draftStarted(column, panel.dateAt(column), originMinute)
                        panel.picking = true
                    }
                    onPositionChanged: mouse => {
                        if (!panel.picking) return
                        pointerY = mouse.y - timeView.contentY
                        if (Math.abs(mouse.y - pressY) >= Qt.styleHints.startDragDistance) dragged = true
                        updateRange(mouse.y)
                    }
                    onReleased: mouse => {
                        if (!panel.picking) return
                        updateRange(mouse.y)
                        panel.picking = false
                        if (mouse.x < 0 || mouse.x > width) return
                        panel.view.draftPicked(slot, slotInput.mapToItem(slot, mouse.x, mouse.y))
                    }
                    onCanceled: panel.picking = false
                    Keys.onEscapePressed: panel.picking = false
                    // Near the top or bottom edge, a drag scrolls the grid.
                    Timer {
                        interval: 16
                        running: panel.picking && slotInput.dragged && (slotInput.pointerY < 28 || slotInput.pointerY > timeView.height - 28)
                        repeat: true
                        onTriggered: {
                            const y = slotInput.pointerY
                            const delta = y < 28 ? -Math.min(12, (28 - y) / 3) : Math.min(12, (y - timeView.height + 28) / 3)
                            timeView.contentY = Math.max(0, Math.min(timeView.contentHeight - timeView.height, timeView.contentY + delta))
                            slotInput.updateRange(timeView.contentY + y)
                        }
                    }
                }
                // M10: the new block follows the pointer in 15-minute jumps (no glide).
                Rectangle {
                    id: slot
                    objectName: panel.front ? "calendarDraftSlot" : ""
                    visible: panel.front && (panel.picking || panel.view.draftShown)
                    z: 1
                    x: (panel.view.draftColumn - panel.first) * panel.colWidth + 2
                    y: panel.view.draftFirst * panel.view.hourHeight / 60 + 1
                    width: Math.max(2, panel.colWidth - 5)
                    height: Math.max(8, (panel.view.draftLast - panel.view.draftFirst) * panel.view.hourHeight / 60 - 2)
                    radius: Theme.radiusXs; clip: true
                    color: panel.view.draftColors.fill; border.color: panel.view.draftColors.bar
                    Label {
                        anchors { left: parent.left; right: parent.right; top: parent.top; margins: 4 }
                        style: Theme.text.labelSm; color: panel.view.draftColors.ink
                        text: panel.view.draftTitle
                        elide: Text.ElideRight
                    }
                }
                // The now line: a 1 px jump each minute, with no animation (M16).
                Item {
                    visible: panel.hasToday
                    width: timeView.width; height: 1
                    y: Math.round(panel.view.nowMinute * panel.view.hourHeight / 60); z: 2
                    Rectangle { anchors.fill: parent; color: Theme.accentSolid; opacity: 0.4 }
                    Rectangle {
                        x: (panel.todayColumn - panel.first) * panel.colWidth
                        width: panel.colWidth; height: 2; color: Theme.accentSolid
                        Rectangle { x: -4; y: -3; width: 8; height: 8; radius: 4; color: Theme.accentSolid }
                    }
                }
            }
        }
    }
    // M15: the lane changed its height. The grid starts where the old lane ended and moves by a
    // transform; the time at its top edge stays.
    function shiftGrid(dy) {
        laneShift.stop()
        if (!dy || Theme.motionScale === 0) return
        laneShift.from = -dy
        laneShift.start()
    }
    YAnimator {
        id: laneShift
        target: timeView
        to: 0
        duration: Theme.duration.base * Theme.motionScale
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.standard
    }
    // M4: the grid scrolls in time so that `contentY` is at its top.
    function scrollTo(y) {
        scroll.stop()
        const to = Math.max(0, Math.min(timeView.contentHeight - timeView.height, y))
        if (Theme.motionScale === 0 || !front) { timeView.contentY = to; return }
        reach = { top: to }
        scroll.from = -timeView.contentY
        scroll.to = -to
        scroll.start()
    }
    YAnimator {
        id: scroll
        target: timeView.contentItem
        onFinished: panel.reach = null
        duration: Theme.duration.push * Theme.motionScale
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.enter
    }
}
