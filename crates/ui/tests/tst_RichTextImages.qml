import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// The composer's images with real clicks and keys: an image goes in at the caret at Best fit, a
// click on it opens its menu, Small, Original size and Delete change it (one undo each), the Menu
// key beside it opens the same menu, the export keeps only `cid:` images with their size, and an
// unfolded quote goes after the text in lines of its own, as one undo step.
Item {
    id: test
    width: 560
    height: 600
    readonly property bool busy: driver.busy
    readonly property string id: "one@hyperbox.email"
    readonly property url wide: Qt.resolvedUrl("fixtures/wide-image.png")
    function check(value, message) { if (!value) console.warn("images: " + message) }
    TestEvent { id: input }
    function key(k, modifiers) { input.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function html() { return area.format.html() }
    function image() { return area.format.imageAt(2) }
    function menu() { return area.imageMenu.item }
    // Clicks the middle of the image's box.
    function clickImage() {
        const box = image()
        input.mouseClick(area, area.leftPadding + box.x + box.width / 2, area.topPadding + box.y + box.height / 2,
                         Qt.LeftButton, Qt.NoModifier, -1)
    }
    function choose(index) {
        const item = menu().itemAt(index)
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }

    // Text changes: a decoded image is not one (a draft would save again).
    property int edits: 0
    property int editsBeforeDecode: -1
    RichTextArea {
        id: area
        onTextChanged: test.edits++
        x: 20; y: 20
        width: 520
        height: 400
        padding: 8
        wrapMode: TextEdit.Wrap
        font.family: Theme.text.body.font.family
        font.pixelSize: Theme.text.body.font.pixelSize
        color: Theme.fg
    }

    StepDriver {
        id: driver
        interval: 30
        steps: [
            { what: "an image goes in at the caret, Best fit", then: () => {
                  area.forceActiveFocus()
                  area.load("", "Hi there")
                  area.insertImage(test.id, test.wide, 2)
                  test.editsBeforeDecode = test.edits
                  check(area.cursorPosition === 3, "the caret goes after it: " + area.cursorPosition)
                  check(JSON.stringify(area.format.imageIds()) === JSON.stringify([test.id]), "one image: " + area.format.imageIds())
                  check(html() === "<p>Hi<img src=\"cid:" + test.id + "\" style=\"max-width:100%\"> there</p>", "Best fit in the export: " + html())
              } },
            { what: "the image shows as wide as the text once decoded", until: () => image().width > 100, then: () => {
                  check(Math.abs(image().width - (area.width - 16)) <= 1, "Best fit takes the text width: " + image().width)
                  check(test.edits === test.editsBeforeDecode, "the decode is not a text change: " + (test.edits - test.editsBeforeDecode))
                  clickImage()
              } },
            { what: "a click opens the image menu", until: () => menu()?.opened, then: () => {
                  check(menu().itemAt(1).checked && !menu().itemAt(0).checked, "Best fit is checked")
                  choose(0)
              } },
            { what: "Small makes it at most 240 px wide", until: () => !menu().visible, then: () => {
                  check(html().includes("style=\"max-width:240px\""), "Small in the export: " + html())
                  check(Math.round(image().width) === 240, "240 px: " + image().width)
                  check(area.activeFocus, "the focus goes back to the text")
                  area.undo()
                  check(html().includes("style=\"max-width:100%\""), "one undo takes the size back: " + html())
                  area.redo()
                  clickImage()
              } },
            { what: "the menu shows Small checked", until: () => menu()?.opened, then: () => {
                  check(menu().itemAt(0).checked && !menu().itemAt(1).checked, "Small is checked")
                  choose(2)
              } },
            { what: "Original size has no limit in the mail and fits the editor", until: () => !menu().visible, then: () => {
                  check(html() === "<p>Hi<img src=\"cid:" + test.id + "\"> there</p>", "Original size in the export: " + html())
                  check(image().width <= area.width - 16 + 1, "never wider than the text: " + image().width)
                  area.cursorPosition = 3
                  key(Qt.Key_F10, Qt.ShiftModifier)
              } },
            { what: "Shift F10 beside the image opens its menu", until: () => menu()?.opened, then: () => choose(4) },
            { what: "Delete removes the image", until: () => !menu().visible, then: () => {
                  check(area.format.imageIds().length === 0 && html() === "<p>Hi there</p>", "the image is gone: " + html())
                  area.undo()
                  check(area.format.imageIds().length === 1, "undo brings it back")
              } },
            { what: "only cid images load, with their size", then: () => {
                  area.load("<p>a<img src=\"cid:" + test.id + "\" style=\"max-width:240px\"><img src=\"https://tracker.example.com/p.gif\">"
                            + "<img src=\"data:image/png;base64,AAAA\">b</p>", "")
                  check(html() === "<p>a<img src=\"cid:" + test.id + "\" style=\"max-width:240px\">b</p>", "the other images go: " + html())
              } },
            { what: "a quote goes after the text in lines of its own, as one undo step", then: () => {
                  area.load("<ul><li>Reply</li></ul>", "")
                  const before = html()
                  const at = area.format.appendHtml("<p>On Tue, Lina wrote:</p><blockquote><p>Lunch?</p></blockquote>")
                  check(html() === "<ul style=\"-qt-list-indent:1;list-style-type:disc\"><li>Reply</li></ul>"
                        + "<p style=\"-qt-paragraph-type:empty;\"><br></p><p>On Tue, Lina wrote:</p><blockquote><p>Lunch?</p></blockquote>",
                        "an empty line, then the quote, outside the list: " + html())
                  check(area.getText(at, at + 4) === "On T", "it starts at the returned position: " + at)
                  area.undo()
                  check(html() === before, "one undo takes all of it: " + html())
                  area.load("", "")
                  area.format.appendHtml("<p>Fwd</p>")
                  check(html() === "<p>Fwd</p>", "an empty text gets no empty line: " + html())
                  area.load("", "")
                  area.format.appendHtml("<p>On Tue, Lina wrote:</p><blockquote><p>Lunch?</p><p style=\"-qt-paragraph-type:empty;\"><br></p><p>At noon</p></blockquote>")
                  check(html() === "<p>On Tue, Lina wrote:</p><blockquote><p>Lunch?</p><p style=\"-qt-paragraph-type:empty;\"><br></p><p>At noon</p></blockquote>",
                        "every paragraph of a quote stays in it: " + html())
              } },
            { what: "one bar for the whole quote", until: () => area.format.quoteBars.length === 1 && area.format.quoteBars[0].height > 50 }
        ]
    }
}
