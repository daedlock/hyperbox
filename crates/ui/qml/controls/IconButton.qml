import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// An icon-only button. `text` is required: it is the accessible name and the tooltip.
// IconButton { icon.name: "archive"; text: qsTr("Archive"); kbd: "E" }
T.Button {
    id: control

    // sm (26 px, toolbars) | md (32 px)
    property string size: "md"
    property string kbd
    // The tooltip's text in place of `text`: why the button is disabled. A disabled button shows it.
    property string tooltip
    // Shows the tooltip at once, with no pointer or focus.
    property bool tooltipShown: false
    // The tooltip opens above the control, for a bar at the window's bottom (ActionBar).
    property bool tooltipAbove: false
    // A toggled-on state, such as Star on a starred thread.
    property bool active: false
    // Draws a state without input, for the gallery and the state matrix: hover | active | focus.
    property string forceState: ""
    // On a card (message card, reply bar): hover and pressed use the card fills, as in CSS.
    property bool onCard: false
    // In the sidebar or the rail: hover, pressed and on use the navigation colors (islands chrome).
    property bool onNav: false
    // On an inverted card (a call-to-action toast): fg-on-primary, the pressed primary fill under the pointer.
    property bool onInverse: false
    // False when the part around it draws the focus ring (a collapsed MessageCard rings the card).
    property bool ownFocusRing: true
    readonly property color hoverFill: onInverse ? Theme.primaryActive : onCard ? Theme.surfaceCardHover : onNav ? Theme.navHover : Theme.surfaceHover
    readonly property color pressedFill: onInverse ? Theme.primaryActive : onCard ? Theme.surfaceCardPressed : onNav ? Theme.navPressed : Theme.surfacePressed

    readonly property bool showHover: hovered || forceState === "hover"
    readonly property bool showActive: down || forceState === "active"

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    padding: 0
    hoverEnabled: true
    display: T.AbstractButton.IconOnly
    readonly property int iconSize: size === "sm" ? 14 : 16
    icon.width: iconSize
    icon.height: iconSize
    // Set here so the contract holds and is testable; Qt fills these only while a screen reader runs.
    Accessible.role: Accessible.Button
    Accessible.name: text
    Accessible.description: KeyLabel.text(kbd)

    Component.onCompleted: if (text === "") console.warn("IconButton: set text, it is the accessible name and the tooltip")

    // The icon color, as CSS: fg on hover and when toggled on; pressing changes only the fill.
    readonly property color foreground: !enabled ? Theme.fgDisabled : onInverse ? Theme.fgOnPrimary : showHover || active ? Theme.fg : Theme.fgMuted

    contentItem: Item {
        Icon {
            anchors.centerIn: parent
            name: control.icon.name
            size: control.iconSize
            color: control.foreground
        }
    }

    background: Rectangle {
        implicitWidth: control.size === "sm" ? Theme.controlSm : Theme.controlMd
        implicitHeight: implicitWidth
        radius: control.size === "sm" ? Theme.radiusSm : Theme.radiusMd
        color: !control.enabled ? "transparent" : control.showActive ? control.pressedFill : control.showHover ? control.hoverFill
             : control.active ? (control.onNav ? Theme.navSelected : Theme.surfaceSelected) : "transparent"
        StateFade on color { instant: () => control.showHover || control.showActive }

        FocusRing {
            visible: (control.visualFocus && control.ownFocusRing) || control.forceState === "focus"
            radius: parent.radius
        }
    }

    // A disabled button gets no hover of its own: its parent's pointer, inside this button. A
    // hidden button has none: the parent's pointer stays where the button was (a fold's Show all).
    HoverHandler {
        id: parentHover
        parent: control.parent
        // `visible` last: most buttons are enabled, so the binding never reads it, and a page that
        // hides does not run it on every button.
        enabled: !control.enabled && control.tooltip !== "" && control.visible
    }
    readonly property bool pointerOver: hovered
        || (parentHover.hovered && control.visible && control.contains(control.mapFromItem(control.parent, parentHover.point.position)))

    // Focus that the app moved here (a fold hands its place to the row under it): the ring, and
    // no tooltip until the focus leaves.
    property bool quietFocus: false
    onActiveFocusChanged: if (!activeFocus) quietFocus = false

    // The tooltip is made on the first hover or focus and then kept, so it can fade out: a view
    // makes many buttons at once (a thread's cards), and a popup each cost the reader 0.2 ms.
    readonly property bool tooltipWanted: tooltipShown || pointerOver || (visualFocus && !quietFocus)
    property bool tooltipMade: false
    onTooltipWantedChanged: if (tooltipWanted) tooltipMade = true
    Loader {
        active: control.tooltipMade || control.tooltipWanted
        sourceComponent: Tooltip {
            parent: control
            // Before `visible`: a tooltip shown from outside (tooltipShown) opens with no delay.
            delay: control.tooltipShown || TooltipState.open > 0 ? 0 : Theme.timing.delayTooltip
            visible: control.tooltipWanted
            text: control.tooltip !== "" ? control.tooltip : control.text
            kbd: control.enabled ? control.kbd : ""
            y: control.tooltipAbove ? -height - Theme.space2 : control.height + Theme.space2
        }
    }
}
