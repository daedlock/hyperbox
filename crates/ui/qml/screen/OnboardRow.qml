import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// A row of the first-run card that comes and goes with a change inside one step (design system
// OnboardCard, motion T3):
//     OnboardRow { card: card; shown: flow.busy === "finding"; gap: 24; SetupSteps { … } }
// The layout takes the new state at once; only the content moves (transform and opacity, ADR
// 0012). A row that comes fades in at its place after delay-card-body; a row that leaves fades
// where it was; a row that stays glides from its old place. During a step change (the card
// slides the whole step, T1/T2) and before the card is ready, rows take their state at once.
// While the pointer is down in the card, the row keeps its state and changes on release. The
// children stack in a column.
Item {
    id: row

    property bool shown: true
    // The OnboardCard this row sits in.
    property Item card
    // The spacing of the column this row sits in: a hidden row takes no space, gap included.
    property int gap: 0
    // The row's own top margin when shown (negative pulls it closer to the row above).
    property int margin: 0
    default property alias content: column.data

    // `shown`, except while held: then the state from the press.
    readonly property bool held: card !== null && card.held
    property bool frozen
    readonly property bool applied: held ? frozen : shown
    onShownChanged: if (!held) frozen = shown
    onHeldChanged: if (!held) frozen = shown

    readonly property bool moving: card !== null && card.ready && !card.stepping

    Layout.fillWidth: true
    Layout.preferredHeight: applied ? column.implicitHeight : 0
    Layout.topMargin: applied ? margin : -gap
    implicitWidth: column.implicitWidth
    visible: applied || column.opacity > 0

    ColumnLayout {
        id: column
        width: row.width
        spacing: 0
        transform: Translate { id: shift }
    }

    Component.onCompleted: {
        frozen = shown
        column.opacity = applied ? 1 : 0
        lastY = y
    }

    // Takes the state at once: the card slides the whole step.
    function settle() {
        fade.stop()
        glide.stop()
        entering = false
        column.opacity = applied ? 1 : 0
        shift.y = 0
    }

    // Set while a row fades in: its old place means nothing.
    property bool entering: false
    onAppliedChanged: {
        if (!moving) return settle()
        fade.stop()
        if (applied) {
            entering = true
            glide.stop()
            shift.y = 0
            fade.to = 1
            fade.delay = Theme.duration.delayCardBody * Theme.motionScale
            fade.duration = Theme.fade(Theme.duration.base)
            fadeNumber.easing.bezierCurve = Theme.easing.enter
        } else {
            fade.to = 0
            fade.delay = 0
            fade.duration = Theme.fade(Theme.duration.exit)
            fadeNumber.easing.bezierCurve = Theme.easing.exit
        }
        fade.start()
    }

    // FLIP: the layout moved the row; the content starts from where it was on screen.
    property real lastY: 0
    onYChanged: {
        const delta = lastY - y
        lastY = y
        if (!moving || !visible) return settle()
        if (!applied) {
            shift.y += delta // a leaving row stays where it was
            return
        }
        if (entering) return
        shift.y += delta
        glide.stop()
        glide.from = shift.y
        glide.duration = Theme.duration.base * Theme.motionScale
        glide.start()
    }

    Connections {
        target: row.card
        function onSteppingChanged() { if (row.card.stepping) row.settle() }
        function onJumped() { row.settle() }
    }

    SequentialAnimation {
        id: fade
        property real to
        property int delay
        property int duration
        PauseAnimation { duration: fade.delay }
        NumberAnimation {
            id: fadeNumber
            target: column
            property: "opacity"
            to: fade.to
            duration: fade.duration
            easing.type: Easing.BezierSpline
        }
        ScriptAction {
            script: {
                row.entering = false
                if (!row.applied) shift.y = 0
            }
        }
    }
    NumberAnimation {
        id: glide
        target: shift
        property: "y"
        to: 0
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.standard
    }
}
