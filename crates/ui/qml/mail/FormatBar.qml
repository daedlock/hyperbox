import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The composer's formatting buttons for a RichTextArea, in groups: marks, lists and levels,
// quote, link and code, remove formatting. A button is on while the caret or the whole selection
// has its format. The buttons never take the focus from the text: the keys are in the tooltips.
//     FormatBar { editor: body }
RowLayout {
    id: bar

    required property RichTextArea editor
    readonly property RichTextFormatter format: editor.format

    spacing: 2

    component Tool: IconButton {
        size: "sm"
        onCard: true
        focusPolicy: Qt.NoFocus
    }
    component Gap: Rectangle {
        Layout.leftMargin: 4
        Layout.rightMargin: 4
        implicitWidth: 1
        implicitHeight: 16
        color: Theme.line
    }

    Tool { icon.name: "bold"; text: qsTr("Bold"); kbd: Keymap.hint("editor.bold"); active: bar.format.bold; onClicked: bar.format.toggleBold() }
    Tool { icon.name: "italic"; text: qsTr("Italic"); kbd: Keymap.hint("editor.italic"); active: bar.format.italic; onClicked: bar.format.toggleItalic() }
    Tool { icon.name: "underline"; text: qsTr("Underline"); kbd: Keymap.hint("editor.underline"); active: bar.format.underline; onClicked: bar.format.toggleUnderline() }
    Tool { icon.name: "strike"; text: qsTr("Strikethrough"); kbd: Keymap.hint("editor.strikethrough"); active: bar.format.strike; onClicked: bar.format.toggleStrike() }
    Gap {}
    Tool { icon.name: "list"; text: qsTr("Bulleted list"); kbd: Keymap.hint("editor.bulletedList"); active: bar.format.list === "bullet"; onClicked: bar.format.toggleList("bullet") }
    Tool { icon.name: "list-ordered"; text: qsTr("Numbered list"); kbd: Keymap.hint("editor.numberedList"); active: bar.format.list === "number"; onClicked: bar.format.toggleList("number") }
    Tool { icon.name: "outdent"; text: qsTr("Decrease indent"); kbd: Keymap.hint("editor.outdent"); enabled: bar.format.canOutdent; onClicked: bar.format.outdent() }
    Tool { icon.name: "indent"; text: qsTr("Increase indent"); kbd: Keymap.hint("editor.indent"); onClicked: bar.format.indent() }
    Tool { icon.name: "quote"; text: qsTr("Quote"); kbd: Keymap.hint("editor.quote"); active: bar.format.quote; onClicked: bar.format.toggleQuote() }
    Gap {}
    Tool { icon.name: "link"; text: bar.format.link !== "" ? qsTr("Edit link") : qsTr("Link"); kbd: Keymap.hint("editor.link"); active: bar.format.link !== ""; onClicked: bar.editor.editLink() }
    Tool { icon.name: "code"; text: qsTr("Code"); kbd: Keymap.hint("editor.code"); active: bar.format.code; onClicked: bar.format.toggleCode() }
    Gap {}
    Tool { icon.name: "clear-format"; text: qsTr("Remove formatting"); kbd: Keymap.hint("editor.clearFormatting"); onClicked: bar.format.clearFormatting() }
}
