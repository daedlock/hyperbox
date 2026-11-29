import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// An on/off setting that applies at once: Switch { text: qsTr("Quiet mode"); checked: settings.quiet }
// The label names the feature, not the action. On is a mono primary track, never accent.
// Space toggles it; the text is always the accessible name, also when hideLabel hides it.
T.Switch {
    id: control

    // A setting row that names the feature beside the switch hides the switch's own label.
    property bool hideLabel: false
    // Draws a state without input, for the gallery and the state matrix: hover | active | focus.
    property string forceState: ""

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    padding: 0
    // .hb-switch-field: gap 10px between the track and the label.
    spacing: 10
    indicator: null
    hoverEnabled: true
    Accessible.role: Accessible.Switch
    Accessible.name: text

    readonly property bool showHover: enabled && (hovered || forceState === "hover")
    readonly property bool showActive: enabled && (down || forceState === "active")
    // Form control states (system README): hover moves the track one step toward fg, pressed keeps
    // the hover track, disabled never uses opacity.
    readonly property color trackColor: !enabled ? (checked ? Theme.fgDisabled : Theme.lineStrong)
        : showHover || showActive ? (checked ? Theme.primaryHover : Theme.controlHover)
        : checked ? Theme.primary : Theme.controlOff

    // A Row: the control's width comes from this sequence (see Button).
    contentItem: Row {
        spacing: control.spacing

        // .hb-switch: 32 × 18, padding 2px, a 14 px knob that moves 14px when on.
        Rectangle {
            id: track
            objectName: "track"
            readonly property int travel: 14
            anchors.verticalCenter: parent.verticalCenter
            width: 32
            height: 18
            radius: height / 2
            color: control.trackColor
            StateFade on color { instant: () => control.showHover || control.showActive }

            // Pressed, the knob stretches 14 → 18 px toward its travel: on, it moves 4 px less, so
            // its travel edge stays. Width and move share one duration and easing.
            Rectangle {
                id: knob
                objectName: "knob"
                readonly property int stretch: control.showActive ? 4 : 0
                anchors.verticalCenter: parent.verticalCenter
                anchors.left: parent.left
                anchors.leftMargin: 2
                width: 14 + stretch
                height: 14
                radius: height / 2
                color: Theme.canvas
                Behavior on width {
                    NumberAnimation { duration: Theme.duration.base * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
                }
                transform: Translate {
                    x: control.checked ? track.travel - knob.stretch : 0
                    Behavior on x {
                        NumberAnimation { duration: Theme.duration.base * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
                    }
                }
            }

            FocusRing {
                visible: control.visualFocus || control.forceState === "focus"
                radius: track.radius
            }
        }

        Label {
            visible: !control.hideLabel && control.text !== ""
            anchors.verticalCenter: parent.verticalCenter
            style: Theme.text.control
            color: control.enabled ? Theme.fg : Theme.fgDisabled
            text: control.text
        }
    }
}
