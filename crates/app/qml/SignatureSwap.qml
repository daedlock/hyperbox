import QtQuick
import Hyperbox.Ui

// A crossfade between two states of one part of the signature window (the AI row, the AI bar's
// middle, the tip, the Ideas list). `view` is the state, an object with a `key`: a new key makes
// the shown copy leave on top while a copy with the new state comes in, so no frame is blank and
// no two layers stand at full strength together:
//     SignatureSwap { view: ({ key: "busy", asked: editor.aiAsked }); delegate: Row { property var view } }
// The leaving copy keeps its state and takes no input. It fades out over duration-exit
// (ease-standard; `leave: "down"` moves it 4 px down on ease-exit); the new copy starts
// duration-exit × 0.4 later and fades in over `enterDuration` (`enter: "rise"` from 3 px down). A
// view with the same key updates the shown copy in place. Two copies are made once and kept.
Item {
    id: root

    property var view: null
    property Component delegate
    property string enter: "rise"
    property string leave: "fade"
    property int enterDuration: Theme.duration.base
    // The opacity the leaving copy starts from (the busy dim of the signature leaves from 0.4).
    property real leaveFrom: 1

    readonly property Item shown: slots.count === 2 ? slots.itemAt(front).item : null
    property int front: 0
    // The key on show: set when a copy takes a view, never by a binding (it must change after
    // `onViewChanged` reads it).
    property string shownKey: ""
    Component.onCompleted: shownKey = view?.key ?? ""

    implicitWidth: shown?.implicitWidth ?? 0
    implicitHeight: shown?.implicitHeight ?? 0

    onViewChanged: {
        const back = slots.itemAt(1 - front)
        const now = slots.itemAt(front)
        if (!back || !now) return
        const key = view?.key ?? ""
        if (key === shownKey) {
            if (now.item) now.item.view = view
            return
        }
        shownKey = key
        back.item.view = view
        front = 1 - front
        now.leave()
        back.come()
    }

    Repeater {
        id: slots
        model: 2
        Item {
            id: slot
            required property int index
            readonly property bool isFront: index === root.front
            readonly property alias item: loader.item
            width: root.width
            height: root.height
            z: isFront ? 0 : 1
            enabled: isFront
            visible: isFront || out.running
            opacity: isFront ? 1 : 0
            transform: Translate { id: shift }
            Accessible.ignored: !isFront

            function leave() {
                fadeIn.stop()
                out.restart()
            }
            function come() {
                out.stop()
                if (Theme.motionScale === 0 || !root.visible) {
                    slot.opacity = Qt.binding(() => slot.isFront ? 1 : 0)
                    shift.y = 0
                    return
                }
                fadeIn.restart()
            }
            Loader {
                id: loader
                anchors.fill: parent
                sourceComponent: root.delegate
                onLoaded: if (slot.index === root.front) item.view = root.view
            }
            ParallelAnimation {
                id: out
                NumberAnimation {
                    target: slot; property: "opacity"; from: root.leaveFrom; to: 0
                    duration: Theme.duration.exit * Theme.motionScale
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: root.leave === "down" ? Theme.easing.exit : Theme.easing.standard
                }
                NumberAnimation {
                    target: shift; property: "y"; from: 0; to: root.leave === "down" ? 4 : 0
                    duration: Theme.duration.exit * Theme.motionScale
                    easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
                }
                onFinished: {
                    slot.opacity = Qt.binding(() => slot.isFront ? 1 : 0)
                    shift.y = 0
                }
            }
            SequentialAnimation {
                id: fadeIn
                PropertyAction { target: slot; property: "opacity"; value: 0 }
                PropertyAction { target: shift; property: "y"; value: root.enter === "rise" ? 3 : 0 }
                PauseAnimation { duration: Theme.duration.exit * 0.4 * Theme.motionScale }
                ParallelAnimation {
                    NumberAnimation {
                        target: slot; property: "opacity"; to: 1
                        duration: root.enterDuration * Theme.motionScale
                        easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
                    }
                    NumberAnimation {
                        target: shift; property: "y"; to: 0
                        duration: root.enterDuration * Theme.motionScale
                        easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
                    }
                }
                onFinished: slot.opacity = Qt.binding(() => slot.isFront ? 1 : 0)
            }
        }
    }
}
