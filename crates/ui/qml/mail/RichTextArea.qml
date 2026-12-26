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
// Images are the composition's own (`insertImage`): a click on one, or the Menu key or Shift F10
// beside it, opens its menu: Small, Best fit, Original size and Delete.
// In plain text mode (`plainText`) there are no formats and every paste is text.
T.TextArea {
    id: area

    property bool plainText: false
    // Clipboard HTML → HTML with only the editor's formats. With none, a paste is plain text.
    property var cleanHtml: null
    // Returns true only when clipboard file URLs or an image were consumed.
    property var pasteAttachment: null
    // A list over the text that takes some keys first (SnippetPicker): takes(event) says whether
    // it wants the key, press(event) runs it.
    property QtObject keyHandler: null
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
    // Whether an image file goes in the text: the types every mail program shows inline. In
    // plain text mode, and for other files, it is attached.
    function takesImage(url) { return !plainText && /\.(png|jpe?g|gif|webp)$/i.test(String(url)) }
    // Image `id` from `file` (a local file URL) at `position` (the caret when left out).
    function insertImage(id, file, position) {
        formatter.addImage(id, file)
        cursorPosition = formatter.insertImage(id, position ?? cursorPosition)
    }
    // The image whose box holds `x`, `y` (editor pixels), as formatter.imageAt gives it, or null.
    function imageAtPoint(x, y) {
        const at = positionAt(x, y)
        for (const position of [at, at - 1]) {
            const image = formatter.imageAt(position)
            if (image.id === undefined) continue
            const left = leftPadding + image.x, top = topPadding + image.y
            if (x >= left && x <= left + image.width && y >= top && y <= top + image.height) return image
        }
        return null
    }
    // The image beside the caret, or null.
    function imageAtCaret() {
        for (const position of [cursorPosition, cursorPosition - 1]) {
            const image = formatter.imageAt(position)
            if (image.id !== undefined) return image
        }
        return null
    }
    // The image the menu is for, while it is open.
    property var imageTarget: null
    readonly property alias imageMenu: imageMenuLoader
    function openImageMenu(image, fromKeyboard) {
        imageTarget = image
        imageMenuLoader.active = true
        const menu = imageMenuLoader.item
        if (fromKeyboard) menu.popupFromKeyboard(imageMark)
        else menu.popup(imageMark, 0, imageMark.height + Theme.space1)
    }
    // The menu's image is still where it was: the text can change while the menu is open.
    function targetHolds() {
        return !!imageTarget && formatter.imageAt(imageTarget.position).id === imageTarget.id
    }
    function sizeImage(size) {
        if (!targetHolds()) return
        formatter.setImageSize(imageTarget.position, size)
        imageTarget = formatter.imageAt(imageTarget.position)
    }
    function deleteImage() {
        if (!targetHolds()) return
        formatter.removeImage(imageTarget.position)
        cursorPosition = Math.min(imageTarget.position, length)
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
    // Qt keeps that promise only after a click or a caret set from here: a new TextEdit takes its caret
    // for a mark of the focus, and drops a selection made with the keys when the focus leaves.
    Component.onCompleted: deselect()

    RichTextFormatter {
        id: formatter
        document: area.textDocument
        cursorPosition: area.cursorPosition
        selectionStart: area.selectionStart
        selectionEnd: area.selectionEnd
        linkColor: Theme.accent
        codeFamily: Theme.fontMono
    }

    // The keys of the formats (the keymap's editor.*). Paste and Tab are the text keys.
    function action(event) {
        const mods = event.modifiers & ~Qt.KeypadModifier
        const key = event.key
        if (Keymap.matches("editor.pasteAsText", event)) return () => paste(true)
        if (event.matches(StandardKey.Paste)) return () => paste(false)
        if (key === Qt.Key_Tab && mods === 0) return () => { if (plainText || !formatter.tabInList(false)) nextItemInFocusChain(true).forceActiveFocus(Qt.TabFocusReason) }
        if (key === Qt.Key_Backtab || (key === Qt.Key_Tab && mods === Qt.ShiftModifier)) return () => { if (plainText || !formatter.tabInList(true)) nextItemInFocusChain(false).forceActiveFocus(Qt.BacktabFocusReason) }
        if (plainText) return null
        if (Keymap.matches("editor.bold", event)) return () => formatter.toggleBold()
        if (Keymap.matches("editor.italic", event)) return () => formatter.toggleItalic()
        if (Keymap.matches("editor.underline", event)) return () => formatter.toggleUnderline()
        if (Keymap.matches("editor.strikethrough", event)) return () => formatter.toggleStrike()
        if (Keymap.matches("editor.numberedList", event)) return () => formatter.toggleList("number")
        if (Keymap.matches("editor.bulletedList", event)) return () => formatter.toggleList("bullet")
        if (Keymap.matches("editor.quote", event)) return () => formatter.toggleQuote()
        if (Keymap.matches("editor.code", event)) return () => formatter.toggleCode()
        if (Keymap.matches("editor.link", event)) return () => editLink()
        if (Keymap.matches("editor.clearFormatting", event)) return () => formatter.clearFormatting()
        if (Keymap.matches("editor.indent", event)) return () => formatter.indent()
        if (Keymap.matches("editor.outdent", event)) return () => formatter.outdent()
        return null
    }
    // These keys are the editor's while it has the focus: Ctrl K opens the link editor here, not
    // the command palette.
    Keys.onShortcutOverride: event => event.accepted = action(event) !== null || (keyHandler?.takes(event) ?? false)
    Keys.onPressed: event => {
        if (keyHandler?.takes(event)) {
            keyHandler.press(event)
            event.accepted = true
            return
        }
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

    TapHandler {
        enabled: !area.plainText
        onTapped: point => {
            const image = area.imageAtPoint(point.position.x, point.position.y)
            if (image) area.openImageMenu(image, false)
        }
    }
    Shortcut {
        sequences: ["Menu", "Shift+F10"]
        enabled: !area.plainText && area.activeFocus && area.imageAtCaret() !== null
        onActivated: area.openImageMenu(area.imageAtCaret(), true)
    }
    // The image of the open menu: a 2 px accent ring around it, and where the menu opens.
    Rectangle {
        id: imageMark
        visible: !!area.imageTarget && !!imageMenuLoader.item && imageMenuLoader.item.visible
        x: area.leftPadding + (area.imageTarget?.x ?? 0) - 2
        y: area.topPadding + (area.imageTarget?.y ?? 0) - 2
        width: (area.imageTarget?.width ?? 0) + 4
        height: (area.imageTarget?.height ?? 0) + 4
        radius: Theme.radiusXs
        color: "transparent"
        border.width: 2
        border.color: Theme.accent
    }
    // Made on first use: most drafts have no image menu open.
    Loader {
        id: imageMenuLoader
        active: false
        sourceComponent: Menu {
            id: imageMenu
            objectName: "imageMenu"
            implicitWidth: 200
            readonly property string size: area.imageTarget?.size ?? ""
            onClosed: area.forceActiveFocus(Qt.PopupFocusReason)
            MenuItem {
                objectName: "imageSmall"
                text: qsTr("Small")
                checkable: true
                checked: imageMenu.size === "small"
                // A click toggles the check: it follows the image again.
                onTriggered: {
                    checked = Qt.binding(() => imageMenu.size === "small")
                    area.sizeImage("small")
                }
            }
            MenuItem {
                objectName: "imageFit"
                text: qsTr("Best fit")
                checkable: true
                checked: imageMenu.size === "fit"
                // A click toggles the check: it follows the image again.
                onTriggered: {
                    checked = Qt.binding(() => imageMenu.size === "fit")
                    area.sizeImage("fit")
                }
            }
            MenuItem {
                objectName: "imageOriginal"
                text: qsTr("Original size")
                checkable: true
                checked: imageMenu.size === "original"
                // A click toggles the check: it follows the image again.
                onTriggered: {
                    checked = Qt.binding(() => imageMenu.size === "original")
                    area.sizeImage("original")
                }
            }
            MenuSeparator {}
            MenuItem {
                objectName: "imageDelete"
                text: qsTr("Delete")
                icon.name: "trash"
                danger: true
                onTriggered: area.deleteImage()
            }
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
