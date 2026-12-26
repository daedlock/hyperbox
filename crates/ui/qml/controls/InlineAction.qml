import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// A text that acts as a button inside a card line, such as the sender's name or the recipient
// line of a message. A 4 px pad and a card hover fill show it is clickable.
T.AbstractButton {
    id: control

    property QtObject style: Theme.text.row
    property int weight: style.font.weight
    property color restColor: Theme.fg
    property color hoverColor: Theme.fg
    // A quieter text after it, such as the address after a name.
    property string note
    property color restFill: "transparent"
    property color hoverFill: Theme.surfaceCardHover
    property color pressedFill: Theme.surfaceCardPressed
    property real radius: Theme.radiusXs
    // The line is too narrow for the text or the note.
    readonly property bool cut: label.truncated || noteLabel.truncated
    // An icon before the text, such as the mark of an alias, and what the text stands for.
    property string leadingIcon: ""
    property string tooltip
    // An icon after the text, such as the chevron that opens the message details.
    property string trailingIcon: ""
    property bool trailingIconFlipped: false
    // Draws a state without input, for the gallery and the state matrix: hover | active.
    property string forceState: ""

    readonly property bool showHover: hovered || forceState === "hover"
    readonly property bool showActive: down || forceState === "active"

    // .hb-msg__name: padding 0 4px, margin 0 -4px. The parent layout applies the -4 px margin
    // (Layout.leftMargin), so the text lines up with its neighbors.
    leftPadding: 4
    rightPadding: 4
    topPadding: 0
    bottomPadding: 0
    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    hoverEnabled: true
    Accessible.role: Accessible.Button
    Accessible.name: text

    contentItem: RowLayout {
        spacing: 4
        Icon {
            visible: control.leadingIcon !== ""
            name: control.leadingIcon
            size: 14
            color: Theme.fgSubtle
        }
        Label {
            id: label
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            style: control.style
            font.weight: control.weight
            color: control.showHover || control.showActive ? control.hoverColor : control.restColor
            elide: Text.ElideRight
            text: control.text
        }
        Label {
            id: noteLabel
            visible: control.note !== ""
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            style: control.style
            color: Theme.fgMuted
            elide: Text.ElideRight
            text: control.note
        }
        Icon {
            visible: control.trailingIcon !== ""
            name: control.trailingIcon
            rotation: control.trailingIconFlipped ? 180 : 0
            size: 12
            color: label.color
        }
    }

    background: Rectangle {
        radius: control.radius
        color: control.showActive ? control.pressedFill : control.showHover ? control.hoverFill : control.restFill
        FocusRing {
            visible: control.visualFocus
            radius: control.radius
        }
    }

    // A press opens something under the text: the tooltip goes, until the pointer or the keyboard
    // comes back.
    property bool pressedOnce: false
    onPressed: pressedOnce = true
    onHoveredChanged: if (!hovered) pressedOnce = false
    onActiveFocusChanged: if (!activeFocus) pressedOnce = false

    Tooltip {
        visible: control.tooltip !== "" && !control.pressedOnce && (control.hovered || control.visualFocus)
        text: control.tooltip
    }
}
