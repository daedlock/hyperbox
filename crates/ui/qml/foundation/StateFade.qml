import QtQuick
import Hyperbox.Ui

// A state color: instant in, eased out over duration-fast (system README, "State colors"):
//     StateFade on color { instant: () => control.showHover || control.showActive }
// `instant` is true while a state that shows its color at once is on (hover, pressed, focus). It
// is a function, so it reads the state when the color changes: Qt sets `targetValue` before it
// starts the animation, and that runs the duration binding again. A duration bound to the state,
// or to a bool property bound to it, can update after the color and race it.
//
// A fade to or from a clear color keeps the other end's hue. Qt mixes each channel on its own,
// and "transparent" is clear black: a light hover faded out through gray, darker than the pressed
// fill, so the color seemed to change twice (owner, light themes).
Behavior {
    id: root

    property var instant: () => false

    // `targetValue` is not used: reading it runs this binding again on each change.
    function durationFor(targetValue) {
        return instant() ? 0 : Theme.duration.fast * Theme.motionScale
    }

    // The color now, and the end of the fade: a clear end takes the hue of the other end.
    function current() {
        return targetProperty.object[targetProperty.name]
    }
    // Before the first change there is no target: both ends are the color now.
    function toFor(target) {
        const from = current()
        if (target === undefined) return from
        return target.a === 0 ? Qt.rgba(from.r, from.g, from.b, 0) : target
    }
    function fromFor(target) {
        const from = current()
        if (target === undefined) return from
        return from.a === 0 ? Qt.rgba(target.r, target.g, target.b, 0) : from
    }

    ColorAnimation {
        duration: root.durationFor(root.targetValue)
        from: root.fromFor(root.targetValue)
        to: root.toFor(root.targetValue)
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.standard
    }
}
