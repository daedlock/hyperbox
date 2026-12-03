import QtQuick
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. GestureMotion's commit, settle, rubber band and zoom rules read the
// theme's gesture, duration and easing tokens.
Item {
    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function near(a, b) { return Math.abs(a - b) < 0.01 }

    Component.onCompleted: {
        const scale = Theme.motionScale
        Theme.motionScale = 1
        const fast = Theme.duration.fast, pop = Theme.duration.settle

        check(GestureMotion.settleDuration(200, 0) === pop, "a release at rest settles over duration.settle")
        check(GestureMotion.settleDuration(200, 50) === pop, "a slow release settles over duration.settle")
        // ease-enter starts at 1 / 0.16 = 6.25 distances per duration: 200 px at 10000 px/s is 125 ms.
        check(near(GestureMotion.settleDuration(200, -10000), 125), "a flick settles at the finger speed: "
              + GestureMotion.settleDuration(200, -10000))
        check(GestureMotion.settleDuration(10, 100000) === fast, "a very fast flick settles over duration.fast")
        Theme.motionScale = 0.5
        check(GestureMotion.settleDuration(200, 0) === pop / 2, "the settle follows motionScale")
        Theme.motionScale = 0
        check(GestureMotion.settleDuration(200, 0) === 0, "reduced motion: no settle movement")
        Theme.motionScale = scale

        check(GestureMotion.commits(0.5, 0), "past gesture.commit a slow release commits")
        check(!GestureMotion.commits(0.3, 0), "short of gesture.commit a slow release cancels")
        check(GestureMotion.commits(0.1, Theme.gesture.flick), "a flick toward the commit commits")
        check(!GestureMotion.commits(0.9, -Theme.gesture.flick), "a flick back cancels")

        check(GestureMotion.rubberBand(0, 100) === 0, "no overshoot, no offset")
        check(near(GestureMotion.rubberBand(100, 100), 35.48), "rubber band at one size: "
              + GestureMotion.rubberBand(100, 100))
        check(GestureMotion.rubberBand(1e6, 100) < 100, "the rubber band never reaches the size")
        check(GestureMotion.rubberBand(-50, 100) === -GestureMotion.rubberBand(50, 100), "the rubber band keeps the sign")
        check(GestureMotion.rubberBand(50, 100) < GestureMotion.rubberBand(60, 100), "more overshoot, more offset")
        check(near(GestureMotion.rubberBandFrom(GestureMotion.rubberBand(70, 100), 100), 70)
              && near(GestureMotion.rubberBandFrom(GestureMotion.rubberBand(-40, 100), 100), -40),
              "rubberBandFrom undoes rubberBand")

        check(near(GestureMotion.zoomSteps(Theme.gesture.zoomStep), 1), "one zoom step in")
        check(near(GestureMotion.zoomSteps(1 / Theme.gesture.zoomStep), -1), "one zoom step out")
        check(GestureMotion.zoomSteps(1) === 0, "no pinch, no step")

        check(GestureMotion.dim(0) === Theme.gesture.dim && GestureMotion.dim(1) === 0 && GestureMotion.dim(2) === 0,
              "the dim fades out with the progress")
    }
}
