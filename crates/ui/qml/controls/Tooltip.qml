import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// The name of a control and its shortcut, shown on hover or keyboard focus after delay-tooltip.
// Controls make their own: Tooltip { text: control.text; kbd: control.kbd; visible: … }
T.ToolTip {
    id: control

    // Space-separated keys, shown as Kbd after the text.
    property string kbd

    // delay-tooltip, or 0 while another tooltip is open (the hand-off). Counted from aboutToShow, so
    // the hand-off also works during the fade-in; released on close and when the control is destroyed
    // (a row or card that goes away with its tooltip open sends no `closed`).
    delay: TooltipState.open > 0 ? 0 : Theme.timing.delayTooltip
    property bool counted: false
    function release() {
        if (counted) {
            counted = false
            TooltipState.open -= 1
        }
    }
    onAboutToShow: if (!counted) {
        counted = true
        TooltipState.open += 1
    }
    onClosed: release()
    // Inline, not release(): when the engine tears the whole scene down, the component's own
    // functions can be gone before its destruction handler runs.
    Component.onDestruction: if (counted) TooltipState.open -= 1
    // 8 px from its anchor: below and centered by default. A control at a window edge (the rail,
    // a pane border) sets x and y to open beside it.
    x: Math.round((parent ? parent.width - width : 0) / 2)
    y: (parent ? parent.height : 0) + Theme.space2
    implicitWidth: implicitContentWidth
    implicitHeight: implicitContentHeight
    padding: 0
    margins: Theme.space2

    // The whole card is the content item, so one animator fades it on the render thread. A Popup is
    // not an Item: an animator in its transition with no Item target animates nothing.
    // The card exists only while the tooltip shows. A popup makes its content item when it is made,
    // not when it opens: every control has a tooltip, and made at start their cards cost about
    // 0.5 ms each.
    contentItem: Loader {
        id: card
        active: control.visible
        sourceComponent: T.Control {
            implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
            implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
            // .hb-tooltip: height 28, padding 0 6px 0 10px, gap 8.
            leftPadding: 10
            rightPadding: 6
            topPadding: 0
            bottomPadding: 0

            // A Row: the tooltip's width comes from this sequence, and a layout would round it up.
            contentItem: Row {
                spacing: 8
                Label {
                    anchors.verticalCenter: parent.verticalCenter
                    style: Theme.text.labelSm
                    text: control.text
                }
                Kbd {
                    visible: control.kbd !== ""
                    anchors.verticalCenter: parent.verticalCenter
                    keys: control.kbd
                    keyColor: Theme.surfaceRaisedHover
                }
            }

            background: Surface {
                // Fills the card, so it follows the card's size however the card is made.
                anchors.fill: parent
                implicitHeight: 28
                level: Theme.shadow.popover
                radius: Theme.radiusMd
                color: Theme.surfaceRaised
            }
        }
    }

    // In: opacity only, no movement, over duration-fast (ease-enter). Out: opacity over
    // duration-exit (ease-exit). At motion scale 0 both still fade, over duration-exit.
    enter: Transition {
        OpacityAnimator {
            target: card
            from: 0
            to: 1
            duration: Theme.fade(Theme.duration.fast)
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.easing.enter
        }
    }
    exit: Transition {
        OpacityAnimator {
            target: card
            from: 1
            to: 0
            duration: Theme.fade(Theme.duration.exit)
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.easing.exit
        }
    }
}
