import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// A label whose text cross-fades when it changes: the old text fades out over duration-exit and the
// new fades in over duration-base, in place (calendar.md M1, M2, M5). Nothing moves, and the layout
// takes the new width once, at the start.
Item {
    id: root

    property string text
    property QtObject style: Theme.text.body
    property color color: Theme.fg
    property int elide: Text.ElideNone
    property int fontWeight: style?.font.weight ?? Font.Normal

    implicitWidth: label.implicitWidth
    implicitHeight: label.implicitHeight
    Layout.preferredWidth: elide === Text.ElideNone ? implicitWidth : Math.ceil(implicitWidth)

    onTextChanged: {
        if (label.text === text) return
        ghost.text = label.text
        label.text = text
        fadeOut.restart()
        fadeIn.restart()
    }
    Component.onCompleted: label.text = text

    Label {
        id: ghost
        opacity: 0
        style: root.style
        font.weight: root.fontWeight
        color: root.color
    }
    Label {
        id: label
        width: root.width
        style: root.style
        font.weight: root.fontWeight
        color: root.color
        elide: root.elide
    }
    OpacityAnimator {
        id: fadeOut
        target: ghost
        from: 1; to: 0
        duration: Theme.fade(Theme.duration.exit)
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.exit
    }
    OpacityAnimator {
        id: fadeIn
        target: label
        from: 0; to: 1
        duration: Theme.fade(Theme.duration.base)
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.standard
    }
}
