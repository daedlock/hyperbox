import QtQuick
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// Nested tables lay out in time linear in their depth. litehtml measured each table cell at its
// least and its greatest width and then laid it out, each time with the tables inside it again:
// 3^depth layouts. A newsletter with 19 levels held the one layout thread for minutes, and every
// other mail showed its skeleton behind it. At 24 levels that was hours; now it is milliseconds.
Item {
    id: test
    width: 600
    height: 800
    readonly property bool busy: driver.busy

    function check(ok, msg) { if (!ok) console.error("FAIL: " + msg) }
    readonly property int depth: 24
    readonly property string nested: "<table><tr><td>".repeat(depth) + "<span>deep words</span> and more"
        + "</td></tr></table>".repeat(depth)

    MailDocument { id: page; width: 600; defaultFont: Theme.text.body.font }

    StepDriver {
        id: driver
        timeout: 10000
        steps: [
            { what: "a page of nested tables lays out", then: () => {
                page.html = "<!DOCTYPE html><html><body style='margin:0'>" + test.nested + "</body></html>"
            } },
            { what: "the page is measured", until: () => page.measured, then: () => {
                const words = page.probe("deep words")
                check(words.width > 20, "the innermost text is drawn: " + JSON.stringify(words))
            } },
        ]
    }
}
