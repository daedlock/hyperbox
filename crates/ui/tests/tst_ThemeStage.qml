import QtQuick
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. The theme cross-fade (ThemeStage; system README, "Theme change in
// Qt"): a still snapshot of the stage, Theme changed only after a swapped frame, the snapshot fades
// out and goes; a second change during the fade replaces the snapshot; at motion scale 0 or before
// the window shows, the change is instant.
// Offscreen, animations run faster than the wall clock, so the checks follow Theme's own change.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function snapshots() {
        return stage.children.filter(c => c.sourceItem === stage)
    }
    function other() {
        return Theme.current === "dark" ? "light" : "dark"
    }
    function toggle() {
        before = Theme.current
        stage.change(() => Theme.current = test.other())
    }

    ThemeStage {
        id: stage
        anchors.fill: parent
        Rectangle {
            anchors.fill: parent
            color: Theme.canvas
            Label { anchors.centerIn: parent; text: "Inbox" }
        }
    }

    // A window that is not shown yet, as Main.qml's at the first desktop read.
    Window {
        visible: false
        ThemeStage { id: hiddenStage; anchors.fill: parent }
    }

    property string before
    property var first: []
    // What runs next, just after the stage applies a change (the fade has started then).
    property var afterChange: null
    // Both changes ran their checks.
    property bool changed: false
    Connections {
        target: Theme
        function onCurrentChanged() {
            if (test.afterChange) Qt.callLater(test.afterChange)
        }
    }

    function start() {
        Theme.motionScale = 1
        afterChange = firstApplied
        toggle()
        check(Theme.current === before, "the theme does not change before a frame with the snapshot is swapped")
        first = snapshots()
        check(first.length === 1 && !first[0].live && first[0].recursive, "one still snapshot of the stage")
    }
    function firstApplied() {
        check(snapshots().length === 1 && first[0].fade.running, "the snapshot fades out over the new colors")
        afterChange = secondApplied
        toggle()
        check(!first[0].fade.running, "a second change during the fade stops the fade first")
        check(snapshots().length === 2, "and captures the stage with the fading snapshot in it")
        // One more change before that capture is shown: it waits and runs after the others.
        stage.change(() => Theme.motionScale = 0.5)
        check(Theme.motionScale === 1, "a change during a capture waits for it")
    }
    function secondApplied() {
        afterChange = null
        check(Theme.motionScale === 0.5, "every waiting change ran, in order")
        // The stopped snapshot is destroyed now, or about to be.
        const oldFades = first[0] && first[0].fade ? first[0].fade.running : false
        check(stage.snapshot !== first[0] && stage.snapshot.fade.running && !oldFades,
              "the newest snapshot fades; the stopped one does not fade again")
        changed = true
    }
    function finish() {
        Theme.motionScale = 0
        toggle()
        check(Theme.current !== before && snapshots().length === 0, "at motion scale 0 the change is instant, with no snapshot")
        Theme.motionScale = 1
        before = Theme.current
        hiddenStage.change(() => Theme.current = test.other())
        check(Theme.current !== before && hiddenStage.snapshot === null, "before the window shows, the change is instant")
        Theme.motionScale = 0
    }

    StepDriver {
        id: driver
        timeout: 2000
        steps: [
            { what: "the window shows", until: () => test.Window.window.visible, then: () => test.start() },
            // The checks run from Theme's own change, just after the stage applies it.
            { what: "both changes apply", until: () => test.changed, timeout: 4000 },
            { what: "every snapshot goes after its fade", until: () => test.snapshots().length === 0, then: () => test.finish() },
        ]
    }
    // hyperbox-capture waits at most 5 s for `busy`.
    Timer {
        running: true
        interval: 4000
        onTriggered: test.check(!test.busy, "the steps ended within 4 s")
    }
}
