import QtQuick
import Hyperbox.Ui

// The exit motion of a floating layer: opacity 1 → 0 over duration-exit (ease-exit), at any motion
// scale (.hb-leaving). exit: Transition { PopOut { target: card } }. `target` must be an Item.
OpacityAnimator {
    from: 1
    to: 0
    duration: Theme.fade(Theme.duration.exit)
    easing.type: Easing.BezierSpline
    easing.bezierCurve: Theme.easing.exit
}
