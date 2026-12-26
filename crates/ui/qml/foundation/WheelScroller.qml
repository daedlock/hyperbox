import QtQuick
import Hyperbox.Ui

// Native wheel and touchpad scrolling for a Flickable (docs/adr/0008):
// - a touchpad moves the content with the fingers, 2.5 px per pixel of finger travel (GTK 4's
//   factor, so it keeps pace with GTK apps on the same desktop). On macOS the system supplies
//   momentum. Elsewhere a fast lift starts a glide (exponential friction, as GTK); a new swipe
//   during a glide adds to its speed; fingers that stop before they lift do not glide;
// - a mouse wheel moves one step per notch (GTK's step: the view height to the power 2/3, scaled
//   by the desktop's wheel lines), eased over duration-fast; more notches extend the same move;
//   with Smooth scrolling off (`Theme.smoothScrolling`), each notch and reading key moves at once,
//   as in a browser with its smooth scrolling off; the touchpad does not change;
// - reduced motion: no easing and no glide;
// - `overscroll`, on a platform whose scroll views are `elastic` (macOS; GNOME and KDE stop at the
//   edge): a touchpad past the start or the end moves the content on with resistance, as AppKit's
//   NSScrollView (`stiffness`: 1 px per 20 px of finger travel), and it springs back when the
//   fingers lift, as AppKit's rebound. System momentum releases the stretch and can scroll
//   up to an end, but cannot pull past it. A glide that runs into an end bounces there. A transform
//   moves the content: contentY stays at the end, so the view lays out nothing. A view that
//   opts in keeps such a scroll (the item below no longer gets it), so only outer views set it.
//   Not under reduced motion. A mouse never stretches and never scrolls past an end, as on macOS, where only a trackpad or a
//   Magic Mouse is elastic. Fingers are known by the event's source (WheelSource), not by its
//   deltas: macOS gives a mouse wheel a pixel delta too, and the wheel then stretched the list.
//   The stretch never outlives the fingers: it also springs back on a wheel notch, a press, a
//   pointer that moves (two fingers on a touchpad move no pointer) and, for a touchpad without
//   scroll phases (no ScrollEnd ever comes), after a pause, as the gesture recognizer ends such a
//   swipe. Without this, a ScrollEnd the window never got (the pointer left it, a continuous
//   source) left the list past its top for good.
// Qt's own Flickable wheel (a kinetic flick per notch, about 72 px) is replaced. The scroller lies
// over the view, so it also takes the wheel over content that would keep it (an HTML mail view).
// It is an Item with a WheelHandler only, so presses, clicks and hover go through (a MouseArea,
// even with no accepted buttons, kept presses from the controls below). Ctrl+wheel and wheels
// the view cannot use go to the item below.
//     ListView { id: rows; WheelScroller { flickable: rows } }
Item {
    id: root

    required property Flickable flickable
    property bool overscroll: false
    // Content pixels per pixel of finger travel (GTK 4: MAGIC_SCROLL_FACTOR). At 1:1 the owner
    // found the app slow next to GTK and browser windows.
    readonly property real touchpadFactor: 2.5
    // Friction of the glide, per second (GTK: 4): the speed falls to 1/e in 250 ms.
    readonly property real friction: 4
    // Below this speed (px/s) a glide stops, and a lift does not start one.
    readonly property real minVelocity: 30
    // The finger samples that set the glide speed: the last 150 ms before the lift (GTK).
    readonly property int sampleWindow: 150
    // The platform stretches its scroll views past an end (macOS). On Linux a stretch made the app
    // feel like a web page (user feedback, 2026-12-16).
    property bool elastic: Qt.platform.os === "osx"
    // AppKit's elasticity, read from AppKit (_NSElasticDeltaForReboundDelta and
    // _NSElasticDeltaForTimeDelta, macOS 27; WebKit's ScrollingEffectsController has the same
    // numbers): the stretch is the finger travel / stiffness, and a rebound from x0 at speed v0 is
    // (x0 + v0 · amplitude · t) · e^(−stiffness / period · t).
    readonly property real stiffness: 20
    readonly property real reboundPeriod: 1.6
    readonly property real reboundAmplitude: 0.31

    // The person uses the view: a press on it (a right press only asks for a menu), or a scroll with the wheel, the touchpad or a reading
    // key, also where the view is at its end. A touchpad's momentum does not count: it goes on after
    // the fingers lift, and can reach content that opened since.
    signal used()

    // The view moves now: a wheel step, a touchpad move or a glide. A scroll bar shows on it.
    readonly property bool scrolling: step.running || glide.running || home.running || recent.running
    // Finger travel past an end, in content px: positive past the start.
    property real stretch: 0
    // Where the fingers hold the stretch (the last finger event's place in the view).
    property point held: Qt.point(0, 0)

    parent: flickable // over the content, not inside it
    anchors.fill: parent
    z: 2

    property var samples: []
    // The glide that a new swipe stopped: { velocity, time }, or null. Its speed adds to the
    // next glide (GTK's velocity accumulation), so repeated swipes go further each time.
    property var carried: null
    // A touchpad can still send momentum for the content that halt() replaced.
    property bool interrupted: false

    // The bounds of contentY (or contentX), with the view's margins.
    function minY() { return flickable.originY - flickable.topMargin }
    function maxY() { return Math.max(minY(), flickable.originY + flickable.contentHeight + flickable.bottomMargin - flickable.height) }
    function minX() { return flickable.originX - flickable.leftMargin }
    function maxX() { return Math.max(minX(), flickable.originX + flickable.contentWidth + flickable.rightMargin - flickable.width) }
    function clamp(v, lo, hi) { return Math.max(lo, Math.min(hi, v)) }

    // One wheel notch in pixels.
    function notch() {
        return Math.pow(Math.max(1, flickable.height), 2 / 3) * Qt.styleHints.wheelScrollLines / 3
    }

    // Stops a wheel step or a glide where it is.
    function stop() {
        step.stop()
        glide.stop()
        home.stop()
    }
    // Stops every scroll, and the view no longer counts as scrolling (new content replaces it).
    function halt() {
        // A swipe at an edge or over a short message can have momentum without a single sample.
        if (wheelSource.scrollActive() || samples.length || stretch !== 0 || carried) interrupted = true
        samples = []
        carried = null
        quiet.stop()
        bounce.stop()
        setStretch(0)
        stop()
        recent.stop() // after step.stop(), which restarts it
    }

    function moveBy(dy) {
        flickable.contentY = clamp(flickable.contentY - dy, minY(), maxY())
        recent.restart()
    }

    // Reads each wheel event's source before the handler below gets it.
    WheelSource { id: wheelSource; anchors.fill: parent }

    WheelHandler {
        target: null
        // WheelHandler takes only a mouse wheel by default: touchpad events (Wayland's finger
        // source) then went past it, to the list's Flickable or into Chromium's view.
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        onWheel: event => root.handle(event, wheelSource.fingers)
    }

    // One wheel event: { angleDelta, pixelDelta, phase, modifiers, accepted }, from `fingers` on a
    // touchpad (or a Magic Mouse) or from a wheel. Fingers are known by the event's source, never
    // by its deltas: macOS gives a mouse wheel a pixel delta too.
    function handle(wheel, fingers) {
        if (wheel.modifiers & Qt.ControlModifier) {
            wheel.accepted = false
            return
        }
        // A new swipe can start without the old ScrollEnd or a ScrollBegin.
        if (wheel.phase === Qt.ScrollBegin || wheel.phase === Qt.ScrollUpdate) interrupted = false
        if (interrupted && wheel.phase === Qt.ScrollMomentum && wheel.pixelDelta.y !== 0) {
            wheel.accepted = true
            return
        }
        // Wayland ends a touchpad scroll with a ScrollEnd of no distance. A sideways swipe ends
        // with one too; the item below that took the swipe needs it.
        if (wheel.phase === Qt.ScrollEnd) {
            wheel.accepted = interrupted || samples.length > 0 || stretch !== 0
            interrupted = false
            springBack()
            startGlide()
            return
        }
        // A mouse notch (or a new scroll's begin) ends a stretch whose lift never came.
        if (!fingers) springBack()
        const dy = fingers ? wheel.pixelDelta.y * touchpadFactor : wheel.angleDelta.y / 120 * notch()
        if (dy !== 0 && wheel.phase !== Qt.ScrollMomentum) used()
        if (fingers && overStretch(dy, wheel)) {
            wheel.accepted = true
            return
        }
        if (dy === 0 || (dy > 0 && flickable.contentY <= minY()) || (dy < 0 && flickable.contentY >= maxY())) {
            // Horizontal, or at the end already: the item below can use it.
            const sideways = wheel.angleDelta.x !== 0 || wheel.pixelDelta.x !== 0
            wheel.accepted = !(dy === 0 && sideways && maxX() <= minX())
            if (fingers && dy !== 0) glide.stop()
            return
        }
        if (fingers) {
            if (glide.running) carried = { velocity: glide.velocity, time: Date.now() }
            stop()
            moveBy(dy)
            const now = Date.now()
            samples = samples.filter(s => now - s.t <= sampleWindow).concat([{ t: now, dy: dy }])
        } else {
            scrollBy(dy)
        }
    }

    // Overscroll: the fingers move past an end, or back from it. True when it took `dy`.
    function overStretch(dy, wheel) {
        if (!overscroll || !elastic || Theme.motionScale === 0) return false
        // Cocoa sends ScrollEnd after momentum. Start the rebound once, and let later packets
        // scroll within the bounds without taking hold of the rebound again.
        if (wheel.phase === Qt.ScrollMomentum) {
            springBack()
            return false
        }
        if (dy === 0) return false
        if (bounce.running) {
            bounce.stop()
            stretch = shift.y * stiffness * touchpadFactor
        }
        if (stretch === 0) {
            const past = (dy > 0 && flickable.contentY <= minY()) || (dy < 0 && flickable.contentY >= maxY())
            if (!past || maxY() <= minY()) return false
            stop()
            samples = []
        }
        const next = stretch + dy
        if (stretch !== 0 && Math.sign(next) !== Math.sign(stretch)) {
            // Back past the end: the rest scrolls the content.
            setStretch(0)
            quiet.stop()
            moveBy(next)
            return true
        }
        setStretch(next)
        held = Qt.point(wheel.x ?? 0, wheel.y ?? 0)
        if (wheel.phase === Qt.NoScrollPhase) quiet.restart()
        return true
    }
    // `value` is in content px, the finger travel times touchpadFactor; AppKit divides the
    // finger travel.
    function setStretch(value) {
        stretch = value
        shift.y = value / touchpadFactor / stiffness
    }
    // The fingers lifted: the content goes back from where it is on the screen.
    function springBack() {
        quiet.stop()
        if (stretch === 0) return
        stretch = 0
        rebound(0)
    }
    // AppKit's rebound from the stretch on screen, at `speed` px/s past the end (a glide that ran
    // into it): out a little, then back.
    function rebound(speed) {
        bounce.from = shift.y
        bounce.speed = speed
        bounce.elapsed = 0
        bounce.restart()
    }
    // A transform on the content, not contentY: the view keeps its bounds and lays out nothing.
    // Flickable owns its content item's y, so no Animator can move it; this one number animates
    // on the GUI thread and moves one transform node.
    Translate { id: shift }
    Component.onCompleted: if (overscroll) flickable.contentItem.transform = [shift]
    FrameAnimation {
        id: bounce
        property real from: 0
        property real speed: 0
        property real elapsed: 0
        onTriggered: {
            elapsed += frameTime
            const y = (from + speed * root.reboundAmplitude * elapsed)
                    * Math.exp(-root.stiffness / root.reboundPeriod * elapsed)
            // A bounce from the end peaks at period / stiffness; it ends after that.
            if (Math.abs(y) < 0.5 && elapsed >= root.reboundPeriod / root.stiffness) {
                shift.y = 0
                stop()
            } else {
                shift.y = y
            }
        }
    }
    // A touchpad without scroll phases sends no ScrollEnd: a pause ends its stretch, as the
    // gesture recognizer ends such a swipe after the same time.
    Timer {
        id: quiet
        interval: 150
        onTriggered: root.springBack()
    }
    // A pointer that moves while the content is stretched is a mouse, or fingers whose lift the
    // window never saw: two fingers that scroll a touchpad move no pointer. Enabled only while
    // stretched, so hover costs nothing otherwise.
    HoverHandler {
        enabled: root.stretch !== 0
        onPointChanged: {
            if (enabled && Math.hypot(point.position.x - root.held.x, point.position.y - root.held.y) > 4)
                root.springBack()
        }
    }

    // An eased step of `dy` pixels (a wheel notch, a key), as one move with the rest of a running
    // step. Positive `dy` moves the content down (toward the start), as the wheel's delta.
    function scrollBy(dy) {
        glide.stop()
        home.stop()
        if (Theme.motionScale === 0 || !Theme.smoothScrolling) {
            step.stop()
            moveBy(dy)
            return
        }
        // The rest of a running step, and this one, from here, inside the bounds (a step back at
        // the top does not net against distance the view cannot move).
        const rest = step.running ? stepDistance * (1 - stepDone) : 0
        const to = clamp(clamp(flickable.contentY - rest, minY(), maxY()) - dy, minY(), maxY())
        step.stop()
        stepDistance = flickable.contentY - to
        stepDone = 0
        stepProgress = 0
        step.start()
    }

    // The reading keys of a page (Keys.onPressed: event => scroller.key(event)): Space and
    // PageDown go one view down, keeping 64 px of the last view for the eye to follow, Shift+Space
    // and PageUp one view up; Up and Down one wheel notch; Home and End to the start and the end.
    // A key the view cannot use (a modifier, or nothing left to scroll that way) is not accepted.
    function key(event) {
        const shift = event.modifiers === Qt.ShiftModifier
        if (event.modifiers !== Qt.NoModifier && !(shift && event.key === Qt.Key_Space)) return
        const page = Math.max(notch(), flickable.height - 64)
        const rest = step.running ? stepDistance * (1 - stepDone) : 0
        const y = flickable.contentY - rest
        let dy = 0
        switch (event.key) {
        case Qt.Key_Space: dy = shift ? page : -page; break
        case Qt.Key_PageDown: dy = -page; break
        case Qt.Key_PageUp: dy = page; break
        case Qt.Key_Down: dy = -notch(); break
        case Qt.Key_Up: dy = notch(); break
        case Qt.Key_Home: dy = y - minY(); break
        case Qt.Key_End: dy = y - maxY(); break
        default: return
        }
        if ((dy > 0 && y <= minY()) || (dy < 0 && y >= maxY())) return
        event.accepted = true
        used()
        scrollBy(dy)
    }

    function startGlide() {
        // Cocoa sends ScrollEnd after the system's momentum. A second glide would move the
        // view past the final position and keep it moving when the fingers touch down again.
        if (Qt.platform.os === "osx") {
            samples = []
            carried = null
            return
        }
        const now = Date.now()
        const recentSamples = samples.filter(s => now - s.t <= sampleWindow)
        const before = carried
        samples = []
        carried = null
        if (recentSamples.length < 2 || Theme.motionScale === 0) return
        const span = Math.max(16, now - recentSamples[0].t) / 1000
        let v = recentSamples.reduce((sum, s) => sum + s.dy, 0) / span
        if (Math.abs(v) < minVelocity) return
        if (before) {
            // GTK: the stopped glide's speed now, added in part when this swipe goes the same
            // way at least a third as fast, and up to 6 times over.
            const last = before.velocity * Math.exp(-friction * (now - before.time) / 1000)
            if (Math.abs(last) >= minVelocity && (v >= 0) === (last >= 0) && Math.abs(v) >= Math.abs(last) * 0.33)
                v += last * Math.min((v - last * 0.33) / (last - last * 0.33), 6)
        }
        glide.velocity = v
        glide.start()
    }

    // A wheel step: `stepDistance` eased out (a later notch adds to it). It moves the view by
    // each frame's part, not to a place: content that grows above the view in the meantime
    // (ReaderPane keeps its place) is not undone.
    property real stepDistance: 0
    property real stepProgress: 0
    property real stepDone: 0
    onStepProgressChanged: {
        const part = (stepProgress - stepDone) * stepDistance
        stepDone = stepProgress
        if (part !== 0) moveBy(part)
    }
    NumberAnimation {
        id: step
        target: root
        property: "stepProgress"
        to: 1
        duration: Theme.duration.fast * Theme.motionScale
        easing.type: Easing.OutCubic
        onStopped: recent.restart()
    }

    // Back to the start (a click on the mailbox already open). It starts at most one view height
    // away, so a long way up is as quick as a short one, and the rows on the way are not all made.
    // Each frame aims at the start again: a ListView corrects its origin as rows above are made.
    function scrollToStart() {
        halt()
        const away = flickable.contentY - minY()
        if (away <= 0) return
        if (Theme.motionScale === 0) {
            flickable.contentY = minY()
            return
        }
        if (away > flickable.height) flickable.contentY = minY() + flickable.height
        homeFrom = flickable.contentY
        homeProgress = 0
        home.start()
    }
    property real homeFrom: 0
    property real homeProgress: 0
    onHomeProgressChanged: if (home.running) flickable.contentY = homeFrom + (minY() - homeFrom) * homeProgress
    NumberAnimation {
        id: home
        target: root
        property: "homeProgress"
        to: 1
        duration: Theme.duration.slow * Theme.motionScale
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.enter
        onStopped: recent.restart()
    }

    // The glide after a touchpad lift: v(t) = v0 · e^(−friction · t), on the GUI thread's frame
    // clock, so it advances once per display refresh.
    FrameAnimation {
        id: glide
        property real velocity: 0
        onTriggered: {
            velocity *= Math.exp(-root.friction * frameTime)
            const before = root.flickable.contentY
            root.moveBy(velocity * frameTime)
            if (Math.abs(velocity) < root.minVelocity) {
                stop()
            } else if (root.flickable.contentY === before) {
                stop()
                // An elastic view bounces where the glide runs into its end, as AppKit's.
                if (root.overscroll && root.elastic && root.stretch === 0) root.rebound(velocity)
            }
        }
    }

    // The view moved in the last moment: scroll bars stay shown a little after it stops.
    Timer {
        id: recent
        interval: 700
    }

    // A press on the view stops a glide and ends a stretch. A PointHandler only watches (a
    // passive grab), so the press still reaches the row or button under it.
    PointHandler {
        acceptedButtons: Qt.AllButtons
        onActiveChanged: {
            if (!active) return
            if (!(point.pressedButtons & Qt.RightButton)) root.used()
            root.stop()
            root.springBack()
        }
    }
}
