import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// Confirms an action that just happened and offers its undo, bottom-center of its parent:
//     Toast { id: toast; message: qsTr("Archived “%1”").arg(subject); action: qsTr("Undo"); kbd: "Z" }
//     toast.show()
// It closes itself after duration-toast-life, or after duration-undo-send with `countdown`, which
// draws a 2 px line that shrinks over that time. Hover or focus pauses the time. The time is never
// scaled by motion: in every motion setting `secondsLeft` changes once a second, for a label such
// as qsTr("Sending in %1s").arg(toast.secondsLeft); at motion scale 0 the line is hidden. Screen
// readers hear `announce` once instead of that label.
// `tone: "error"` is an action that did not happen: the alert icon in danger, up to two lines (then
// cut, the full text in a tooltip), an optional fix ("Try again", never "Undo") and Dismiss. It stays
// for duration-toast-error-life and screen readers hear it at once.
// F6 moves the focus to the action (or Dismiss) and pauses the time; Esc there closes the toast and
// gives the focus back.
// `tone: "inverse"` is a call to action (a new version of Hyperbox): the inverted card, the action
// as the card's one filled button, and Dismiss. It stays until the person acts or dismisses it.
T.Popup {
    id: control

    property string message
    // "" | "error" | "inverse"
    property string tone: ""
    readonly property bool error: tone === "error"
    readonly property bool inverse: tone === "inverse"
    // An icon name from Icons.qml; an error toast always shows "alert".
    property string icon: "check"
    // The undo, which repeats the verb: "Undo", "Undo send". On an error, the fix: "Try again".
    property string action
    // Space-separated keys, shown in the action's tooltip.
    property string kbd
    property bool countdown: false
    // Draws a state without input, for the gallery and tests: hover | focus (both pause the time).
    property string forceState: ""

    // How long a countdown runs, in ms: the undo send time, which Settings can change.
    property int countdownTime: Theme.timing.durationUndoSend
    // How long the toast stays, in ms.
    property int lifetime: error ? Theme.timing.durationToastErrorLife
        : countdown ? countdownTime : Theme.timing.durationToastLife
    // The share of the lifetime left, 1 → 0.
    property real remaining: 1
    readonly property int secondsLeft: Math.ceil(remaining * lifetime / 1000)
    readonly property bool paused: hover.hovered || actionButton.activeFocus || dismissButton.activeFocus || forceState !== ""
    // What screen readers hear for a countdown: one fixed sentence, built from the real lifetime,
    // because the label changes every second. Every countdown other than undo send sets its own.
    property string announce: qsTr("Sending. Undo is available for %1 seconds.").arg(Math.round(lifetime / 1000))

    signal actionClicked()
    // Closed by Dismiss or Esc, with no action.
    signal dismissed()

    // Where the focus was before F6 moved it here; it goes back there when the toast closes.
    property Item returnFocus: null
    function focusIn() {
        returnFocus = card.Window.activeFocusItem
        const target = actionButton.visible ? actionButton : dismissButton
        target.forceActiveFocus(Qt.ShortcutFocusReason)
    }
    function dismiss() {
        dismissed()
        close()
    }

    // Opens the toast, or gives an open one a new lifetime when its content changed.
    function show() {
        if (visible) {
            life.restart()
            speak()
        } else {
            open()
        }
    }
    // Screen readers hear the toast once per show, never on each tick of a countdown label: the
    // name is set here, not bound.
    function speak() {
        card.Accessible.name = countdown ? announce : message
    }

    // F6 is the toast's while it shows a button; the panes' F6 waits (sidebar.md "Keys").
    readonly property bool takesF6: visible && (actionButton.visible || dismissButton.visible)
    Shortcut {
        sequence: "F6"
        enabled: control.takesF6
        onActivated: control.focusIn()
    }

    // .hb-toast sits 24 px above the bottom of the reader, centered (the Screen* previews).
    x: Math.round(((parent ? parent.width : 0) - width) / 2)
    y: (parent ? parent.height : 0) - height - Theme.space6
    implicitWidth: implicitContentWidth
    implicitHeight: implicitContentHeight
    padding: 0
    closePolicy: T.Popup.NoAutoClose
    onAboutToShow: {
        life.restart()
        speak()
    }
    onClosed: {
        life.stop()
        if (returnFocus && (actionButton.activeFocus || dismissButton.activeFocus))
            returnFocus.forceActiveFocus(Qt.PopupFocusReason)
        returnFocus = null
    }

    // The whole card is the content item, so one animator moves and fades it on the render thread.
    contentItem: T.Control {
        id: card

        // .hb-toast--error: max-width 560px; the text wraps inside it.
        implicitWidth: Math.min(control.error ? 560 : Infinity, Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding)))
        implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
        // .hb-toast: height 40px, padding 0 10px 0 14px, gap 12px. An error: padding 8px 10px 8px 14px,
        // its parts at the top.
        leftPadding: 14
        rightPadding: 10
        topPadding: control.error ? 8 : 0
        bottomPadding: control.error ? 8 : 0
        spacing: 12
        Accessible.role: control.error ? Accessible.AlertMessage : Accessible.StatusBar

        Keys.onEscapePressed: control.dismiss()

        HoverHandler { id: hover }

        background: Surface {
            implicitHeight: 40
            level: Theme.shadow.popover
            radius: Theme.radiusXl
            color: control.inverse ? Theme.primary : Theme.surfaceRaised

            // .hb-toast__track: 2 px, 16 px from the sides and 4 px from the bottom.
            Rectangle {
                id: track
                visible: control.countdown && Theme.motionScale > 0
                anchors { left: parent.left; right: parent.right; bottom: parent.bottom; leftMargin: 16; rightMargin: 16; bottomMargin: 4 }
                height: 2
                radius: 1
                color: Theme.line
                // .hb-toast__progress: scaleX from the left. A non-uniform scale has no animator,
                // so it follows `remaining`.
                Rectangle {
                    anchors.fill: parent
                    radius: 1
                    color: Theme.fgMuted
                    transform: Scale { xScale: control.remaining }
                }
            }
        }

        contentItem: RowLayout {
            spacing: card.spacing

            Icon {
                Layout.alignment: control.error ? Qt.AlignTop : Qt.AlignVCenter
                Layout.topMargin: control.error ? 3 : 0
                name: control.error ? "alert" : control.icon
                size: 16
                color: control.error ? Theme.danger : control.inverse ? Theme.fgOnPrimary : Theme.fgMuted
            }
            Label {
                id: messageLabel
                Layout.fillWidth: control.error
                Layout.alignment: control.error ? Qt.AlignTop : Qt.AlignVCenter
                // .hb-toast--error .hb-toast__text: 13px/18px, padding 3px 0, two lines at most.
                Layout.topMargin: control.error ? 3 : 0
                Layout.bottomMargin: control.error ? 3 : 0
                style: control.error ? Theme.text.row : Theme.text.control
                wrapMode: control.error ? Text.WordWrap : Text.NoWrap
                maximumLineCount: 2
                elide: control.error ? Text.ElideRight : Text.ElideNone
                // .hb-num: seconds that count down keep their width. Only then: Inter's tnum also
                // changes the punctuation widths.
                font.features: control.countdown ? { "tnum": 1 } : ({})
                text: control.message
                color: control.inverse ? Theme.fgOnPrimary : Theme.fg
                // A countdown label changes every second; screen readers hear `announce` instead.
                Accessible.ignored: control.countdown

                HoverHandler { id: textHover }
                Tooltip {
                    visible: messageLabel.truncated && textHover.hovered
                    text: control.message
                }
            }
            Button {
                id: actionButton
                Layout.alignment: control.error ? Qt.AlignTop : Qt.AlignVCenter
                visible: control.action !== ""
                size: "sm"
                // The raised hover and pressed fills (.hb-toast scope) equal the card ones in every
                // theme; tst_Feedback checks it.
                onCard: true
                forceState: control.forceState === "focus" ? "focus" : ""
                text: control.action
                kbd: control.kbd
                onClicked: {
                    control.actionClicked()
                    control.close()
                }
                onInverse: control.inverse
                variant: control.inverse ? "primary" : "ghost"
            }
            // .hb-toast__close: margin-left −6px.
            IconButton {
                id: dismissButton
                visible: control.error || control.inverse
                Layout.alignment: control.error ? Qt.AlignTop : Qt.AlignVCenter
                Layout.leftMargin: -6
                size: "sm"
                onCard: true
                onInverse: control.inverse
                forceState: control.forceState === "focus" && !actionButton.visible ? "focus" : ""
                icon.name: "x"
                text: qsTr("Dismiss")
                kbd: "Esc"
                onClicked: control.dismiss()
            }
        }
    }

    NumberAnimation {
        id: life
        target: control
        property: "remaining"
        from: 1
        to: 0
        duration: control.lifetime
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.linear
        // `running &&`: Qt warns when a stopped animation is paused. A call to action waits.
        paused: running && (control.paused || control.inverse)
        onFinished: control.close()
    }

    // In: opacity and translateY 8 → 0 over duration-toast (ease-enter). At motion scale 0 it only
    // fades, over duration-exit (ease-standard). Out: opacity over duration-exit (ease-exit).
    enter: Transition {
        ParallelAnimation {
            OpacityAnimator {
                target: card
                from: 0
                to: 1
                duration: Theme.fade(Theme.duration.toast)
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.motionScale > 0 ? Theme.easing.enter : Theme.easing.standard
            }
            YAnimator {
                target: card
                from: 8
                to: 0
                duration: Theme.duration.toast * Theme.motionScale
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.easing.enter
            }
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
