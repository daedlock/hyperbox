import QtQuick
import Hyperbox.Ui

// A page or a step that comes in place rises a few pixels and fades in (.bk-enter in the Booking
// app artboards: 6 px, duration-slow, ease-enter). With reduced motion it only fades, over
// duration-exit. It moves a Translate, not `y`, so it works on an item that a layout or anchors
// place; the target sets `transform: rise.shift`.
//     ColumnLayout { id: page; transform: rise.shift; EnterRise { id: rise; target: page; running: true } }
//     rise.restart()   // a new step in the same place
ParallelAnimation {
    id: root

    required property Item target
    property real distance: 6
    property int duration: Theme.duration.slow
    readonly property Translate shift: Translate {}
    readonly property int time: Math.max(Theme.duration.exit, duration * Theme.motionScale)

    OpacityAnimator {
        target: root.target
        from: 0
        to: 1
        duration: root.time
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.motionScale > 0 ? Theme.easing.enter : Theme.easing.standard
    }
    // A Translate is not an Item, so no render-thread animator can move it.
    NumberAnimation {
        target: root.shift
        property: "y"
        from: root.distance * Theme.motionScale
        to: 0
        duration: root.time
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.enter
    }
}
