import QtQuick
import QtTest
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// MailDocument, the app's own mail page (docs/adr/0022): a document lays out at the item's width
// in the app's font and measures itself; a page wider than the item scales down to fit; a blocked
// image draws nothing; a link hovers and clicks; text selects by the pointer and by text; a folded
// quote opens on a click of its summary; align=center and cell widths lay out as in browsers; a
// right-to-left block starts its lines, blocks and columns at the right; empty blocks, keyword
// font sizes and the root's padding lay out as in browsers; a word wider than its line breaks
// inside (overflow-wrap, word-break), a right-to-left list keeps its bullets at the right, a
// missing `cid:` image shows its alt text, and a font list with no font to be had reads in the
// browser's standard font.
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
    // A block made right-to-left by its style, a cell that inherits its table's centering, a
    // justified paragraph, blocks and a table narrower than their right-to-left container.
    readonly property string rtlBody: "<div style='direction:rtl'>Start aligned</div>"
        + "<table width='100%' style='text-align:center' cellspacing='0'><tr><td dir='rtl' style='padding:0'>Centered cell</td></tr></table>"
        + "<div dir='rtl' style='width:300px'>كلمة أولى</div>"
        + "<div dir='rtl' style='text-align:justify;width:300px'>one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen</div>"
        + "<div dir='rtl'><div style='width:200px;background:#ff0000'>Right block</div></div>"
        + "<div dir='rtl' style='width:400px'><div style='width:200px;margin-left:20px;margin-right:30px;background:#00ff00'>Set margins</div></div>"
        + "<div dir='rtl'><table cellpadding='0' cellspacing='0'><tr><td style='width:80px'>First</td><td style='width:120px'>Second</td></tr></table></div>"
    // A root with padding; an empty paragraph between two others; <font size=4>; a line that holds
    // only a <br> in a larger font.
    readonly property string boxBody: "<style>html{width:100%;box-sizing:border-box;padding:16px}</style><div style='background:#0000ff'>Padded root</div>"
        + "<p>Para one</p><p></p><p>Para two</p>"
        + "<p><font size='4'>Large text</font></p>"
        + "<div>Before break</div><div style='line-height:1.15'><font size='4'><br></font></div><div>After break</div>"
    // A word wider than its 200 px line under the page's overflow-wrap: break-word; one that may
    // break anywhere; one that may not break; an unbreakable word in a cell (the table widens, as
    // in browsers); a right-to-left list; a cid: image with alt text; a font list with no font.
    readonly property string longWord: "averyveryverylongwordwithoutanybreakopportunityatallxxxxxxxxxx"
    readonly property string wrapBody: "<style>body{overflow-wrap:break-word}</style><div style='width:200px'>" + "a".repeat(60) + "</div>"
        + "<div style='width:200px;word-break:break-all'>Short text then " + longWord + " end.</div>"
        + "<div style='width:200px;overflow-wrap:normal'>Short text then " + longWord + " end.</div>"
        + "<table style='width:300px' cellpadding='0' cellspacing='0'><tr><td style='background:#ff0000'>" + "_".repeat(60) + "</td></tr></table>"
        + "<ul dir='rtl' style='width:300px'><li>واحد</li></ul>"
        + "<p>Before <img src='cid:logo@example.com' alt='Company logo' width='120' height='40'> after.</p>"
        + "<p style=\"font-family:'Open Sans', 'Hyperbox No Such Font'\">Standard font</p>"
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
                page.html = test.doc(test.rtlBody)
            } },
            { what: "a right-to-left block starts at the right", until: () => page.measured && page.loaded === test.doc(test.rtlBody), then: () => {
                const right = text => { const t = page.probe(text); return t.x + t.width }
                check(Math.abs(right("Start aligned") - 600) < 2, "direction:rtl alone aligns the line at the right: " + right("Start aligned"))
                const cell = page.probe("Centered cell")
                check(Math.abs(cell.x + cell.width / 2 - 300) < 3, "a dir=rtl cell keeps its table's centering: " + (cell.x + cell.width / 2))
                check(Math.abs(right("كلمة") - 300) < 2, "the first word of a right-to-left line is at the right: " + right("كلمة"))
                const justified = page.ops().filter(o => o.op === "text" && o.text.startsWith("one two"))
                check(justified.length === 1 && Math.abs(justified[0].x) < 1 && Math.abs(justified[0].width - 300) < 1, "a justified right-to-left line fills its width: " + JSON.stringify(justified.map(o => [o.x, o.width])))
                check(Math.abs(right("seventeen") - 300) < 1, "the last line is not justified and starts at the right: " + right("seventeen"))
                const red = page.ops().filter(o => o.op === "fill" && o.color.r > 0.9 && o.color.g < 0.1)
                check(red.length > 0 && red.every(o => Math.abs(o.x - 400) < 1), "a 200 px block in a right-to-left block sits at the right: " + JSON.stringify(red.map(o => o.x)))
                const green = page.ops().filter(o => o.op === "fill" && o.color.g > 0.9 && o.color.r < 0.1)
                check(green.length > 0 && green.every(o => Math.abs(o.x - 170) < 1), "with both margins set, margin-left gives (CSS 2.1 10.3.3): " + JSON.stringify(green.map(o => o.x)))
                const first = page.probe("First"), second = page.probe("Second")
                check(first.x >= 520 && second.x >= 400 && second.x < 520, "an auto table in a right-to-left block sits at the right with its columns mirrored: " + first.x + ", " + second.x)
                page.html = test.doc(test.boxBody)
            } },
            { what: "the root's padding, empty blocks, keyword sizes and a break line lay out as in browsers", until: () => page.measured && page.loaded === test.doc(test.boxBody), then: () => {
                const blue = page.ops().filter(o => o.op === "fill" && o.color.b > 0.9 && o.color.r < 0.1)
                check(blue.length > 0 && blue.every(o => Math.abs(o.x - 16) < 1 && Math.abs(o.width - 568) < 1), "the root's padding comes off its width once: " + JSON.stringify(blue.map(o => [o.x, o.width])))
                const gap = page.probe("Para two").y - page.probe("Para one").y
                check(Math.abs(gap - 36) < 1, "an empty paragraph collapses its margins with its neighbours: " + gap)
                check(page.probe("Large text").pixelSize === 18, "<font size=4> is 18 px: " + page.probe("Large text").pixelSize)
                const line = page.probe("After break").y - page.probe("Before break").y - 22
                check(Math.abs(line - 20.7) < 1, "a line of one <br> in an 18 px font with line-height 1.15 is 20.7 px: " + line)
                page.html = test.doc(test.wrapBody)
            } },
            { what: "a long word breaks inside its line; a right-to-left list, a missing image's alt text and the standard font", until: () => page.measured && page.loaded === test.doc(test.wrapBody), then: () => {
                const texts = page.ops().filter(o => o.op === "text")
                const parts = texts.filter(o => o.text.startsWith("aaaa"))
                check(parts.length >= 2 && parts.every(o => o.x + o.width <= 201), "a 60-letter word breaks into lines of at most 200 px: " + JSON.stringify(parts.map(o => [o.x, o.width])))
                check(parts.length >= 2 && parts[1].y > parts[0].y, "the parts of the word sit on lines of their own")
                const anywhere = texts.find(o => /then averyvery/.test(o.text))
                check(anywhere !== undefined && anywhere.x + anywhere.width <= 201, "word-break: break-all fills the line before it breaks: " + (anywhere ? anywhere.text + " " + (anywhere.x + anywhere.width) : "no run"))
                const whole = texts.find(o => o.text.startsWith(test.longWord))
                check(whole !== undefined && whole.width > 300, "overflow-wrap: normal keeps the word whole, so it overflows: " + (whole ? whole.width : "no run"))
                const red = page.ops().filter(o => o.op === "fill" && o.color.r > 0.9 && o.color.g < 0.1)
                check(red.length === 1 && red[0].width > 350, "an unbreakable word widens its 300 px table to the word's width: " + JSON.stringify(red.map(o => o.width)))
                const bullet = page.ops().filter(o => o.op === "fill" && o.width < 8 && o.height < 8)
                check(bullet.length === 1 && bullet[0].x >= 300, "the bullet of a right-to-left list sits at the right of its item: " + JSON.stringify(bullet.map(o => o.x)))
                const alt = page.probe("Company logo"), before = page.probe("Before")
                check(alt.text !== undefined && Math.abs(alt.y - before.y) < 1 && alt.x > before.x, "a cid: image without data shows its alt text in its line: " + JSON.stringify([alt.x, alt.y, before.y]))
                const standard = page.probe("Standard font").family
                check(standard === "Times New Roman" || standard === "Liberation Serif", "a font list with no font to be had reads in the standard serif: " + standard)
            } },
        ]
    }
    property point hoverAt
}
