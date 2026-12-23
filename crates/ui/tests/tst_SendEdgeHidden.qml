// motion: a hidden part runs no animation (the idle CPU bug); it needs motion on to see one run
// serial
import QtQuick
import QtQuick.Window
import Hyperbox.Ui
import "support"

// A message's edge light runs only while someone can see it: not in a hidden host or window, not
// in a page scrolled away, not at reduced motion; in a window that is not active it runs its laps
// and then rests on a still edge, and an active window runs it again. A loop that runs with
// nobody looking keeps the threaded render loop busy on every vsync (11-24 % CPU at idle).
Item {
    id: test
    readonly property bool busy: driver.busy

    Item {
        id: host
        x: 40
        y: 40
        width: 300
        height: 80
        SendEdge { id: edge; anchors.fill: parent; mode: "sending" }
    }
    // A page that scrolls: the light runs while its host is in view.
    Flickable {
        id: page
        x: 400
        y: 40
        width: 320
        height: 200
        contentHeight: 1000
        Item {
            width: 300
            height: 80
            y: 20
            SendEdge { id: paged; anchors.fill: parent; mode: "queued"; viewport: page }
        }
    }
    // Shown, it takes the activation from the test's window.
    Window { id: other; transientParent: null; width: 100; height: 100 }

    // Every animation of an edge, through each object's data: an animator runs on the render
    // thread and dirties no item, so a walk of the items cannot see it.
    function animations(item) {
        const found = []
        for (let i = 0; i < item.data.length; i++) {
            const part = item.data[i]
            if (part instanceof Animation) found.push(part)
            else if (part instanceof Item) found.push(...animations(part))
        }
        return found
    }
    function running(item) { return animations(item).filter(a => a.running).length }
    // The band's sweep: the animation that loops (Qt stores any endless count as -1).
    function sweeping(item) { return animations(item).some(a => a.running && a.loops < 0) }
    function partOf(item, type) {
        for (let i = 0; i < item.data.length; i++)
            if (item.data[i] instanceof type) return item.data[i]
        return null
    }
    function capTimer(item) { return partOf(item, Timer) }
    function check(ok, what) {
        if (!ok) driver.fail(what)
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "motion on", then: () => Theme.motionScale = 1 },
            { what: "shown: the band sweeps", until: () => test.sweeping(edge) && test.sweeping(paged),
              then: () => host.visible = false },
            { what: "a hidden host: nothing runs", until: () => test.running(edge) === 0,
              then: () => host.visible = true },
            { what: "shown again: the band sweeps", until: () => test.sweeping(edge),
              then: () => page.contentY = 400 },
            { what: "scrolled away: nothing runs", until: () => test.running(paged) === 0,
              then: () => page.contentY = 0 },
            { what: "in view again: the band sweeps", until: () => test.sweeping(paged),
              then: () => {
                  // The laps of a window that is not active, short for the test: 16 laps of
                  // 1.8 s for sending and 2 of 7 s for queued in the app.
                  test.check(test.capTimer(edge).interval === 16 * 1800, "sending rests after 16 laps, got " + test.capTimer(edge).interval + " ms")
                  test.check(test.capTimer(paged).interval === 2 * 7000, "queued rests after 2 laps, got " + test.capTimer(paged).interval + " ms")
                  test.capTimer(edge).interval = 600
                  test.capTimer(paged).interval = 600
                  other.show()
              } },
            { what: "not active: it runs its laps", until: () => !test.Window.window.active,
              then: () => test.check(test.sweeping(edge) && !edge.capped, "the band sweeps on before its laps run out") },
            { what: "after the laps: a still edge and nothing runs", timeout: 3000,
              until: () => edge.capped && paged.capped && test.running(edge) === 0 && test.running(paged) === 0,
              then: () => {
                  test.check(test.partOf(edge, ShaderEffect).stillness === 1, "the capped edge rests in send-edge-still")
                  other.hide()
                  test.Window.window.requestActivate()
              } },
            { what: "active again: the band sweeps", until: () => test.Window.window.active && test.sweeping(edge) && test.sweeping(paged),
              then: () => test.check(!edge.capped && !paged.capped, "an active window clears the cap") },
            { what: "the window hidden: nothing runs", then: () => test.Window.window.hide() },
            { what: "hidden window", layout: false, until: () => test.running(edge) === 0 && test.running(paged) === 0,
              then: () => test.Window.window.show() },
            { what: "the window back: the band sweeps", until: () => test.sweeping(edge),
              then: () => Theme.motionScale = 0 },
            { what: "reduced motion: a still edge, nothing runs once it has faded", until: () => test.running(edge) === 0 && test.running(paged) === 0,
              then: () => {
                  test.check(test.partOf(edge, ShaderEffect).stillness === 1, "reduced motion shows a still edge")
                  test.check(!test.sweeping(edge), "no band at reduced motion")
              } },
        ]
    }
}
