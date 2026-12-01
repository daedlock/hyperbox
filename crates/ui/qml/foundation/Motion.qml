pragma Singleton
import QtQuick

// Where a render-thread animation (an Animator) is now. Its value on the screen is not readable on
// the GUI thread while it runs, and it is written back only after the next frame, so a motion that
// retargets (docs/adr/0012: "interruption retargets from the value on screen") computes it:
//     const x = Motion.value(from, to, Theme.easing.enter, startedAt, duration)
QtObject {
    // The Easing.BezierSpline curve [x1, y1, x2, y2, 1, 1] at time t (0..1).
    function ease(curve, t) {
        if (t <= 0) return 0
        if (t >= 1) return 1
        const [x1, y1, x2, y2] = curve
        const at = (a, b, s) => 3 * a * s * (1 - s) * (1 - s) + 3 * b * s * s * (1 - s) + s * s * s
        // x(s) is monotonic: bisect for the s where x(s) = t.
        let lo = 0, hi = 1, s = t
        for (let i = 0; i < 24; ++i) {
            s = (lo + hi) / 2
            if (at(x1, x2, s) < t) lo = s
            else hi = s
        }
        return at(y1, y2, s)
    }
    // The value now of a motion from `from` to `to` that started at `startedAt` (Date.now()).
    function value(from, to, curve, startedAt, duration) {
        if (duration <= 0) return to
        return from + (to - from) * ease(curve, (Date.now() - startedAt) / duration)
    }
    // A handover on a motion's progress t (0..1): what goes out is gone at `at`, what comes in
    // starts there, so two parts in one place never show together.
    //     snippet.opacity: Motion.outgoing(openness, 0.35); recipients.opacity: Motion.incoming(openness, 0.35)
    function outgoing(t, at) { return Math.max(0, 1 - t / at) }
    function incoming(t, at) { return Math.max(0, (t - at) / (1 - at)) }
}
