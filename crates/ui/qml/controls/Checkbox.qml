import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// A 14 px check box for multi-select: Checkbox { text: qsTr("Select thread"); checked: row.selected }
// `text` is the accessible name; the box draws no label. Space toggles it. On is mono primary, never accent.
//
// `mixed`: a select-all box when only some of its boxes are on (the on fill with a dash).
// `locked`: off until its base box is on; it never toggles, keeps its place in the keyboard path,
// and its tooltip gives `reason`. A box whose state the app keeps sets `checkable: false` and
// answers `clicked`.
// `animated`: a change of state draws in (the fill over duration-fast, the check or dash in with a
// scale over duration-base) and out (duration-fast), `delay` ms after the change, so a row or a
// column of boxes can change in turn.
T.CheckBox {
    id: control

    // Draws a state without input, for the gallery and the state matrix: hover | active | focus.
    property string forceState: ""
    property bool mixed: false
    property bool locked: false
    property string reason: ""
    property bool animated: false
    property int delay: 0

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-check: a 1.5px border around the check.
    padding: 1.5
    indicator: null
    hoverEnabled: true
    checkable: !locked
    Accessible.role: Accessible.CheckBox
    Accessible.name: text
    Accessible.checkStateMixed: mixed
    Accessible.description: locked ? reason : ""

    readonly property bool showHover: enabled && (hovered || forceState === "hover")
    readonly property bool showActive: enabled && !locked && (down || forceState === "active")
    // The look: on, mixed, or off (locked or not).
    readonly property bool shownOn: (checked || mixed) && !locked
    // Form control states (system README): hover and pressed move the box one step toward fg,
    // disabled never uses opacity. On, the border is the fill.
    readonly property color fill: !shownOn ? (locked ? Theme.controlLockedFill : "transparent")
        : !enabled ? Theme.fgDisabled
        : showHover || showActive ? Theme.primaryHover : Theme.primary
    readonly property color borderColor: shownOn ? fill
        : !enabled ? Theme.lineStrong
        : showHover || showActive ? Theme.controlHover
        : locked ? Theme.controlLocked : Theme.controlOff
    // Chrome rounds a border down to whole device pixels: the 1.5px border draws 1 px at scale 1 and
    // 3 px at scale 2. The check keeps its 1.5px inset either way.
    readonly property real borderWidth: Math.floor(padding * Screen.devicePixelRatio) / Screen.devicePixelRatio

    // The kit press of a click that changes the box (scale 0.88 and back over 80 ms).
    onClicked: if (animated && !locked) press.restart()
    SequentialAnimation {
        id: press
        NumberAnimation { target: control.background; property: "scale"; to: 0.88; duration: 40 * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
        NumberAnimation { target: control.background; property: "scale"; to: 1; duration: 40 * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
    }

    // A mark that comes in with a scale and goes out with a fade, `delay` after its change.
    component Mark: Item {
        id: mark
        property bool on: false
        opacity: on ? 1 : 0
        scale: on || !control.animated ? 1 : 0.6
        Behavior on opacity {
            enabled: control.animated
            SequentialAnimation {
                PauseAnimation { duration: control.delay * Theme.motionScale }
                NumberAnimation {
                    duration: Theme.fade(mark.on ? Theme.duration.base : Theme.duration.fast)
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: mark.on ? Theme.easing.enter : Theme.easing.exit
                }
            }
        }
        Behavior on scale {
            enabled: control.animated && mark.on
            SequentialAnimation {
                PauseAnimation { duration: control.delay * Theme.motionScale }
                NumberAnimation {
                    duration: Theme.duration.base * Theme.motionScale
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.easing.enter
                }
            }
        }
    }

    contentItem: Item {
        implicitWidth: 11
        implicitHeight: 11
        Mark {
            anchors.fill: parent
            on: control.checked && !control.mixed && !control.locked
            Icon {
                anchors.centerIn: parent
                name: "check"
                size: 11
                stroke: 3
                color: Theme.fgOnPrimary
            }
        }
        // The mixed dash: 7 × 2.
        Mark {
            anchors.fill: parent
            on: control.mixed && !control.locked
            Rectangle {
                anchors.centerIn: parent
                width: 7
                height: 2
                radius: 1
                color: Theme.fgOnPrimary
            }
        }
    }

    // .hb-check: 14 × 14, radius-xs.
    background: Rectangle {
        implicitWidth: 14
        implicitHeight: 14
        radius: Theme.radiusXs
        // `animated`: the fill follows the state after `delay`; hover and press stay instant.
        property color shownFill: control.fill
        Behavior on shownFill {
            enabled: control.animated
            SequentialAnimation {
                PauseAnimation { duration: (control.showHover || control.showActive ? 0 : control.delay) * Theme.motionScale }
                ColorAnimation {
                    duration: control.showHover || control.showActive ? 0 : Theme.duration.fast * Theme.motionScale
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: control.shownOn ? Theme.easing.standard : Theme.easing.exit
                }
            }
        }
        property color shownBorder: control.borderColor
        Behavior on shownBorder {
            enabled: control.animated
            SequentialAnimation {
                PauseAnimation { duration: (control.showHover || control.showActive ? 0 : control.delay) * Theme.motionScale }
                ColorAnimation {
                    duration: control.showHover || control.showActive ? 0 : Theme.duration.fast * Theme.motionScale
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: control.shownOn ? Theme.easing.standard : Theme.easing.exit
                }
            }
        }
        color: control.animated ? shownFill : control.fill
        border.width: control.borderWidth
        border.color: control.animated ? shownBorder : control.borderColor
        StateFade on color { instant: () => control.animated || control.showHover || control.showActive }
        StateFade on border.color { instant: () => control.animated || control.showHover || control.showActive }

        FocusRing {
            visible: control.visualFocus || control.forceState === "focus"
            radius: Theme.radiusXs
        }
    }

    // A locked box says why on hover and keyboard focus. Made on first use, then kept.
    // `forceState: "focus"`: a cell of a table that keeps the keyboard itself.
    readonly property bool tooltipWanted: locked && reason !== "" && (hovered || visualFocus || forceState === "hover" || forceState === "focus")
    property bool tooltipMade: false
    onTooltipWantedChanged: if (tooltipWanted) tooltipMade = true
    Loader {
        active: control.tooltipMade
        sourceComponent: Tooltip {
            parent: control
            visible: control.tooltipWanted
            text: control.reason
        }
    }
}
