// motion: a hidden part runs no animation (the idle CPU bug); it needs motion on to see one run
import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. The onboarding scene costs nothing while its window is hidden
// (the app in the tray): its clocks stop in each moving mode and run again when the window shows.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real hiddenAt: 0
    property real frozen: 0

    function check(ok, what) {
        if (!ok) driver.fail(what)
    }
    // The clock of the mode: the march while waiting, the float at rest.
    function clock() { return scene.mode === "waiting" ? scene.marchTime : scene.floatTime }
    function hide() {
        win.visible = false
        hiddenAt = Date.now()
        frozen = clock()
    }

    Window {
        id: win
        width: 300
        height: 300
        visible: true
        OnboardScene {
            id: scene
            anchors.centerIn: parent
            mode: "waiting"
        }
    }

    StepDriver {
        id: driver
        windows: [win]
        steps: [
            { what: "shown: the dashes march", then: () => Theme.motionScale = 1 },
            { what: "the march runs", until: () => scene.running && scene.marchTime > 0.1, layout: false,
              then: () => test.hide() },
            { what: "hidden: the march stops", until: () => Date.now() - test.hiddenAt > 300, layout: false,
              then: () => {
                  check(!scene.running, "not running while hidden")
                  check(test.clock() === test.frozen, "the march clock stands still: " + test.frozen + " to " + test.clock())
                  win.visible = true
              } },
            { what: "shown again: the march runs again", until: () => test.clock() > test.frozen, layout: false,
              then: () => scene.mode = "rest" },
            { what: "at rest the float runs", until: () => scene.floatTime > 0.5, layout: false,
              then: () => test.hide() },
            { what: "hidden at rest: the float stops", until: () => Date.now() - test.hiddenAt > 300, layout: false,
              then: () => {
                  check(test.clock() === test.frozen, "the float clock stands still: " + test.frozen + " to " + test.clock())
                  win.visible = true
                  Theme.motionScale = 0
              } },
        ]
    }
}
