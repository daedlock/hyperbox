import QtQuick
import Hyperbox.Ui

// The window content, for the theme cross-fade (system README, "Theme change in Qt"):
//     ThemeStage { id: stage; anchors.fill: parent; AppShell { anchors.fill: parent } }
//     stage.change(() => Theme.current = "light")
// A change captures the stage, changes Theme after the next swapped frame, and fades the snapshot
// out over the new colors. Input is never blocked. At motion scale 0, or before the window shows,
// the change is instant. Popups are not in the stage: they change at once.
Item {
    id: root

    // Changes that wait for the snapshot, in order.
    property var pending: []
    // The newest snapshot; older ones go when it starts to fade.
    property Item snapshot: null
    property bool snapshotReady: false

    // Runs `change`, a function that changes Theme, behind the cross-fade.
    function change(fn) {
        // A capture is under way: it holds the frame from before this change too.
        if (pending.length > 0) {
            pending.push(fn)
            return
        }
        if (Theme.motionScale === 0 || !Window.window || !Window.window.visible) {
            fn()
            return
        }
        pending = [fn]
        // A change during a fade starts from the frame on screen: stop the fade, then capture the
        // stage with that snapshot in it.
        if (snapshot)
            snapshot.fade.stop()
        snapshot = snapshotComponent.createObject(root)
        snapshotReady = false
        snapshot.scheduledUpdateCompleted.connect(() => root.snapshotReady = true)
        snapshot.scheduleUpdate()
    }

    // One shot: the first swapped frame after the snapshot holds the old frame. QML delivers this
    // signal from the render thread queued, on the GUI thread.
    Connections {
        target: root.Window.window
        enabled: root.snapshotReady
        function onFrameSwapped() {
            root.snapshotReady = false
            for (const fn of root.pending)
                fn()
            root.pending = []
            for (const old of Array.from(root.children))
                if (old.sourceItem === root && old !== root.snapshot)
                    old.destroy()
            if (Theme.motionScale > 0)
                root.snapshot.fade.start()
            else
                root.snapshot.destroy()
        }
    }

    Component {
        id: snapshotComponent

        // The frame on screen before a change. Its source is the stage, which holds this snapshot
        // too (`recursive`), so a later capture includes a snapshot that is still fading.
        ShaderEffectSource {
            id: frame
            readonly property alias fade: fade
            anchors.fill: parent
            sourceItem: root
            recursive: true
            live: false
            textureSize: Qt.size(width * Screen.devicePixelRatio, height * Screen.devicePixelRatio)

            OpacityAnimator {
                id: fade
                target: frame
                from: 1
                to: 0
                duration: Theme.duration.slow * Theme.motionScale
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.easing.standard
                onFinished: frame.destroy()
            }
        }
    }
}
