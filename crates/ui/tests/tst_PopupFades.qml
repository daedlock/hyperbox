import QtQuick
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. Popup transitions (HB-049): every animator targets an Item (a
// Popup is not one, so an animator with no target animates nothing and the transition ends at
// once, inside open() or close()), the fades run on after that call, and they change the opacity.
// An animator runs on the render thread and writes its end value back to the item when it ends;
// the opacity checks read those written-back values.
Item {
    id: root

    // Holds hyperbox-capture open until the steps are done.
    property bool busy: true

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    // Every animation under `group` (a transition or a group animation), through groups.
    function animationsOf(group) {
        let all = []
        for (let i = 0; i < group.animations.length; i++) {
            const a = group.animations[i]
            all = all.concat(a.animations !== undefined ? animationsOf(a) : [a])
        }
        return all
    }
    function checkTargets(popup, name) {
        for (const transition of [popup.enter, popup.exit]) {
            const all = animationsOf(transition)
            check(all.length > 0, `${name}: the transition has animations`)
            for (const a of all)
                check(a.target === popup.contentItem, `${name}: every animator targets the popup's content item, got ${a.target}`)
        }
    }

    Item {
        anchors.centerIn: parent
        width: 80
        height: 32
        Tooltip { id: tip; delay: 0; text: "Archive"; kbd: "E" }
    }
    Toast { id: toast; message: "Archived"; action: "Undo"; kbd: "Z"; forceState: "hover" }

    // True while open() or close() of the step runs.
    property bool starting: false

    // Each step starts a transition and waits for its end signal, then checks.
    property int step: 0
    readonly property var steps: [
        { what: "tooltip in", popup: tip, start: () => tip.open(), done: "openedChanged",
          then: () => check(tip.contentItem.opacity === 1, "the tooltip ends its fade-in at opacity 1") },
        { what: "tooltip out", popup: tip, start: () => tip.close(), done: "closed",
          then: () => check(tip.contentItem.opacity === 0, "the tooltip fade-out ends at opacity 0, got " + tip.contentItem.opacity) },
        { what: "tooltip in again", popup: tip,
          start: () => {
              tip.open()
              check(tip.contentItem.opacity === 0, "the fade-in starts from opacity 0")
          },
          done: "openedChanged",
          then: () => check(tip.contentItem.opacity === 1, "the fade-in ends at opacity 1, got " + tip.contentItem.opacity) },
        { what: "toast in", popup: toast, start: () => toast.open(), done: "openedChanged",
          then: () => check(toast.contentItem.opacity === 1 && toast.contentItem.y === 0, "the toast ends its entry at opacity 1, y 0") },
        { what: "toast out", popup: toast, start: () => toast.close(), done: "closed",
          then: () => check(toast.contentItem.opacity === 0, "the toast fade-out ends at opacity 0, got " + toast.contentItem.opacity) },
    ]

    function run() {
        if (step >= steps.length) {
            // A Popup makes its enter and exit transitions on first use (deferred properties).
            checkTargets(tip, "Tooltip")
            checkTargets(toast, "Toast")
            tip.close()
            Theme.motionScale = 0
            busy = false
            return
        }
        const s = steps[step]
        s.popup[s.done].connect(finish)
        starting = true
        s.start()
        starting = false
    }
    function finish() {
        const s = steps[step]
        s.popup[s.done].disconnect(finish)
        // A transition that animates nothing ends inside open() or close().
        check(!starting, `${s.what}: the transition runs on after the call that starts it`)
        s.then()
        step += 1
        Qt.callLater(run)
    }

    // hyperbox-capture sets motion scale 0; these fades are checked with full motion. The first step
    // waits for the window's first frames, which are slow while everything loads.
    Component.onCompleted: Theme.motionScale = 1
    Timer {
        running: true
        interval: 100
        onTriggered: root.run()
    }
    // hyperbox-capture waits at most 5 s for `busy`.
    Timer {
        running: true
        interval: 4000
        onTriggered: root.check(!root.busy, "every transition ended within 4 s; stuck at step " + root.step)
    }
}
