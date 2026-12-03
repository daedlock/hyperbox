import QtQuick
import Hyperbox.Ui

// The round arrow at a window edge while two fingers swipe through the history (Hyperbox UI,
// BackChevron). The owner moves it with the fingers and says when a release would commit
// (`armed`): it then takes the accent and grows to gesture-threshold-scale. Decorative: the side
// buttons and Alt+Left/Right do the same navigation.
//     BackChevron { forward: false; armed: progress >= Theme.gesture.commit }
Rectangle {
    id: root

    // Forward (the right edge, chevron-right); back is the left edge.
    property bool forward: false
    property bool armed: false

    implicitWidth: Theme.controlMd
    implicitHeight: Theme.controlMd
    radius: width / 2
    color: armed ? Theme.accentSoft : Theme.surfaceRaised
    border.width: armed ? 0 : 1
    border.color: Theme.lineStrong
    scale: armed ? Theme.gesture.thresholdScale : 1

    Behavior on color {
        ColorAnimation { duration: Theme.duration.fast * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
    }
    Behavior on scale {
        ScaleAnimator { duration: Theme.duration.fast * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
    }

    Icon {
        anchors.centerIn: parent
        name: root.forward ? "chevron-right" : "chevron-left"
        color: root.armed ? Theme.accentOnSoft : Theme.fgMuted
        Behavior on color {
            ColorAnimation { duration: Theme.duration.fast * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
        }
    }
}
