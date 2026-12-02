import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The message body of the composer (the sheet and the inline reply): rich text with only the
// formats a mail keeps. The host sets the font, padding and caret, as for any TextArea.
//     RichTextArea {
//         cleanHtml: html => Composer.cleanHtml(html)   // a paste keeps its formats
//         pasteAttachment: () => …                       // clipboard files become attachments
//     }
// Keys: Ctrl B, I, U, Ctrl Shift X (strikethrough), Ctrl E (code), Ctrl K (link), Ctrl \ (remove
// formatting), Ctrl Shift 7 and 8 (numbered and bulleted list), Ctrl Shift 9 (quote), Ctrl ] and
// Ctrl [ (indent, outdent; Tab and Shift Tab in a list). At the start of a line, "- " or "* "
// starts a bulleted list, "1. " a numbered list and "> " a quote. Ctrl V pastes with the formats
// the editor has; Ctrl Shift V pastes plain text. Tab elsewhere leaves the body, as in a browser.
// In plain text mode (`plainText`) there are no formats and every paste is text.
T.TextArea {
    id: area

    property bool plainText: false
    // Clipboard HTML → HTML with only the editor's formats. With none, a paste is plain text.
    property var cleanHtml: null
    // Returns true only when clipboard file URLs or an image were consumed.
    property var pasteAttachment: null
    readonly property alias format: formatter
    readonly property alias linkEditor: linkLoader

    // The text and, unless in plain text mode, the HTML (RichTextFormatter.html).
    function content() {
        return { text: getText(0, length).replace(/[\u2028\u2029]/g, "\n"), html: plainText ? "" : formatter.html() }
    }
    // Shows `html` (the editor's HTML), else plain `text`, with the caret at the end.
    function load(html, text) {
        if (html && !plainText) formatter.load(html)
        else formatter.loadPlain(text ?? "")
        cursorPosition = length
    }
    // Puts plain `text` at the selection; in rich text its web links stay links.
    function insertText(text) {
        forceActiveFocus(Qt.OtherFocusReason)
        replaceText(selectionStart, selectionEnd, text)
    }
    // Replaces `start`..`end` with plain `text`: a block that changes as it is made (Share times).
    function replaceText(start, end, text) {
        if (plainText) {
            cursorPosition = formatter.insertPlain(text, start, end)
            return
        }
        const escape = t => t.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;")
        const html = escape(text).replace(/https?:\/\/[^\s<]+/g, url => `<a href="${url}">${url}</a>`).replace(/\n/g, "<br>")
        cursorPosition = formatter.insertHtml(html, start, end)
    }
    function paste(asText) {
        if (pasteAttachment && pasteAttachment()) return
        const from = selectionStart, to = selectionEnd
        const html = asText || plainText || !cleanHtml ? "" : formatter.clipboardHtml()
        if (html) {
            cursorPosition = formatter.insertHtml(cleanHtml(html), from, to)
            return
        }
        const text = formatter.clipboardText()
        if (text) cursorPosition = formatter.insertPlain(text, from, to)
    }
    // Ctrl K: the link popover at the caret, for the selection or the link under the caret.
    function editLink() {
        if (plainText) return
        linkLoader.active = true
        linkLoader.item.openAt(formatter.linkText(), formatter.link)
    }

    textFormat: TextEdit.RichText
    // The selection stays while a toolbar button or the link popover has the pointer or focus.
    persistentSelection: true

    RichTextFormatter {
        id: formatter
        document: area.textDocument
        cursorPosition: area.cursorPosition
        selectionStart: area.selectionStart
        selectionEnd: area.selectionEnd
        linkColor: Theme.accent
        codeFamily: Theme.fontMono
    }

    // The keys of the formats, by what they do; the shortcut sheet and the toolbar's tooltips
    // name them the same way.
    function action(event) {
        const mods = event.modifiers & ~Qt.KeypadModifier
        const ctrl = Qt.ControlModifier, shift = Qt.ShiftModifier
        const key = event.key
        if (event.matches(StandardKey.Paste)) return () => paste(false)
        if (mods === (ctrl | shift) && key === Qt.Key_V) return () => paste(true)
        if (key === Qt.Key_Tab && mods === 0) return () => { if (plainText || !formatter.tabInList(false)) nextItemInFocusChain(true).forceActiveFocus(Qt.TabFocusReason) }
        if (key === Qt.Key_Backtab || (key === Qt.Key_Tab && mods === shift)) return () => { if (plainText || !formatter.tabInList(true)) nextItemInFocusChain(false).forceActiveFocus(Qt.BacktabFocusReason) }
        if (plainText) return null
        if (event.matches(StandardKey.Bold)) return () => formatter.toggleBold()
        if (event.matches(StandardKey.Italic)) return () => formatter.toggleItalic()
        if (event.matches(StandardKey.Underline)) return () => formatter.toggleUnderline()
        if (mods === (ctrl | shift)) {
            if (key === Qt.Key_X) return () => formatter.toggleStrike()
            if (key === Qt.Key_7 || key === Qt.Key_Ampersand) return () => formatter.toggleList("number")
            if (key === Qt.Key_8 || key === Qt.Key_Asterisk) return () => formatter.toggleList("bullet")
            if (key === Qt.Key_9 || key === Qt.Key_ParenLeft) return () => formatter.toggleQuote()
        }
        if (mods === ctrl) {
            if (key === Qt.Key_E) return () => formatter.toggleCode()
            if (key === Qt.Key_K) return () => editLink()
            if (key === Qt.Key_Backslash) return () => formatter.clearFormatting()
            if (key === Qt.Key_BracketRight) return () => formatter.indent()
            if (key === Qt.Key_BracketLeft) return () => formatter.outdent()
        }
        return null
    }
    // These keys are the editor's while it has the focus: Ctrl K opens the link editor here, not
    // the command palette.
    Keys.onShortcutOverride: event => event.accepted = action(event) !== null
    Keys.onPressed: event => {
        const run = action(event)
        if (run) {
            run()
            event.accepted = true
            return
        }
        if (plainText) return
        if (event.key === Qt.Key_Space && event.modifiers === Qt.NoModifier && formatter.lineShortcut()) {
            event.accepted = true
            return
        }
        // Typed text that a mark waits for goes in with it, so one undo takes both.
        if (formatter.pending && event.text.length > 0 && event.text >= " "
                && !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))) {
            cursorPosition = formatter.typePending(event.text)
            event.accepted = true
            return
        }
        if (event.modifiers !== Qt.NoModifier) return
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) event.accepted = formatter.leaveEmptyBlock()
        else if (event.key === Qt.Key_Backspace) event.accepted = formatter.backspaceAtStart()
    }

    // The quote blocks' bars, 2 px in line-strong at the block's left edge.
    Repeater {
        model: formatter.quoteBars
        delegate: Rectangle {
            required property var modelData
            x: area.leftPadding
            y: area.topPadding + modelData.y
            width: 2
            height: modelData.height
            radius: 1
            color: Theme.lineStrong
        }
    }

    // Where the link popover opens: under the caret. Focus that comes back to it goes to the text.
    Item {
        id: caretMark
        x: area.cursorRectangle.x
        y: area.cursorRectangle.y
        width: 1
        height: area.cursorRectangle.height
        onActiveFocusChanged: if (activeFocus) area.forceActiveFocus(Qt.PopupFocusReason)
    }
    Loader {
        id: linkLoader
        active: false
        sourceComponent: LinkPopover {
            anchor: caretMark
            onApplied: (text, url) => area.cursorPosition = formatter.setLink(text, url)
            onRemoved: formatter.removeLink()
        }
    }
}
