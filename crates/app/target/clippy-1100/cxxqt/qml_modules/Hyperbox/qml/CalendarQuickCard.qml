import QtQuick
import QtQuick.Controls as Controls
import Hyperbox.Ui

CalendarPopover {
    id: card
    readonly property int formInset: 20
    readonly property int verticalInset: 14
    required property real bodyHeight
    property bool blockDismissal: false
    // Workspace footer presses reach navigation before it stores the editor.
    property bool retainOnOutside: false
    focus: true
    modal: false
    padding: 0
    width: Math.min(364, (parent?.width ?? 380) - 16)
    height: Math.min(bodyHeight + 2 * verticalInset, (parent?.height ?? 600) - 16)
    closePolicy: blockDismissal ? Controls.Popup.NoAutoClose : Controls.Popup.CloseOnEscape | (retainOnOutside ? 0 : Controls.Popup.CloseOnPressOutside)
    // M10, M13: the card comes 4 px from its block and fades in; it fades out.
    enter: Transition {
        ParallelAnimation {
            OpacityAnimator { from: 0; to: 1; duration: Theme.fade(Theme.duration.base); easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
            XAnimator { target: card.contentItem; from: card.leftOfAnchor ? 4 : -4; to: 0; duration: Theme.duration.base * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
        }
    }
    exit: Transition {
        OpacityAnimator { from: 1; to: 0; duration: Theme.fade(Theme.duration.exit); easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit }
    }
    background: Surface { radius: Theme.radiusXl; level: Theme.shadow.popover; color: Theme.surfaceRaised }

}
