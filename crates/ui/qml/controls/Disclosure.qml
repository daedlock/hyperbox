import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Put this below its toggle in a zero-spacing layout. The height is set once per change, never
// animated (docs/adr/0012): an opening disclosure takes its full height at the start and its
// content fades in; a closing one fades its content out and gives the height back at the end.
// A new toggle reverses the fade from the opacity on the screen. Reduced motion: no fade.
Item {
    id: root
    property bool expanded: false
    property bool animate: true
    property real topInset: 0
    property Component sourceComponent
    // 1 while open, 0 while closed: the chevron follows it.
    readonly property real progress: expanded ? 1 : 0
    readonly property bool moving: fade.running
    readonly property alias item: content.item

    implicitHeight: state.held ? topInset + (content.item?.implicitHeight ?? 0) : 0
    // A layout around it does not always see the implicit height drop when a close ends (a closed
    // calendar group kept its space): bind its preferred height to it.
    Layout.preferredHeight: implicitHeight
    implicitWidth: content.item?.implicitWidth ?? 0
    clip: true
    enabled: expanded
    QtObject {
        id: state
        property bool ready: false
        // The layout holds the content's height: open, or closing.
        property bool held: false
        property real startedAt: 0
        readonly property bool smooth: root.animate && Theme.motionScale > 0
        onSmoothChanged: if (ready && !smooth) root.updateReveal()
    }
    // The opacity on the screen (the fade runs on the render thread).
    function shown() {
        if (!fade.running) return state.held ? content.opacity : 0
        return Motion.value(fade.from, fade.to, fade.easing.bezierCurve, state.startedAt, fade.duration)
    }
    function updateReveal() {
        const now = shown()
        fade.stop()
        if (!state.ready || !state.smooth) {
            state.held = expanded
            content.opacity = 1
            return
        }
        // A closed disclosure fades in from nothing; a moving one turns where it is on the screen.
        const from = now
        state.held = true
        fade.from = from
        fade.to = expanded ? 1 : 0
        fade.duration = Math.max(1, Math.round((expanded ? Theme.duration.base : Theme.duration.exit) * Theme.motionScale * Math.abs(fade.to - from)))
        fade.easing.bezierCurve = expanded ? Theme.easing.enter : Theme.easing.exit
        content.opacity = from
        state.startedAt = Date.now()
        fade.start()
    }
    Component.onCompleted: {
        state.held = expanded
        state.ready = true
    }
    onExpandedChanged: updateReveal()
    OpacityAnimator {
        id: fade
        target: content
        easing.type: Easing.BezierSpline
        onFinished: if (!root.expanded) state.held = false
    }
    Loader {
        id: content
        width: root.width
        y: root.topInset
        active: root.expanded || state.held
        sourceComponent: root.sourceComponent
    }
}
