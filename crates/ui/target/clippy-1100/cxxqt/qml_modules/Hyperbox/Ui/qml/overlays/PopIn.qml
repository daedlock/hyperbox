import QtQuick
import Hyperbox.Ui

// The enter motion of a floating layer (.hb-pop, .hb-sheet), on the render thread:
//     enter: Transition { PopIn { target: card } }
// Opacity 0 → 1, scale fromScale → 1 and y restY + fromY → restY over `duration` (ease-enter), about
// the target's transformOrigin; restY is where the target rests in the popup (its top padding). At
// motion scale 0 it only fades, over duration-exit (ease-standard).
// `target` must be an Item (the popup's card): an animator with no target gets the Popup, which is
// not an Item, and does nothing.
ParallelAnimation {
    id: root

    required property Item target
    property real fromY: -4
    property real restY: 0
    property real fromScale: 0.98
    property int duration: Theme.duration.base

    OpacityAnimator {
        target: root.target
        from: 0
        to: 1
        duration: Theme.fade(root.duration)
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.motionScale > 0 ? Theme.easing.enter : Theme.easing.standard
    }
    ScaleAnimator {
        target: root.target
        from: root.fromScale
        to: 1
        duration: root.duration * Theme.motionScale
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.enter
    }
    YAnimator {
        target: root.target
        from: root.restY + root.fromY
        to: root.restY
        duration: root.duration * Theme.motionScale
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.enter
    }
}
