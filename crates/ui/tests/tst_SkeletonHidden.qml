// motion: a hidden part runs no animation (the idle CPU bug); it needs motion on to see one run
import QtQuick
import Hyperbox.Ui
import "support"

// A skeleton pulses only while it is on screen. The command palette keeps one in its loading
// column, hidden until a search runs: a pulse that ran there made the render loop sync on every
// vsync while the app idled (a third of a CPU core on a Mac, with nothing to draw).
Item {
    id: test
    readonly property bool busy: driver.busy
    Item {
        id: host
        width: 300
        height: 100
        visible: false
        Skeleton { id: skeleton; width: 280; lines: [72, 58, 66]; delay: 0 }
    }
    // The pulse of each bar: the SequentialAnimation among the bar's resources.
    function pulses() {
        const found = []
        for (const bar of skeleton.children) {
            if (!(bar instanceof Rectangle)) continue
            for (let i = 0; i < bar.data.length; i++)
                if (bar.data[i] instanceof SequentialAnimation) found.push(bar.data[i])
        }
        return found
    }
    function running() { const p = pulses(); return p.length === 3 && p.every(a => a.running) }
    function stopped() { const p = pulses(); return p.length === 3 && p.every(a => !a.running) }
    StepDriver {
        id: driver
        steps: [
            { what: "motion on", then: () => Theme.motionScale = 1 },
            { what: "hidden after its delay: the pulse does not run", until: () => skeleton.shown,
              then: () => {
                  if (!test.stopped()) driver.fail("the pulse runs in a hidden skeleton")
                  host.visible = true
              } },
            { what: "shown: the pulse runs", until: () => test.running(), then: () => host.visible = false },
            { what: "hidden again: the pulse stops", until: () => test.stopped() },
        ]
    }
}
