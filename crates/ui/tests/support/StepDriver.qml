import QtQuick
import QtTest

// Runs the steps of a QML test (tst_*.qml) in order, once each. Every test with steps uses it:
//
//     readonly property bool busy: driver.busy // hyperbox-capture waits while it is true
//     StepDriver {
//         id: driver
//         steps: [
//             { what: "the sheet opens", until: () => sheet.opened, then: () => click(send) },
//             { what: "the draft is saved", until: () => saved, then: () => check(...) },
//         ]
//     }
//
// Each step waits until Qt has laid out every visible window (a person clicks only pixels on the
// screen, after the polish), then until its `until()` is true (optional), then runs `then()`
// (optional). A step that samples a running motion sets `layout: false`: a motion that moves the
// layout schedules a polish on each frame.
// A step that waits longer than its `timeout` (ms, default `driver.timeout`) or throws fails the
// test and stops it. After the last step it waits for popups that close: a window torn down
// during a popup's exit transition can crash Qt (finalizeExitTransition). A popup that rests open
// for `restingOpen` ms (a toast that showed late) does not hold the end. An app quit after the
// last step also ends the test (a test of a quit during an exit transition).
Item {
    id: driver

    property var steps: []
    // More windows to lay out and to wait for, such as a Main the test makes. Its own is always in.
    property var windows: []
    property int interval: 20
    property int timeout: 5000
    readonly property int restingOpen: 1000
    // Index of the step that runs next, and how long (ms of ticks) it has waited.
    readonly property alias step: run.step
    readonly property alias waited: run.waited
    readonly property bool busy: !run.finished && !run.failed

    // Fails the test and stops it. Step code can also throw an Error.
    function fail(message) {
        const what = steps?.[run.step]?.what
        console.error("FAIL: step " + (run.step + 1) + (what ? " (" + what + ")" : "") + ": " + message)
        run.failed = true
    }

    // The internals are not members of the driver, so the steps' own names cannot resolve to them.
    QtObject {
        id: run
        property int step: 0
        property int waited: 0
        property bool inStep: false
        property int rested: 0
        property bool finished: false
        property bool failed: false

        function windows() {
            return [driver.Window.window, ...driver.windows].filter((w, i, all) => w && all.indexOf(w) === i)
        }
        function laidOut() {
            // A hidden window never polishes.
            return windows().every(w => !w.visible || !result.isPolishScheduled(w))
        }
        // The popups that are open or still in their exit transition: their items sit in the overlay.
        // The exit fades the item, so a full opacity is a popup at rest.
        function openPopups() {
            const open = []
            for (const w of windows())
                for (const layer of w.contentItem.children)
                    if (String(layer).startsWith("QQuickOverlay"))
                        for (const item of layer.children)
                            if (item.visible && String(item).startsWith("QQuickPopupItem")) open.push(item)
            return open
        }
        function wait(limit, message) {
            if ((waited += driver.interval) >= limit) driver.fail(message)
        }
        function tick() {
            // A TestEvent click or key runs a nested event loop, which fires the timer inside a step.
            if (inStep) return
            inStep = true
            try {
                if (step === driver.steps.length) {
                    const open = openPopups()
                    rested = open.every(p => p.opacity === 1) ? rested + driver.interval : 0
                    if (open.length && rested < driver.restingOpen)
                        return wait(driver.timeout, "a popup never closed: " + open.map(p => String(p.children[0] ?? p)).join(", "))
                    finished = true
                    return
                }
                const s = driver.steps[step]
                const limit = s.timeout ?? driver.timeout
                if (s.layout !== false && !laidOut()) return wait(limit, "timed out: the layout never settled")
                if (s.until && !s.until()) return wait(limit, "timed out")
                waited = 0
                if (s.then) s.then()
                step++
            } catch (error) {
                driver.fail(error.message ?? error)
            } finally {
                inStep = false
            }
        }
    }
    TestResult { id: result }

    Timer {
        interval: driver.interval
        repeat: true
        running: driver.busy
        onTriggered: run.tick()
    }
    Connections {
        target: Qt.application
        function onAboutToQuit() { if (run.step === driver.steps.length) run.finished = true }
    }
    Component.onDestruction: if (busy) console.error("FAIL: the test did not finish, at step " + (run.step + 1))
}
