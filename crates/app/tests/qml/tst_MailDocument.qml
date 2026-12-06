import QtQuick
import QtTest
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// MailDocument, the app's own mail page (docs/adr/0022): a document lays out at the item's width
// in the app's font and measures itself; a page wider than the item scales down to fit; a blocked
// image draws nothing; a link hovers and clicks; text selects by the pointer and by text; a folded
// quote opens on a click of its summary; align=center and cell widths lay out as in browsers.
Item {
    id: test
    width: 600
    height: 800
    readonly property bool busy: driver.busy
    TestEvent { id: input }

    function check(ok, msg) { if (!ok) console.error("FAIL: " + msg) }
    readonly property string look: "--hb-fg:rgb(240 240 240 / 1);--hb-link:rgb(120 120 255 / 1);--hb-hover:rgb(40 40 40 / 1);--hb-muted:rgb(160 160 160 / 1);--hb-pressed:rgb(60 60 60 / 1);--hb-font:\"Geist\", sans-serif;--hb-size:14px;--hb-line:22px;--hb-show:\"… Show quoted text\""
    function doc(body) {
        return "<!DOCTYPE html><html><head><style>:root{" + look + "}html{font:var(--hb-size)/var(--hb-line) var(--hb-font);color:var(--hb-fg)}"
            + "body{margin:0}details{display:block}details.hb-quote>summary{display:inline-block;height:20px;padding:0 8px;border-radius:9999px;background:var(--hb-hover);color:var(--hb-muted);font:500 12px/20px var(--hb-font)}"
            + "details.hb-quote:not([open])>*:not(summary){display:none}details.hb-quote[open]>summary{display:none}"
            + "</style></head><body>" + body + "</body></html>"
    }
    readonly property string plainBody: "<p>The first paragraph of the message, with a <a href='https://example.com/go'>link to follow</a>.</p><p>A second paragraph.</p>"
    readonly property string wideBody: "<table width='900' style='width:900px'><tr><td style='width:900px;background:#333'>A wide table of 900 px.</td></tr></table>"
    readonly property string imageBody: "<p>Before.</p><img src='https://example.com/logo.png' width='120' height='40'><p>After.</p>"
    // A rule with var() and an inline declaration after it; a one-column table with a heading that wraps.
    readonly property string cascadeBody: "<style>td{border-color:var(--hb-hover)}</style><table width='100%' style='max-width:300px;border-collapse:collapse'><tr><td style='border:2px solid #ff0000;padding:4px;font-size:24px'>A long heading that wraps inside the table over several lines of text.</td></tr></table>"
    // A table centered by align=center on its row (not its parent); a nested table whose cell asks
    // for more than its outer table has; a padded table whose max-width holds its border box.
    readonly property string legacyBody: "<table width='100%'><tr align='center'><td><table style='width:300px'><tr><td>Centered block</td></tr></table></td></tr></table>"
        + "<table width='400'><tr><td><table><tr><td width='700' style='background:#0000ff'>Preferred width</td></tr></table></td></tr></table>"
        + "<table width='100%' cellspacing='0' style='max-width:300px;padding:20px;background:#00ff00'><tr><td>Padded table</td></tr></table>"
    readonly property string quoteBody: "<p>The answer.</p><details class=\"hb-quote\" id=\"hb-quote-0\"><summary>… Show quoted text</summary><blockquote>The quoted line one.<br>The quoted line two.</blockquote></details>"

    MailDocument { id: page; width: 600; defaultFont: Theme.text.body.font }
    property url clicked
    property int linksSeen: 0
    Connections {
        target: page
        function onLinkClicked(link) { test.clicked = link }
        function onImageRequested(url) { test.linksSeen++ }
    }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "a page lays out in the app's font", then: () => page.html = test.doc(test.plainBody) },
            { what: "the page is measured", until: () => page.measured, then: () => {
                check(page.pageHeight > 30 && page.pageHeight < 200, "two paragraphs are " + page.pageHeight + " px tall")
                check(page.fitScale === 1, "a narrow page is not scaled: " + page.fitScale)
                const first = page.probe("first paragraph")
                check(first.family === "Geist" && first.pixelSize === 14, "the text is Geist 14, got " + first.family + " " + first.pixelSize)
                const second = page.probe("second paragraph")
                check(second.y > first.y + 22 - 1, "the lines are 22 px apart: " + (second.y - first.y))
                const link = page.probe("link to follow")
                check(link.color !== first.color, "the link has its own color")
                test.hoverAt = Qt.point(link.x + 4, link.y + link.height / 2)
            } },
            { what: "the link hovers", then: () => input.mouseMove(page, test.hoverAt.x, test.hoverAt.y, -1, Qt.NoButton, Qt.NoModifier) },
            { what: "the link is known", until: () => page.hoveredLink.toString() === "https://example.com/go", then: () => {
                input.mouseClick(page, test.hoverAt.x, test.hoverAt.y, Qt.LeftButton, Qt.NoModifier, -1)
            } },
            { what: "the click opens the link", until: () => test.clicked.toString() === "https://example.com/go", then: () => {
                check(page.selectText("second paragraph"), "the words select")
                check(page.selection() === "second paragraph", "the selection reads back: " + JSON.stringify(page.selection()))
                page.clearSelection()
                check(page.selection() === "", "the selection clears")
                const first = page.probe("first paragraph")
                input.mousePress(page, first.x + 2, first.y + first.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                input.mouseMove(page, first.x + 60, first.y + first.height / 2, -1, Qt.LeftButton, Qt.NoModifier)
                input.mouseRelease(page, first.x + 60, first.y + first.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                check(page.selection().length > 2 && "first paragraph of the message".startsWith(page.selection()), "a drag selects from the pressed word: " + JSON.stringify(page.selection()))
                page.html = test.doc(test.wideBody)
            } },
            { what: "a wide page scales to fit", until: () => page.measured && page.fitScale < 1, then: () => {
                check(Math.abs(page.fitScale - 600 / 900) < 0.03, "a 900 px table in 600 px scales to " + page.fitScale)
                check(page.ops().every(o => o.op === "unclip" || o.x + o.width <= 601), "nothing is cut")
                page.html = test.doc(test.imageBody)
            } },
            { what: "a blocked image draws nothing", until: () => page.measured && page.loaded === test.doc(test.imageBody), then: () => {
                check(test.linksSeen === 0, "no remote image is asked for while images are off")
                check(page.ops().filter(o => o.op === "image").length === 0, "no image is drawn")
                const before = page.probe("Before."), after = page.probe("After.")
                check(after.y >= before.y + before.height, "the text after the image sits below the text before it")
                page.html = test.doc(test.quoteBody)
            } },
            { what: "a quote folds behind its summary", until: () => page.measured && page.loaded === test.doc(test.quoteBody), then: () => {
                check(page.probe("quoted line one").text === undefined, "the quote is hidden")
                const pill = page.probe("Show quoted text")
                check(pill.text !== undefined, "the summary shows the label")
                test.hoverAt = Qt.point(pill.x + 4, pill.y + pill.height / 2)
                input.mouseClick(page, test.hoverAt.x, test.hoverAt.y, Qt.LeftButton, Qt.NoModifier, -1)
            } },
            { what: "the quote opens", until: () => page.probe("quoted line one").text !== undefined, then: () => {
                check(page.probe("Show quoted text").text === undefined, "the summary goes once open")
                page.html = test.doc(test.cascadeBody)
            } },
            { what: "the cascade keeps its order and a table its max-width", until: () => page.measured && page.loaded === test.doc(test.cascadeBody), then: () => {
                const fills = page.ops().filter(o => o.op === "fill")
                const red = fills.filter(o => o.color.r > 0.9 && o.color.g < 0.1)
                check(red.length > 0, "the inline red border draws, not the var() rule's gray")
                check(red.every(o => o.width <= 301), "a table with a wrapped heading keeps its 300 px max-width: " + JSON.stringify(red.map(o => o.width)))
            
                page.html = test.doc(test.legacyBody)
            } },
            { what: "align=center centers a block below it; a cell's width gives way", until: () => page.measured && page.loaded === test.doc(test.legacyBody), then: () => {
                const block = page.probe("Centered block")
                check(block.x >= 150 && block.x < 160, "a 300 px table under <tr align=center> starts near 150: " + block.x)
                check(page.fitScale === 1, "a <td width=700> in a 400 px table does not widen the page: " + page.fitScale)
                const blue = page.ops().filter(o => o.op === "fill" && o.color.b > 0.9 && o.color.r < 0.1)
                check(blue.length > 0 && blue.every(o => o.x + o.width <= 401), "the nested table stays inside 400 px: " + JSON.stringify(blue.map(o => o.x + o.width)))
                const green = page.ops().filter(o => o.op === "fill" && o.color.g > 0.9 && o.color.r < 0.1)
                check(green.length > 0 && green.every(o => Math.abs(o.width - 300) < 1), "a padded table's max-width is its border box: " + JSON.stringify(green.map(o => o.width)))
            } },
        ]
    }
    property point hoverAt
}
