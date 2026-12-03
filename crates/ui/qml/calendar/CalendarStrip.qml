import QtQuick
import Hyperbox.Ui

// The panes of one calendar view (a day or week range, or a month), side by side on one track:
// across, or one above the other (`vertical`, the month's weeks). Each pane holds a frozen frame:
// the outgoing pane keeps what it showed while the incoming pane binds to the new data. Every
// motion is an Animator (docs/adr/0012, calendar.md):
//   slide(frame, px)    M1: the track moves by px, with the new pane already beside the old one
//   follow(px), snap(v) M3: the track follows the fingers, then settles on a unit edge at the
//                       finger speed v (GestureMotion)
//   followAcross(px), settleAcross(v), slideAcross(side)  across a vertical track (the month):
//                       the pane beside (the next or previous month) follows the fingers 1:1 and
//                       slides into place on release; the owner adopts its frame (acrossSettled)
//   jump(frame, side)   M2: the new pane comes push-offset from its side and fades in; the old fades out
//   crossFade(frame)    M5: the new pane fades in while the old fades out, in place
//   fadeOver(frame)     M6: the new pane fades in over the old, which stays opaque below
//   show(frame)         no motion; update(frame) gives the front pane a new frame in place
// A new motion starts from what is on the screen. With no free pane, the running motion ends at once.
// At rest, the hidden panes hold the frames beside the front one (prepare), so a swipe or a step
// shows a pane that is built already: binding a frame builds its events, which costs frames.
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
    // The frames to build ahead while the strip rests (a swipe's neighbours by default; the month
    // adds the next and previous months, for J and K). Each needs a pane besides the front one.
    property var ahead: () => [neighbour(-1), neighbour(1)]
    // The panes are one above the other: the track moves up and down.
    property bool vertical: false
    // A part that stays above the panes (the month's weekday names), and its height.
    property Component header: null
    property real headerHeight: 0
    // The length of a pane along the track.
    readonly property real span: vertical ? viewport.height : viewport.width
    // Pixels of one snap step (a range, a day or a week row) for follow and snap.
    property real unit: span
    readonly property bool moving: swipe.active || swipe.waiting || travel.running || fades.running || across.active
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
        return cell.visible && (cell.body.item === pinned || cell.pos + at() < span && cell.pos + at() + span > 0)
    }
    // A pane's body that stays shown while it is away from the front: a drag in it goes on.
    property Item pinned: null
    function pin(body) {
        const was = pinned
        pinned = body
        // Above the front pane: only its dragged block shows over the range that slides in.
        const held = body ? cells().find(c => c.body.item === body) : null
        if (held) held.z = 2
        if (!body && was && !moving) {
            const cell = cells().find(c => c.body.item === was)
            if (cell && cell !== front) cell.visible = false
        }
    }
    // The track's place along its axis (the GUI thread's value).
    function at() { return vertical ? track.y : track.x }
    function setAt(value) {
        if (vertical) track.y = value
        else track.x = value
    }
    // The running travel: the Animator for the track's axis.
    function travelling() { return vertical ? travelY : travelX }
    // A pane that is not on the screen now, or null; one that holds none of `keep` first, and
    // with `strict`, only such a pane.
    function spare(keep = [], strict = false) {
        const free = cells().filter(cell => cell !== front && !onScreen(cell))
        return free.find(cell => !keep.includes(cell)) ?? (strict ? null : free[0] ?? null)
    }
    // Two frames that show the same thing: the same text from the model, days and focus month.
    function same(a, b) {
        return !!a && !!b && !!a.json && a.json === b.json && a.first === b.first && a.days === b.days
            && (a.viewDate?.getMonth() ?? -1) === (b.viewDate?.getMonth() ?? -1)
    }
    // A hidden pane that holds a frame like `frame`, or null; none of `skip`.
    function built(frame, skip = []) {
        return cells().find(cell => cell !== front && !onScreen(cell) && !skip.includes(cell) && same(cell.frame, frame)) ?? null
    }
    // The front pane at the origin with the track at rest; the other panes hide.
    function normalize() {
        travel.stop()
        fades.stop()
        swipe.active = false
        swipe.waiting = false
        swipe.neighbours = ({})
        across.stop()
        across.active = false
        across.cells = ({})
        for (const cell of cells()) {
            cell.body.x = 0
            cell.body.y = 0
            cell.opacity = 1
            cell.visible = cell === front || cell.body.item === pinned
            cell.z = cell.body.item === pinned && cell !== front ? 2 : cell === front ? 1 : 0
        }
        // A pinned pane keeps its place beside the front one.
        const held = cells().find(c => c !== front && c.body.item === pinned)
        if (held) held.pos -= front.pos
        front.pos = 0
        setAt(0)
        settled()
        prepareSoon.restart()
    }
    // Ends the running motion at its destination.
    function finish() {
        if (travel.running || fades.running || swipe.active || across.active || at() !== -front.pos) normalize()
    }
    function take(frame) {
        let cell = built(frame)
        if (cell) {
            cell.body.x = 0
            cell.body.y = 0
            cell.opacity = 1
            cell.visible = true
            return cell
        }
        cell = spare()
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
        prepareSoon.restart()
    }
    // At rest: the hidden panes take the frames `ahead` names, and keep a frame that is the same
    // already. It runs on the turn after the strip settled, so it never delays the landing, and it
    // builds one pane per turn, so the work never becomes one long frame.
    function prepare() {
        if (!visible || !front || moving || !front.frame) return
        // A frame whose layout is not made yet waits: rangeReady asks again (prepareLater).
        const frames = ahead().filter(f => !!f && !!f.json)
        const kept = []
        const missing = []
        for (const frame of frames) {
            const cell = built(frame, kept)
            if (cell) kept.push(cell)
            else missing.push(frame)
        }
        if (!missing.length) return
        const cell = spare(kept, true)
        if (!cell) return
        cell.frame = missing[0]
        // The hidden pane's layout runs in the next frame, now at rest, and not in the first frame
        // of a swipe: nothing on the screen changed, so ask for that frame.
        Window.window?.update()
        if (missing.length > 1) prepareSoon.restart()
    }
    // The frames beside the front one may have changed (a layout made ahead is ready).
    function prepareLater() { prepareSoon.restart() }
    onVisibleChanged: if (visible) prepareSoon.restart()
    Timer { id: prepareSoon; interval: 0; onTriggered: strip.prepare() }
    // The track's place on the screen (the travel runs on the render thread).
    function onScreenAt() {
        const t = travelling()
        return t.running ? Motion.value(t.from, t.to, t.easing.bezierCurve, travel.startedAt, t.duration) : at()
    }
    function stopTravel() {
        const place = onScreenAt()
        travelling().stop()
        setAt(place)
    }
    function slide(frame, px, ms = Theme.duration.push) {
        // A pinned pane (a drag in it) keeps its frame: the slide runs even with no motion.
        if (!front || !px || (Theme.motionScale === 0 && !pinned)) { show(frame); return }
        stopTravel()
        const from = front
        const cell = take(frame)
        cell.pos = from.pos + px
        cell.z = 1
        front = cell
        run(-cell.pos, ms)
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
    // The track travels to `to` over `ms` (times motionScale, unless the time is already scaled).
    function run(to, ms, scaled = false) {
        const t = travelling()
        t.from = at()
        t.to = to
        t.duration = Math.max(1, scaled ? ms : ms * Theme.motionScale)
        travel.startedAt = Date.now()
        t.start()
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
        let reach = -front.pos - (at() + px)
        const side = Math.sign(reach)
        if (side && !(side in swipe.neighbours)) {
            const frame = neighbour(side)
            const cell = frame ? take(frame) : null
            if (cell) {
                cell.pos = front.pos + side * span
                cell.z = 1
            }
            const map = Object.assign({}, swipe.neighbours)
            map[side] = cell
            swipe.neighbours = map
        }
        const limit = side && swipe.neighbours[side] ? span : 0
        reach = Math.max(-limit, Math.min(limit, reach))
        setAt(-front.pos - reach)
    }
    // M3: the fingers lifted at `velocity` px/s (positive: toward earlier days). A track of whole
    // panes commits to the next pane or returns (GestureMotion.commits); a track of smaller units
    // (week rows) lands on the unit edge nearest to where the speed carries it. The settle starts
    // at the finger speed.
    function snap(velocity = 0) {
        if (!swipe.active) return
        const reach = -front.pos - at()
        const side = Math.sign(reach)
        let steps
        if (unit >= span) {
            steps = side && swipe.neighbours[side] && GestureMotion.commits(Math.abs(reach) / span, -velocity * side) ? side : 0
        } else {
            const carried = reach - velocity * Theme.duration.pop / 1000
            const most = Math.floor(span / unit)
            steps = Math.max(swipe.neighbours[-1] ? -most : 0, Math.min(swipe.neighbours[1] ? most : 0, Math.round(carried / unit)))
        }
        swipe.steps = steps
        swipe.active = false
        swipe.waiting = true
        const to = -front.pos - steps * unit
        const ms = GestureMotion.settleDuration(to - at(), velocity)
        if (to === at() || ms === 0) {
            setAt(to)
            landed()
        } else {
            run(to, ms, true)
        }
    }
    // Across a vertical track (the month): `aside(side)` gives the frame beside the front pane
    // (1: the next month, from the right; -1: the previous one, from the left). It follows the
    // fingers 1:1; with nothing beside, the front pane stretches. On release both panes slide from
    // the finger speed, into place (acrossSettled(side): the owner adopts that frame) or back.
    property var aside: side => null
    signal acrossSettled(int side)
    function followAcross(px) {
        if (!front) return
        if (!across.active) {
            finish()
            across.active = true
            across.cells = ({})
        }
        across.stop()
        const width = viewport.width
        const side = px < 0 ? 1 : px > 0 ? -1 : 0
        if (side && !(side in across.cells)) {
            const frame = aside(side)
            const cell = frame ? take(frame) : null
            if (cell) {
                cell.pos = front.pos
                cell.z = 1
            }
            const map = Object.assign({}, across.cells)
            map[side] = cell
            across.cells = map
        }
        const cell = side ? across.cells[side] : null
        for (const s of [-1, 1]) {
            const other = across.cells[s]
            if (other && other !== cell) other.visible = false
        }
        across.side = cell ? side : 0
        if (cell) {
            cell.visible = true
            front.body.x = Math.max(-width, Math.min(width, px))
            cell.body.x = front.body.x + side * width
        } else {
            front.body.x = GestureMotion.rubberBand(px, width)
        }
    }
    // The fingers lifted at `velocity` px/s.
    function settleAcross(velocity) {
        if (!across.active) return
        const side = across.side
        const cell = side ? across.cells[side] : null
        const commit = !!cell && GestureMotion.commits(Math.abs(front.body.x) / viewport.width, -velocity * side)
        across.run(cell, side, commit ? -side * viewport.width : 0, commit ? side : 0,
                   GestureMotion.settleDuration((commit ? -side * viewport.width : 0) - front.body.x, velocity))
    }
    // A step with no fingers (a tilt wheel or Shift+wheel notch): the month beside slides in.
    function slideAcross(side) {
        if (!front || across.active) return
        followAcross(0)
        const frame = aside(side)
        const cell = frame ? take(frame) : null
        if (!cell) { normalize(); return }
        cell.pos = front.pos
        cell.z = 1
        cell.body.x = side * viewport.width
        across.run(cell, side, -side * viewport.width, side, Theme.duration.push * Theme.motionScale)
    }
    QtObject {
        id: across
        property bool active: false
        property var cells: ({})
        property int side: 0
        property int committed: 0
        function stop() {
            out.stop()
            into.stop()
        }
        // Both panes travel to `to` (the front's x) over `ms`; `committed` is the side adopted.
        function run(cell, side, to, committed, ms) {
            across.committed = committed
            out.target = strip.front.body
            out.from = strip.front.body.x
            out.to = to
            out.duration = Math.max(1, ms)
            if (cell) {
                into.target = cell.body
                into.from = cell.body.x
                into.to = to + side * viewport.width
                into.duration = out.duration
                into.start()
            }
            out.start()
        }
    }
    XAnimator {
        id: out
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.enter
        onFinished: if (across.committed) strip.acrossSettled(across.committed); else strip.normalize()
    }
    XAnimator { id: into; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
    function landed() {
        if (swipe.steps === 0) normalize()
        else snapped(swipe.steps)
    }
    // The frame for where a swipe came to rest: it replaces the panes there, with no motion.
    function adopt(frame) {
        stopTravel()
        const place = -at()
        // The pane the swipe came to rest on shows this frame already, most often.
        const resting = cells().find(c => c.visible && c.pos === place && same(c.frame, frame))
        const cell = resting ?? spare() ?? front
        if (cell !== resting) cell.frame = frame
        cell.pos = place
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

    Loader {
        width: strip.width
        height: strip.headerHeight
        active: strip.header !== null
        sourceComponent: strip.header
    }
    Item {
        id: viewport
        y: strip.headerHeight
        width: strip.width
        height: strip.height - strip.headerHeight
        clip: strip.headerHeight > 0
        Item {
            id: track
            width: viewport.width
            height: viewport.height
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
                    x: strip.vertical ? 0 : pos
                    y: strip.vertical ? pos : 0
                    width: viewport.width
                    height: viewport.height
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
    }
    QtObject {
        id: travel
        property real startedAt: 0
        readonly property bool running: travelX.running || travelY.running
        function stop() { travelX.stop(); travelY.stop() }
    }
    XAnimator {
        id: travelX
        target: track
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.enter
        onFinished: swipe.waiting ? strip.landed() : strip.normalize()
    }
    YAnimator {
        id: travelY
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
