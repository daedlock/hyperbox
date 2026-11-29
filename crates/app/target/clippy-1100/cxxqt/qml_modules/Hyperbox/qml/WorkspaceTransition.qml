import QtQuick
import Hyperbox.Ui

// One reversible amount for painting. Logical visibility and input change at intent time.
// With a `target`, the amount is that item's opacity, faded on the render thread (OpacityAnimator,
// docs/adr/0012): `progress` is then 0.5 while the fade runs and takes its end value when it
// ends, so "still showing" checks (progress > 0, progress < 1) hold through the fade. Without one, `progress` moves on the
// GUI thread for geometry that follows it (the dock and drawer widths).
QtObject {
    id: transition
    property bool shown: false
    property bool animate: true
    property int duration: Theme.duration.base
    property Item target: null
    property real progress: 0
    readonly property bool running: motion.running || fade.running
    readonly property real scale: Theme.motionScale
    property bool ready: false

    function retarget() {
        // A fade runs on the render thread: its value on the screen is computed.
        const from = !target ? progress
            : fade.running ? Motion.value(fade.from, fade.to, fade.easing.bezierCurve, fade.startedAt, fade.duration)
            : target.opacity
        motion.stop()
        fade.stop()
        const end = shown ? 1 : 0
        const distance = Math.abs(end - from)
        if (!animate || !scale || !distance) {
            progress = end
            if (target) target.opacity = end
            return
        }
        const ms = Math.max(1, Math.round(duration * scale * distance))
        if (target) {
            fade.from = from
            fade.to = end
            fade.duration = ms
            fade.startedAt = Date.now()
            progress = 0.5
            target.opacity = from
            fade.start()
            return
        }
        motion.from = progress
        motion.to = end
        motion.duration = ms
        motion.start()
    }
    onShownChanged: if (ready) retarget()
    onAnimateChanged: if (ready && !animate) retarget()
    onScaleChanged: if (ready) retarget()
    Component.onCompleted: {
        progress = shown ? 1 : 0
        if (target) target.opacity = progress
        ready = true
    }

    readonly property NumberAnimation motion: NumberAnimation {
        target: transition
        property: "progress"
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.standard
    }
    readonly property OpacityAnimator fade: OpacityAnimator {
        property real startedAt: 0
        target: transition.target
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.standard
        onFinished: transition.progress = to
    }
}
