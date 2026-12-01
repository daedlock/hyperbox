import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// A slider whose track shows the color range it picks (artboard ThemeEditor: Hue, Strength, Tint,
// Lightness). The kit has no slider; this one part serves every color value of the theme editor.
// `stops` are seven colors from left to right (the caller computes them in OKLCH); the thumb
// shows `thumbColor` inside an fg ring. Focus adds the kit focus ring; a drag scales the thumb.
//     ColorTrack { label: qsTr("Hue"); valueText: Math.round(value) + "°"; from: 0; to: 360
//                  stops: hueStops; thumbColor: accent; onMoved: draft.hue = value }
T.Slider {
    id: control

    property string label
    property string valueText
    property var stops: []
    property color thumbColor: Theme.fg
    property string forceState: ""

    implicitWidth: 280
    implicitHeight: header.implicitHeight + 6 + 16
    padding: 0
    focusPolicy: Qt.StrongFocus
    Accessible.name: label
    Accessible.description: valueText

    RowLayout {
        id: header
        anchors { left: parent.left; right: parent.right; top: parent.top }
        Label { Layout.fillWidth: true; style: Theme.text.caption; color: Theme.fgMuted; text: control.label }
        Label {
            style: Theme.text.labelSm
            font.features: { "tnum": 1 }
            color: Theme.fg
            text: control.valueText
        }
    }

    background: Item {
        x: control.leftPadding
        y: header.implicitHeight + 6 + 3
        width: control.availableWidth
        height: 10
        Rectangle {
            anchors.fill: parent
            radius: height / 2
            border.width: 1
            border.color: Theme.controlOff
            // Seven stops, bound once: a drag changes their colors and makes no objects.
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0; color: control.stops[0] ?? "transparent" }
                GradientStop { position: 1 / 6; color: control.stops[1] ?? "transparent" }
                GradientStop { position: 2 / 6; color: control.stops[2] ?? "transparent" }
                GradientStop { position: 3 / 6; color: control.stops[3] ?? "transparent" }
                GradientStop { position: 4 / 6; color: control.stops[4] ?? "transparent" }
                GradientStop { position: 5 / 6; color: control.stops[5] ?? "transparent" }
                GradientStop { position: 1; color: control.stops[6] ?? "transparent" }
            }
        }
    }

    handle: Rectangle {
        x: control.leftPadding + control.visualPosition * (control.availableWidth - width)
        y: header.implicitHeight + 6
        width: 16
        height: 16
        radius: 8
        color: control.thumbColor
        border.width: 2
        border.color: Theme.fg
        scale: control.pressed || control.forceState === "drag" ? 1.2 : 1
        Behavior on scale { NumberAnimation { duration: 80 * Theme.motionScale; easing.type: Easing.OutCubic } }
        FocusRing { radius: 8; visible: control.visualFocus || control.forceState === "focus" }
    }
}
