import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox.Ui
import "support"

// The composer's rich text editor with real keys and clicks: marks on a selection and on the
// next typed text, the toolbar's on states, lists, levels and quotes from keys and from Markdown
// typing, links through Ctrl K, a paste that keeps marks but not fonts or colors, plain text
// paste and mode, the export that loads back the same, and the reply's Formatting button.
Item {
    id: test
    width: 760
    height: 620
    readonly property bool busy: driver.busy
    function check(value, message) { if (!value) console.warn("rich text: " + message) }
    TestEvent { id: input }
    function key(k, modifiers) { input.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function type(text) {
        for (const c of text) {
            if (c === " ") key(Qt.Key_Space)
            else if (c === ".") key(Qt.Key_Period)
            else if (c === "-") key(Qt.Key_Minus)
            else if (c === ">") key(Qt.Key_Greater, Qt.ShiftModifier)
            else if (c >= "0" && c <= "9") key(Qt.Key_0 + Number(c))
            else key(Qt.Key_A + c.charCodeAt(0) - 97)
        }
    }
    function click(item) {
        check(!!item, "a control to click")
        if (item) input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function named(item, name) {
        if (item.objectName === name) return item
        for (const child of item.children ?? []) {
            const hit = named(child, name)
            if (hit) return hit
        }
        return null
    }
    function tool(text) {
        for (const child of bar.children) if (child.text === text) return child
        return null
    }
    // The editor's HTML without the <p> of one paragraph.
    function html() { return area.format.html() }
    // Qt's own HTML of the document: every format it has, also those the export leaves out.
    function qtHtml() { return area.getFormattedText(0, area.length) }

    ColumnLayout {
        width: 520
        spacing: 8
        RichTextArea {
            id: area
            Layout.fillWidth: true
            Layout.preferredHeight: 200
            padding: 8
            wrapMode: TextEdit.Wrap
            font.family: Theme.text.body.font.family
            font.pixelSize: Theme.text.body.font.pixelSize
            color: Theme.fg
        }
        FormatBar { id: bar; editor: area }
        InlineReply { id: reply; Layout.fillWidth: true }
    }
    // A rich text from another program, for the clipboard.
    TextEdit {
        id: source
        visible: false
        textFormat: TextEdit.RichText
        text: "<p><span style=\"font-family:'Times'; font-size:30px; color:#ff0000; background-color:#ffff00\"><b>Big</b> red</span> <a href=\"https://example.com\">site</a></p>"
    }

    StepDriver {
        id: driver
        interval: 30
        steps: [
            { what: "a mark on the selection, and on the next typed text", then: () => {
                  area.forceActiveFocus()
                  area.load("", "Hello world")
                  area.select(0, 5)
                  key(Qt.Key_B, Qt.ControlModifier)
                  check(area.format.bold && html() === "<p><b>Hello</b> world</p>", "Ctrl B bolds the selection: " + html())
                  check(tool("Bold").active, "the Bold button is on")
                  area.cursorPosition = area.length
                  check(!area.format.bold && !tool("Bold").active, "the caret after plain text is not bold")
                  key(Qt.Key_I, Qt.ControlModifier)
                  check(area.format.italic && tool("Italic").active, "Ctrl I with no selection turns italic on for typing")
                  type("x")
                  check(html() === "<p><b>Hello</b> world<i>x</i></p>", "the typed text is italic: " + html())
                  area.undo()
                  check(html() === "<p><b>Hello</b> world</p>", "one undo takes the typed text and its mark: " + html())
                  area.redo()
                  check(html() === "<p><b>Hello</b> world<i>x</i></p>", "redo brings both back: " + html())
              } },
            { what: "the toolbar's marks and Remove formatting", then: () => {
                  area.load("", "Hello world")
                  area.select(6, 11)
                  for (const name of ["Bold", "Underline", "Strikethrough", "Code"]) click(tool(name))
                  check(area.activeFocus, "the buttons leave the focus in the text")
                  check(html() === "<p>Hello <b><u><s><code>world</code></s></u></b></p>", "each button adds its mark: " + html())
                  check(["Bold", "Underline", "Strikethrough", "Code"].every(n => tool(n).active), "each button is on")
                  click(tool("Strikethrough"))
                  check(!tool("Strikethrough").active && html() === "<p>Hello <b><u><code>world</code></u></b></p>", "a second click removes it: " + html())
                  click(tool("Remove formatting"))
                  check(html() === "<p>Hello world</p>" && !tool("Bold").active, "Remove formatting: " + html())
              } },
            { what: "lists and levels from Markdown typing and keys", then: () => {
                  area.load("", "")
                  type("- one")
                  check(area.format.list === "bullet" && tool("Bulleted list").active, "\"- \" starts a bulleted list")
                  key(Qt.Key_Return)
                  type("two")
                  key(Qt.Key_BracketRight, Qt.ControlModifier)
                  key(Qt.Key_Return)
                  key(Qt.Key_Return)
                  check(area.format.list === "bullet", "Enter in an empty nested item moves it one level out")
                  key(Qt.Key_Return)
                  check(area.format.list === "", "Enter in an empty item leaves the list")
                  type("1. first")
                  check(area.format.list === "number", "\"1. \" starts a numbered list")
                  key(Qt.Key_Return)
                  key(Qt.Key_Tab)
                  type("sub")
                  check(html() === "<ul style=\"-qt-list-indent:1;list-style-type:disc\"><li>one<ul style=\"-qt-list-indent:2;list-style-type:circle\">"
                        + "<li>two</li></ul></li></ul><ol style=\"-qt-list-indent:1;list-style-type:decimal\"><li>first<ol style=\"-qt-list-indent:2;"
                        + "list-style-type:lower-alpha\"><li>sub</li></ol></li></ol>", "nested lists: " + html())
                  key(Qt.Key_Tab, Qt.ShiftModifier)
                  key(Qt.Key_Home)
                  key(Qt.Key_Backspace)
                  check(area.format.list === "" && area.activeFocus, "Shift Tab moves out, Backspace at the start leaves the list")
                  key(Qt.Key_7, Qt.ControlModifier | Qt.ShiftModifier)
                  check(area.format.list === "number", "Ctrl Shift 7 makes a numbered list")
                  key(Qt.Key_8, Qt.ControlModifier | Qt.ShiftModifier)
                  check(area.format.list === "bullet", "Ctrl Shift 8 makes it bulleted")
                  key(Qt.Key_8, Qt.ControlModifier | Qt.ShiftModifier)
                  check(area.format.list === "", "Ctrl Shift 8 again removes it")
              } },
            { what: "quotes and paragraph indents", then: () => {
                  area.load("", "")
                  type("> said")
                  check(area.format.quote && tool("Quote").active, "\"> \" starts a quote")
                  check(html() === "<blockquote><p>said</p></blockquote>", "the quote: " + html())
                  check(area.format.quoteBars.length === 1 && area.format.quoteBars[0].height > 10, "the quote has its bar")
                  key(Qt.Key_9, Qt.ControlModifier | Qt.ShiftModifier)
                  check(!area.format.quote && html() === "<p>said</p>", "Ctrl Shift 9 removes it: " + html())
                  click(tool("Increase indent"))
                  click(tool("Increase indent"))
                  check(html() === "<p style=\"-qt-block-indent:2;\">said</p>" && tool("Decrease indent").enabled, "two indents: " + html())
                  key(Qt.Key_BracketLeft, Qt.ControlModifier)
                  check(html() === "<p style=\"-qt-block-indent:1;\">said</p>", "Ctrl [ outdents: " + html())
              } },
            { what: "Ctrl K makes the selection a link", then: () => {
                  area.load("", "see docs")
                  area.select(4, 8)
                  key(Qt.Key_K, Qt.ControlModifier)
              } },
            { what: "the link popover opens on the selection", until: () => area.linkEditor.item?.opened, then: () => {
                  const popover = area.linkEditor.item
                  check(popover.title === "Add link", "a new link: " + popover.title)
                  const address = named(popover.contentItem, "linkAddress")
                  address.text = "javascript:alert(1)"
                  check(popover.url === "" && address.error !== "", "a script address is refused")
                  address.text = "example.com/docs"
                  address.input.forceActiveFocus()
                  key(Qt.Key_Return)
              } },
            { what: "Enter applies the link", until: () => !area.linkEditor.item.visible && area.activeFocus, then: () => {
                  check(html() === "<p>see <a href=\"https://example.com/docs\">docs</a></p>", "the link: " + html())
                  type("x")
                  check(html() === "<p>see <a href=\"https://example.com/docs\">docs</a>x</p>", "text typed after it is not part of it: " + html())
                  area.cursorPosition = 6
                  check(area.format.link === "https://example.com/docs" && tool("Edit link").active, "the caret in the link shows it")
                  key(Qt.Key_K, Qt.ControlModifier)
              } },
            { what: "Ctrl K in a link edits it", until: () => area.linkEditor.item?.opened, then: () => {
                  const popover = area.linkEditor.item
                  check(popover.title === "Edit link", "an existing link: " + popover.title)
                  const remove = popover.footer.find(b => b.text === "Remove link")
                  click(remove)
              } },
            { what: "Remove link keeps the text", until: () => !area.linkEditor.item.visible, then: () => {
                  check(html() === "<p>see docsx</p>", "the link is gone: " + html())
                  // A link with a mark in it is one link, also where its marks change.
                  area.load("<p><a href=\"https://a.example.com\">ab<b>cd</b></a> z</p>", "")
                  area.cursorPosition = 2
                  check(area.format.link === "https://a.example.com" && area.format.linkText() === "abcd", "the whole link: " + area.format.linkText())
                  area.cursorPosition = 4
                  check(area.format.linkText() === "abcd", "at its end too: " + area.format.linkText())
                  area.cursorPosition = 0
                  check(area.format.linkText() === "", "not before it")
              } },
            { what: "a paste keeps marks and links but not fonts, sizes or colors", then: () => {
                  source.selectAll()
                  source.copy()
                  area.load("", "")
                  area.forceActiveFocus()
                  area.cleanHtml = html => html
                  key(Qt.Key_V, Qt.ControlModifier)
                  check(html() === "<p><b>Big</b> red <a href=\"https://example.com\">site</a></p>", "the paste's marks and link: " + html())
                  const qt = qtHtml().replace(/<head>[\s\S]*<\/head>/, "")
                  check(!/Times|30px|#ff0000|#ffff00|font-size/i.test(qt.replace(/<body[^>]*>/, "")), "no foreign font, size or color: " + qt)
                  area.load("", "")
                  key(Qt.Key_V, Qt.ControlModifier | Qt.ShiftModifier)
                  check(html() === "<p>Big red site</p>", "Ctrl Shift V pastes text: " + html())
                  area.cleanHtml = null
                  area.load("", "")
                  key(Qt.Key_V, Qt.ControlModifier)
                  check(html() === "<p>Big red site</p>", "with no cleaner a paste is text: " + html())
                  area.load("", "")
                  area.pasteAttachment = () => true
                  key(Qt.Key_V, Qt.ControlModifier)
                  check(area.length === 0, "clipboard files go first and insert no text")
                  area.pasteAttachment = null
              } },
            { what: "the export loads back the same", then: () => {
                  const html = "<p><b>B</b> <i>i</i> <u>u</u> <s>s</s> <code>c</code> <a href=\"https://example.com\">l</a></p>"
                      + "<ol style=\"-qt-list-indent:1;list-style-type:decimal\"><li>one</li></ol><blockquote><p>q</p></blockquote>"
                      + "<p style=\"-qt-block-indent:1;\">in</p><p style=\"-qt-paragraph-type:empty;\"><br></p><p>&nbsp;&nbsp;two&nbsp; spaces</p>"
                  area.load(html, "")
                  check(test.html() === html, "the same HTML: " + test.html())
                  check(!area.canUndo, "a load is not an undo step")
              } },
            { what: "a list that starts at 3 keeps its number", then: () => {
                  const html = "<ol style=\"-qt-list-indent:1;list-style-type:decimal\"><li>one</li></ol><p>so</p>"
                      + "<ol start=\"3\" style=\"-qt-list-indent:1;list-style-type:decimal\"><li>three</li></ol>"
                  area.load(html, "")
                  check(test.html() === html, "the number is there: " + test.html())
                  area.cursorPosition = area.length
                  key(Qt.Key_Return)
                  type("x")
                  check(test.html() === html.replace("three</li>", "three</li><li>x</li>"), "the next item is of the same list: " + test.html())
              } },
            { what: "plain text mode has no formats", then: () => {
                  area.plainText = true
                  area.load("<p><b>x</b></p>", "plain")
                  check(area.content().html === "" && area.content().text === "plain", "plain mode loads the text")
                  area.selectAll()
                  key(Qt.Key_B, Qt.ControlModifier)
                  area.cursorPosition = area.length
                  type(" - a")
                  check(!/font-weight:700|<li/.test(qtHtml()), "no bold and no list: " + qtHtml())
                  area.plainText = false
              } },
            { what: "the reply's Formatting button shows the bar", then: () => {
                  const toggle = named(reply, "formatToggle")
                  const formatBar = named(reply, "formatBar")
                  check(!reply.formatBarShown && !formatBar.visible && toggle.text === "Formatting", "hidden at first")
                  click(toggle)
                  check(reply.formatBarShown && formatBar.visible && toggle.active, "the button shows it")
                  reply.plainText = true
                  check(!formatBar.visible && !toggle.visible, "plain text has no bar and no button")
                  reply.plainText = false
              } },
        ]
    }
}
