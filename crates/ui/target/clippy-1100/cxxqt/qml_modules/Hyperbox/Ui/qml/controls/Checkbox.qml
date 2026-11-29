import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// A 14 px check box for multi-select: Checkbox { text: qsTr("Select thread"); checked: row.selected }
// `text` is the accessible name; the box draws no label. Space toggles it. On is mono primary, never accent.
T.CheckBox {
    id: control

    // Draws a state without input, for the gallery and the state matrix: hover | active | focus.
    property string forceState: ""

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-check: a 1.5px border around the check.
    padding: 1.5
    indicator: null
    hoverEnabled: true
    Accessible.role: Accessible.CheckBox
    Accessible.name: text

    readonly property bool showHover: enabled && (hovered || forceState === "hover")
    readonly property bool showActive: enabled && (down || forceState === "active")
    // Form control states (system README): hover and pressed move the box one step toward fg,
    // disabled never uses opacity. On, the border is the fill.
    readonly property color fill: !checked ? "transparent"
        : !enabled ? Theme.fgDisabled
        : showHover || showActive ? Theme.primaryHover : Theme.primary
    readonly property color borderColor: checked ? fill
        : !enabled ? Theme.lineStrong
        : showHover || showActive ? Theme.controlHover : Theme.controlOff
    // Chrome rounds a border down to whole device pixels: the 1.5px border draws 1 px at scale 1 and
    // 3 px at scale 2. The check keeps its 1.5px inset either way.
    readonly property real borderWidth: Math.floor(padding * Screen.devicePixelRatio) / Screen.devicePixelRatio

    contentItem: Icon {
        name: "check"
        size: 11
        stroke: 3
        color: Theme.fgOnPrimary
        visible: control.checked
    }

    // .hb-check: 14 × 14, radius-xs.
    background: Rectangle {
        implicitWidth: 14
        implicitHeight: 14
        radius: Theme.radiusXs
        color: control.fill
        border.width: control.borderWidth
        border.color: control.borderColor
        StateFade on color { instant: () => control.showHover || control.showActive }
        StateFade on border.color { instant: () => control.showHover || control.showActive }

        FocusRing {
            visible: control.visualFocus || control.forceState === "focus"
            radius: Theme.radiusXs
        }
    }
}
