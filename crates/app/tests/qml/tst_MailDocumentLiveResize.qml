import QtQuick
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// While the width moves every frame (a live window resize), the page follows it: each layout
// that comes shows, a late one too, so the layout on show is at most one layout behind the item's
// width and never still until the width settles (owner, 2026-12-06: with the first renderer the
// text re-wrapped under the pointer; the page must do the same). A layout of another document
// never shows, and the page settles at the final width.
Item {
    id: test
    width: 1100
    height: 800
    readonly property bool busy: driver.busy
    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }

    function doc(sentence) {
        return "<!doctype html><style>html{width:100%!important;height:max-content!important}</style>"
            + "<body style='margin:0;background:#fff;font:15px/22px sans-serif'>"
            + Array(48).fill("<p>" + sentence + " The last part is steep and there is no shade after the bridge; "
                + "we meet at the north gate at eight, and the bus leaves at half past.</p>").join("")
            + "</body>"
    }
    readonly property string first: doc("Hi Sam, the trail opens on Saturday. Bring water, a hat and good shoes.")
    readonly property string second: doc("Dear Alex, the invoice for March is attached. The total is as agreed.")

    MailDocument { id: page; width: 900; html: test.first }

    // Every 4 ms (a frame at 240 Hz) the item is 6 px narrower, 30 times. `applied` holds each
    // layout that showed while the width moved: at which tick, and the width it was made for.
    property int tick: 0
    property var applied: []
    property bool secondShown: false
    property bool firstCameBack: false
    function tickOf(width) { return (900 - width) / 6 }
    Timer {
        id: mover
        interval: 4
        repeat: true
        onTriggered: {
            test.tick++
            page.width = 900 - 6 * test.tick
            if (test.tick === 30) stop()
        }
    }
    Connections {
        target: page
        function onLayoutsChanged() {
            if (mover.running) test.applied.push({ tick: test.tick, width: page.layoutWidth })
            if (page.loaded === test.second) test.secondShown = true
            if (test.secondShown && page.probe("Hi Sam").text !== undefined) test.firstCameBack = true
        }
    }
    Timer { id: swap; interval: 40; onTriggered: page.html = test.second }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the page measures", until: () => page.measured, then: () => { test.applied = []; mover.start() } },
            { what: "the width stops moving and the page settles", until: () => !mover.running && page.layoutWidth === page.width,
              then: () => {
                  test.check(test.applied.length >= 3, "the page showed " + test.applied.length + " layouts while the width moved for 30 frames")
                  // A layout that shows was made for the item's width when its job began: right
                  // after the layout before it came (or the frame after, when its polish ran).
                  let before = 0
                  for (const a of test.applied) {
                      const lag = a.tick - test.tickOf(a.width)
                      test.check(lag <= a.tick - before + 1, "a layout made for the width of frame " + test.tickOf(a.width)
                          + " showed at frame " + a.tick + ", the one before it at frame " + before)
                      before = a.tick
                  }
                  test.check(page.layoutWidth === 720, "the page settled at a layout for " + page.layoutWidth + " px, not 720")
                  test.check(page.fitScale === 1, "the flowing page scaled to " + page.fitScale)
                  test.check(page.ops().every(o => o.op === "unclip" || o.x + o.width <= 721), "the settled page is wider than its item")
                  // The width moves again, and the document changes 40 ms in: no layout of the first
                  // document shows after the second one did.
                  test.tick = 0
                  page.width = 900
                  mover.start()
                  swap.start()
              } },
            { what: "the second document shows at the final width", until: () => !mover.running && test.secondShown && page.layoutWidth === page.width,
              then: () => {
                  test.check(!test.firstCameBack, "a layout of the first document showed after the second one did")
                  test.check(page.probe("Dear Alex").text !== undefined, "the second document is on show")
                  test.check(page.probe("Hi Sam").text === undefined, "the first document is still on show")
                  test.check(page.layoutWidth === 720, "the second document settled at a layout for " + page.layoutWidth + " px, not 720")
              } },
        ]
    }
}
