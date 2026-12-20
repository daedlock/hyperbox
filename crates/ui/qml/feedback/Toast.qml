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
// The hooks below change none of this unless a host sets them: SendToast (a send's pill) and a
// motion that carries the card (quietOpen, contentLayer, surfaceShown) use them.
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
    // Holds the time as hover and focus do, for a question that waits for the person (the quit
    // dialog over a send's countdown).
    property bool held: false
    readonly property bool paused: hover.hovered || actionButton.activeFocus || dismissButton.activeFocus || forceState !== "" || held
    // False: the toast has no lifetime and stays until it is closed.
    property bool timed: true
    // True: the toast stays open when its lifetime ends (a countdown that waits at 0 for its send).
    property bool keepOpenAtEnd: false
    // False: the action sends actionClicked and the toast stays (a send's Undo opens it back into
    // the draft from where it is).
    property bool closeOnAction: true
    // False: Esc gives the focus back and the toast stays where it is.
    property bool escDismisses: true
    // The error tone as a send's pill shows it: one line, 40 px high, centered, with no Dismiss and
    // no width limit (artboards SendStates).
    property bool errorLine: false
    // False hides the card's surface (fill, shadow, ring), so a motion can draw one in its place;
    // the content stays.
    property bool surfaceShown: true
    // What screen readers hear for a countdown: one fixed sentence, built from the real lifetime,
    // because the label changes every second. Every countdown other than undo send sets its own.
    property string announce: qsTr("Sending. Undo is available for %1 seconds.").arg(Math.round(lifetime / 1000))
    // What screen readers hear as the toast shows.
    property string spoken: countdown ? announce : message

    // The card's content, the row and what is drawn with it, over the surface and apart from it: a
    // snapshot of this layer has no surface.
    readonly property alias contentLayer: contentBox
    // The icon, alone in a fixed 16 × 16 cell of the row: an animator may move it there.
    readonly property alias iconItem: iconShape
    // The message, first in a row of its own that a subtype extends (SendToast's seconds).
    readonly property alias messageItem: messageLabel
    // The action's button, for a motion of its press (SendToast's Undo).
    readonly property alias actionItem: actionButton

    signal actionClicked()
    // Closed by Dismiss or Esc, with no action.
    signal dismissed()
    // Screen readers heard `text`, as the toast showed or took a new sentence.
    signal announced(string text)
    // retext() changed the content in place.
    signal retexted()

    // Where the focus was before F6 moved it here; it goes back there when the toast closes.
    property Item returnFocus: null
    function focusIn() {
        returnFocus = card.Window.activeFocusItem
        const target = actionButton.visible ? actionButton : dismissButton
        target.forceActiveFocus(Qt.ShortcutFocusReason)
    }
    function giveFocusBack() {
        if (returnFocus && (actionButton.activeFocus || dismissButton.activeFocus))
            returnFocus.forceActiveFocus(Qt.PopupFocusReason)
        returnFocus = null
    }
    function dismiss() {
        dismissed()
        close()
    }

    // Opens the toast, or gives an open one a new lifetime when its content changed.
    function show() {
        if (visible) {
            if (timed) life.restart()
            speak()
        } else {
            open()
        }
    }
    // Screen readers hear the toast once per show, never on each tick of a countdown label: the
    // name is set here, not bound.
    function speak() {
        card.Accessible.name = spoken
        announced(spoken)
    }
    // A new sentence in place, as the toast shows (the time goes on): screen readers hear it once,
    // an error at once. A toast that does not show is heard as it opens.
    function retext(message, icon, action, tone, kbd) {
        control.message = message
        control.icon = icon ?? "check"
        control.action = action ?? ""
        control.tone = tone ?? ""
        control.kbd = kbd ?? ""
        card.Accessible.name = spoken
        if (visible) {
            card.Accessible.announce(spoken, error ? Accessible.Assertive : Accessible.Polite)
            announced(spoken)
        }
        retexted()
    }

    // Opens and closes with no motion: a host that carries the card in a motion of its own shows
    // the real one in place. The last exit leaves the card at opacity 0, and a cut enter leaves it
    // part of its way.
    function quietOpen() {
        const motion = enter
        enter = null
        open()
        enter = motion
        card.opacity = 1
        card.y = 0
    }
    function quietClose() {
        const motion = exit
        exit = null
        close()
        exit = motion
    }

    // F6 (app.focusNext) is the toast's while it shows a button; the panes' F6 waits (sidebar.md
    // "Keys").
    readonly property bool takesF6: visible && (actionButton.visible || dismissButton.visible)
    KeyAction {
        action: "app.focusNext"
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
        if (timed) life.restart()
        speak()
    }
    onClosed: {
        life.stop()
        giveFocusBack()
    }
    onTimedChanged: timed && visible ? life.restart() : life.stop()

    // The error tone's own layout: two lines at most, its parts at the top.
    readonly property bool wraps: error && !errorLine

    // The whole card is the content item, so one animator moves and fades it on the render thread.
    contentItem: T.Control {
        id: card

        // .hb-toast--error: max-width 560px; the text wraps inside it.
        implicitWidth: Math.min(control.wraps ? 560 : Infinity, Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding)))
        implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
        // .hb-toast: height 40px, padding 0 10px 0 14px, gap 12px. An error: padding 8px 10px 8px 14px,
        // its parts at the top.
        leftPadding: 14
        rightPadding: 10
        topPadding: control.wraps ? 8 : 0
        bottomPadding: control.wraps ? 8 : 0
        spacing: 12
        Accessible.role: control.error ? Accessible.AlertMessage : Accessible.StatusBar

        Keys.onEscapePressed: control.escDismisses ? control.dismiss() : control.giveFocusBack()

        HoverHandler { id: hover }

        background: Surface {
            visible: control.surfaceShown
            implicitHeight: 40
            level: Theme.shadow.popover
            radius: Theme.radiusXl
            color: control.inverse ? Theme.primary : Theme.surfaceRaised

            // .hb-toast__track: 2 px, 16 px from the sides and 4 px from the bottom. A toast whose
            // host keeps its time (a send's pill) draws its own track, which fades at the launch.
            Rectangle {
                id: track
                visible: control.countdown && control.timed && Theme.motionScale > 0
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

        // The control places the row in contentBox, which fills the card: the row keeps its place.
        contentItem: row

        Item {
            id: contentBox
            anchors.fill: parent

            RowLayout {
                id: row
                spacing: card.spacing

                Item {
                    Layout.alignment: control.wraps ? Qt.AlignTop : Qt.AlignVCenter
                    Layout.topMargin: control.wraps ? 3 : 0
                    implicitWidth: 16
                    implicitHeight: 16

                    Icon {
                        id: iconShape
                        name: control.error ? "alert" : control.icon
                        size: 16
                        color: control.error ? Theme.danger : control.inverse ? Theme.fgOnPrimary : Theme.fgMuted
                    }
                }
                RowLayout {
                    Layout.fillWidth: control.wraps
                    Layout.alignment: control.wraps ? Qt.AlignTop : Qt.AlignVCenter
                    spacing: 0

                    Label {
                        id: messageLabel
                        Layout.fillWidth: control.wraps
                        Layout.alignment: control.wraps ? Qt.AlignTop : Qt.AlignVCenter
                        // .hb-toast--error .hb-toast__text: 13px/18px, padding 3px 0, two lines at most.
                        Layout.topMargin: control.wraps ? 3 : 0
                        Layout.bottomMargin: control.wraps ? 3 : 0
                        style: control.error ? Theme.text.row : Theme.text.control
                        wrapMode: control.wraps ? Text.WordWrap : Text.NoWrap
                        maximumLineCount: 2
                        elide: control.wraps ? Text.ElideRight : Text.ElideNone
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
                }
                Button {
                    id: actionButton
                    Layout.alignment: control.wraps ? Qt.AlignTop : Qt.AlignVCenter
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
                        if (control.closeOnAction) control.close()
                    }
                    onInverse: control.inverse
                    variant: control.inverse ? "primary" : "ghost"
                }
                // .hb-toast__close: margin-left −6px.
                IconButton {
                    id: dismissButton
                    visible: control.wraps || control.inverse
                    Layout.alignment: control.wraps ? Qt.AlignTop : Qt.AlignVCenter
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
        onFinished: if (!control.keepOpenAtEnd) control.close()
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
