pragma Singleton
import QtQuick

// How a gesture commits, settles and resists, from the theme's gesture, duration and easing tokens.
// A gesture follows the fingers 1:1. On release it settles from the value on screen with ease-enter,
// starting at the speed of the fingers, so the hand-over from finger to animation has no jump in
// speed (docs/adr/0012: interruption retargets from the value on screen).
QtObject {
    // The settle time in ms over `distance` px for a release at `speed` px/s: the time in which
    // ease-enter starts at that speed, kept between duration.fast and duration.settle, times motionScale.
    function settleDuration(distance, speed) {
        if (Theme.motionScale === 0) return 0
        const shortest = Theme.duration.fast, longest = Theme.duration.settle
        const v = Math.abs(speed)
        // A cubic Bézier from (0,0) starts with slope y1 / x1.
        const curve = Theme.easing.enter
        const matched = v > 0 ? Math.abs(distance) * (curve[1] / curve[0]) / v * 1000 : longest
        return Math.max(shortest, Math.min(longest, matched)) * Theme.motionScale
    }

    // Whether a release commits. `progress` is 0..1 toward the commit; `speed` is in px/s, positive
    // toward the commit. A flick decides by its direction; a slow release by how far it went.
    function commits(progress, speed) {
        if (Math.abs(speed) >= Theme.gesture.flick) return speed > 0
        return progress >= Theme.gesture.commit
    }

    // The on-screen offset for a finger offset `overshoot` past an end, in a dimension of `size` px:
    // it grows ever slower and never reaches `size`.
    function rubberBand(overshoot, size) {
        if (size <= 0 || overshoot === 0) return 0
        const x = Math.abs(overshoot)
        return Math.sign(overshoot) * (1 - 1 / (x * Theme.gesture.rubberBand / size + 1)) * size
    }

    // The finger offset that rubberBand() turns into `offset` on screen: a new touch catches a
    // stretch that springs back from where it is.
    function rubberBandFrom(offset, size) {
        if (size <= 0 || offset === 0) return 0
        const o = Math.min(Math.abs(offset), size * 0.999)
        return Math.sign(offset) * (1 / (1 - o / size) - 1) * size / Theme.gesture.rubberBand
    }

    // Zoom steps for a pinch scale: 1 = one step in (month → week), −1 = one step out.
    function zoomSteps(scale) {
        return scale > 0 ? Math.log(scale) / Math.log(Theme.gesture.zoomStep) : 0
    }

    // The scrim opacity on the page under a stack page at `progress` 0..1 of a swipe back.
    function dim(progress) {
        return Theme.gesture.dim * (1 - Math.max(0, Math.min(1, progress)))
    }
}
