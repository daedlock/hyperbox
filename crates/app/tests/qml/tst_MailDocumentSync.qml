import QtQuick
import QtTest
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// The scene graph's sync runs with the GUI thread blocked: a page's text is shaped in the layout
// thread, and the sync only turns ready glyph runs into nodes. A page of 700 runs shaped during
// the sync held the GUI thread for 70 ms. Selection, probes and hit tests read the same runs.
Item {
    id: test
    width: 600
    height: 800
    readonly property bool busy: driver.busy
    TestEvent { id: input }

    function check(ok, msg) { if (!ok) console.error("FAIL: " + msg) }
    function doc(body) {
        return "<!DOCTYPE html><html><head><style>html{font:14px/22px Geist,sans-serif;color:#eee}body{margin:0}</style></head><body>" + body + "</body></html>"
    }
    readonly property string longBody: Array(350).fill("<p>A line of the newsletter, <b>bold words</b> and plain ones.</p>").join("")
        + "<p dir='rtl'>كلمة أولى ثم كلمة ثانية</p>"

    MailDocument { id: page; width: 600; defaultFont: Theme.text.body.font }

    StepDriver {
        id: driver
        timeout: 15000
        steps: [
            { what: "a long page lays out", then: () => page.html = test.doc(test.longBody) },
            { what: "the page is measured and drawn", until: () => page.measured && page.syncs > 0, then: () => {
                check(page.textRuns() >= 700, "the page has 700 text runs, got " + page.textRuns())
                check(page.shapedInSync === 0, "the sync shaped no text, got " + page.shapedInSync)
                const bold = page.probe("bold words")
                check(bold.width > 20 && bold.weight > 500, "a probe reads the shaped run: " + JSON.stringify(bold))
                const rtl = page.probe("ثانية")
                const first = page.probe("أولى")
                check(rtl.x < first.x, "a right-to-left run reads from its right end")
                input.mousePress(page, bold.x + 2, bold.y + bold.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                input.mouseMove(page, bold.x + bold.width - 2, bold.y + bold.height / 2, -1, Qt.LeftButton, Qt.NoModifier)
                input.mouseRelease(page, bold.x + bold.width - 2, bold.y + bold.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                check(page.selection() === "bold words" || page.selection() === "bold word", "a drag selects by the shaped glyphs: " + JSON.stringify(page.selection()))
            } },
            { what: "a selection redraws without shaping", until: () => page.syncs > 1, then: () => {
                check(page.shapedInSync === 0, "the redraw shaped no text, got " + page.shapedInSync)
            } },
        ]
    }
}
