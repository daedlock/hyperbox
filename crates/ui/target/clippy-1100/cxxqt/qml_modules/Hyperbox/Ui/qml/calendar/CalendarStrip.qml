import QtQuick
import Hyperbox.Ui

// The panes of one calendar view (a day or week range, or a month), side by side on one track.
// Each pane holds a frozen frame: the outgoing pane keeps what it showed while the incoming pane
// binds to the new data. Every motion is an Animator (docs/adr/0012, calendar.md):
//   slide(frame, px)    M1: the track moves by px, with the new pane already beside the old one
//   follow(px), snap()  M3: the track follows the fingers, then settles on a unit edge
//   jump(frame, side)   M2: the new pane comes push-offset from its side and fades in; the old fades out
//   crossFade(frame)    M5: the new pane fades in while the old fades out, in place
//   fadeOver(frame)     M6: the new pane fades in over the old, which stays opaque below
//   show(frame)         no motion; update(frame) gives the front pane a new frame in place
// A new motion starts from what is on the screen. With no free pane, the running motion ends at once.
Item {
    id: strip

    // An Item with `property var frame` and `property bool front`.
    required property Component pane
    property int paneCount: 3
    // The pane that shows the newest frame; null before the first frame.
    property Item front: null
    // A first frame that came before the panes: an asynchronous Loader makes them after the
    // page that asks for it (the calendar opened empty, 2026-11-16).
    property var firstFrame: null
    // Called with -1 (earlier) or 1 (later) when a swipe needs the frame on that side.
    property var neighbour: side => null
    // Pixels of one snap step (a day) for follow and snap.
    property real unit: width
    readonly property bool moving: swipe.active || swipe.waiting || travel.running || fades.running
    // A swipe settled `steps` units from where it started; the owner answers with adopt(frame).
    signal snapped(int steps)
    // The track is at rest with the front pane in the viewport.
    signal settled()

    clip: true

    function cells() {
        const list = []
        for (let i = 0; i < panes.count; ++i) if (panes.itemAt(i)) list.push(panes.itemAt(i))
        return list
    }
    function onScreen(cell) {
        return cell.visible && cell.pos + track.x < width && cell.pos + track.x + width > 0
    }
    // A pane that is not on the screen now, or null.
    function spare() {
        return cells().find(cell => cell !== front && !onScreen(cell)) ?? null
    }
    // The front pane at the origin with the track at rest; the other panes hide.
    function normalize() {
        travel.stop()
        fades.stop()
        swipe.active = false
        swipe.waiting = false
        swipe.neighbours = ({})
        for (const cell of cells()) {
            cell.body.x = 0
            cell.opacity = 1
            cell.visible = cell === front
            cell.z = cell === front ? 1 : 0
            // A hidden pane lets its frame go: its events go back to the pool.
            if (cell !== front) cell.frame = null
        }
        front.pos = 0
        track.x = 0
        settled()
    }
    // Ends the running motion at its destination.
    function finish() {
        if (travel.running || fades.running || swipe.active || track.x !== -front.pos) normalize()
    }
    function take(frame) {
        let cell = spare()
        if (!cell) {
            finish()
            cell = spare()
        }
        cell.frame = frame
        cell.body.x = 0
        cell.opacity = 1
        cell.visible = true
        return cell
    }
    function show(frame) {
        if (!front) front = panes.itemAt(0)
        if (!front) { firstFrame = frame; return }
        firstFrame = null
        front.frame = frame
        normalize()
    }
    function update(frame) {
        if (!front) show(frame)
        else front.frame = frame
    }
    // The track's x on the screen (the travel runs on the render thread).
    function trackX() {
        return travel.running ? Motion.value(travel.from, travel.to, travel.easing.bezierCurve, travel.startedAt, travel.duration) : track.x
    }
    function stopTravel() {
        const x = trackX()
        travel.stop()
        track.x = x
    }
    function slide(frame, px) {
        if (!front || Theme.motionScale === 0 || !px) { show(frame); return }
        stopTravel()
        const from = front
        const cell = take(frame)
        cell.pos = from.pos + px
        cell.z = 1
        front = cell
        run(-cell.pos, Theme.duration.push)
    }
    function jump(frame, side) {
        place(frame, Theme.duration.exit, Theme.easing.exit, Theme.duration.push, Theme.easing.enter, side * Theme.pushOffset, false)
    }
    function crossFade(frame) {
        place(frame, Theme.duration.base, Theme.easing.standard, Theme.duration.base, Theme.easing.standard, 0, false)
    }
    function fadeOver(frame) {
        place(frame, Theme.duration.fast, Theme.easing.standard, Theme.duration.fast, Theme.easing.standard, 0, true)
    }
    function place(frame, outMs, outCurve, inMs, inCurve, offset, keepOld) {
        if (!front) { show(frame); return }
        finish()
        const from = front
        const cell = take(frame)
        cell.pos = from.pos
        cell.z = 2
        from.z = 1
        front = cell
        fadeOut.target = from
        fadeOut.to = keepOld ? 1 : 0
        fadeOut.duration = Theme.fade(outMs)
        fadeOut.easing.bezierCurve = outCurve
        fadeIn.target = cell
        fadeIn.duration = Theme.fade(inMs)
        fadeIn.easing.bezierCurve = Theme.motionScale > 0 ? inCurve : Theme.easing.standard
        push.target = cell.body
        push.from = Theme.motionScale > 0 ? offset : 0
        push.duration = inMs * Theme.motionScale
        push.easing.bezierCurve = inCurve
        cell.opacity = 0
        fades.start()
    }
    function run(to, ms) {
        travel.from = track.x
        travel.to = to
        travel.duration = Math.max(1, ms * Theme.motionScale)
        travel.startedAt = Date.now()
        travel.start()
    }

    // M3: the fingers move the track by px (positive: toward earlier days).
    function follow(px) {
        if (!front) return
        if (!swipe.active) {
            if (swipe.waiting && travel.running) stopTravel()
            else finish()
            swipe.waiting = false
            swipe.active = true
        }
        // How far the viewport is past the front pane; positive toward later days.
        let reach = -front.pos - (track.x + px)
        const side = Math.sign(reach)
        if (side && !(side in swipe.neighbours)) {
            const frame = neighbour(side)
            const cell = frame ? take(frame) : null
            if (cell) {
                cell.pos = front.pos + side * width
                cell.z = 1
            }
            const map = Object.assign({}, swipe.neighbours)
            map[side] = cell
            swipe.neighbours = map
        }
        const limit = side && swipe.neighbours[side] ? width : 0
        reach = Math.max(-limit, Math.min(limit, reach))
        track.x = -front.pos - reach
    }
    // M3: the fingers lifted; settle on the nearest unit edge.
    function snap() {
        if (!swipe.active) return
        const reach = -front.pos - track.x
        swipe.steps = Math.round(reach / unit)
        swipe.active = false
        swipe.waiting = true
        const to = -front.pos - swipe.steps * unit
        if (to === track.x || Theme.motionScale === 0) {
            track.x = to
            landed()
        } else {
            run(to, Theme.duration.base)
        }
    }
    function landed() {
        if (swipe.steps === 0) normalize()
        else snapped(swipe.steps)
    }
    // The frame for where a swipe came to rest: it replaces the panes there, with no motion.
    function adopt(frame) {
        stopTravel()
        const at = -track.x
        const cell = spare() ?? front
        cell.frame = frame
        cell.pos = at
        cell.visible = true
        front = cell
        normalize()
    }

    QtObject {
        id: swipe
        property bool active: false
        // Settled away from the start; the new frame is on its way.
        property bool waiting: false
        property var neighbours: ({})
        property int steps: 0
    }

    Item {
        id: track
        width: strip.width
        height: strip.height
        Repeater {
            id: panes
            model: strip.paneCount
            onItemAdded: (index, item) => { if (index === 0 && strip.firstFrame) strip.show(strip.firstFrame) }
            delegate: Item {
                id: cell
                required property int index
                property real pos: 0
                property var frame: null
                readonly property alias body: body
                x: pos
                width: strip.width
                height: strip.height
                visible: false
                Loader {
                    id: body
                    width: cell.width
                    height: cell.height
                    sourceComponent: strip.pane
                    Binding { target: body.item; property: "frame"; value: cell.frame; when: body.item !== null }
                    Binding { target: body.item; property: "front"; value: strip.front === cell; when: body.item !== null }
                }
            }
        }
    }
    XAnimator {
        id: travel
        property real startedAt: 0
        target: track
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.enter
        onFinished: swipe.waiting ? strip.landed() : strip.normalize()
    }
    ParallelAnimation {
        id: fades
        onFinished: strip.normalize()
        OpacityAnimator { id: fadeOut; from: 1; easing.type: Easing.BezierSpline }
        OpacityAnimator { id: fadeIn; from: 0; to: 1; easing.type: Easing.BezierSpline }
        XAnimator { id: push; to: 0; easing.type: Easing.BezierSpline }
    }
}
