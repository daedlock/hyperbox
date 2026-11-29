import QtQuick
import Hyperbox.Ui

// The dimmer behind a modal overlay (.hb-scrim): T.Overlay.modal: Scrim {}
// The popup sets its opacity to 1 when it opens and to 0 when it closes; it fades in over
// duration-base (ease-standard) and out over duration-exit (ease-exit). At motion scale 0 both
// take duration-exit.
Rectangle {
    color: Theme.scrim

    Behavior on opacity {
        id: fade
        OpacityAnimator {
            duration: Theme.fade(fade.targetValue > 0 ? Theme.duration.base : Theme.duration.exit)
            easing.type: Easing.BezierSpline
            easing.bezierCurve: fade.targetValue > 0 ? Theme.easing.standard : Theme.easing.exit
        }
    }
}
