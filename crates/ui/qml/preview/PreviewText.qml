import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// A text file in the previewer (attachments.md P3): never rendered, always shown as its text (an
// HTML file shows its source). Prose (.txt, .md) is Geist 14/22 at the 60ch measure with the
// sender's line breaks, as plain-text mail; code and data are Geist Mono 13/20 with line numbers
// and no wrap unless `wrap`. On `canvas` with shadow-card, at the top of the stage
// (.hb-qv__code). A selection copies with Ctrl C.
//     PreviewText { text: fileText; prose: true }
FocusScope {
    id: root

    property string text
    // The file was longer than 1 MB: a line at the end says so (S8).
    property bool cut: false
    property bool prose: false
    property bool wrap: false
    // A script: the line "Hyperbox does not open files that can run programs." above it (S12).
    property bool blocked: false
    readonly property string selectedText: body.selectedText
    readonly property int lineCount: text === "" ? 0 : text.replace(/\n$/, "").split("\n").length

    // The previewer's viewer interface.
    readonly property bool failed: false
    readonly property bool needsPassword: false
    readonly property bool wrongPassword: false
    readonly property bool tooLarge: false
    function copySelection() { body.copy() }
    function pageDown() { scroll(view.height * 0.9) }
    function pageUp() { scroll(-view.height * 0.9) }
    function goToPage(page) { view.contentY = page <= 0 ? 0 : Math.max(0, view.contentHeight - view.height) }
    readonly property int pageCount: 2 // goToPage(pageCount - 1) is End
    function scroll(by) { view.contentY = Math.max(0, Math.min(view.contentHeight - view.height, view.contentY + by)) }

    // Rich text only for its fixed line height: the file's text is escaped, so nothing in it is
    // ever read as markup.
    function escaped(t) { return t.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;") }
    readonly property int lineHeight: Theme.px(prose ? 22 : 20)
    readonly property string css: `white-space:${wrap || prose ? "pre-wrap" : "pre"}; line-height:${lineHeight}px`

    StyleMetrics {
        id: metrics
        style: Theme.text.body
    }

    // .hb-qv__code: max-width 860px (prose: 60ch + 48px), padding 16px 0 (prose: 20px 24px).
    Surface {
        id: card
        anchors { top: parent.top; horizontalCenter: parent.horizontalCenter; topMargin: 24 }
        width: Math.min(parent.width - 48, root.prose ? Math.ceil(60 * metrics.ch) + 48 : 860)
        height: Math.min(parent.height - 48, column.implicitHeight + 2 * pad)
        readonly property int pad: root.prose ? 20 : 16
        level: Theme.shadow.card
        radius: Theme.radiusMd
        color: Theme.canvas

        Flickable {
            id: view
            anchors { fill: parent; topMargin: card.pad; bottomMargin: card.pad }
            clip: true
            contentWidth: Math.max(width, column.implicitWidth)
            contentHeight: column.implicitHeight
            boundsBehavior: Flickable.StopAtBounds
            flickableDirection: Flickable.AutoFlickIfNeeded
            interactive: false

            ColumnLayout {
                id: column
                width: Math.max(view.width, implicitWidth)
                spacing: 0

                // .hb-qv__note: the shield and the sentence, on surface-selected.
                Rectangle {
                    visible: root.blocked
                    Layout.fillWidth: true
                    Layout.leftMargin: 16
                    Layout.rightMargin: 16
                    Layout.bottomMargin: 12
                    Layout.topMargin: -4
                    implicitHeight: note.implicitHeight + 16
                    radius: Theme.radiusMd
                    color: Theme.surfaceSelected
                    RowLayout {
                        id: note
                        anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; leftMargin: 12; rightMargin: 12 }
                        spacing: 8
                        Icon { name: "shield"; size: 14; color: Theme.fgMuted }
                        Label {
                            Layout.fillWidth: true
                            style: Theme.text.row
                            color: Theme.fgMuted
                            wrapMode: Text.WordWrap
                            text: qsTr("Hyperbox does not open files that can run programs. You can save it.")
                        }
                    }
                }
                RowLayout {
                    spacing: 0
                    Layout.leftMargin: root.prose ? 24 : 0
                    Layout.rightMargin: root.prose ? 24 : 16
                    // .hb-qv__ln: 52px, right-aligned, 16px before the code, fg-subtle. Not with
                    // wrapped lines (a wrapped line would need its number moved).
                    Label {
                        visible: !root.prose && !root.wrap
                        Layout.preferredWidth: 52
                        Layout.alignment: Qt.AlignTop
                        rightPadding: 16
                        horizontalAlignment: Text.AlignRight
                        style: Theme.text.monoQuery
                        font.pixelSize: Theme.px(13)
                        font.weight: Font.Normal
                        lineHeight: root.lineHeight
                        color: Theme.fgSubtle
                        font.features: { "tnum": 1 }
                        text: Array.from({ length: root.lineCount }, (_, i) => i + 1).join("\n")
                        Accessible.ignored: true
                    }
                    TextEdit {
                        id: body
                        Layout.fillWidth: root.wrap || root.prose
                        // Wrapped: as wide as the card, whatever the longest line.
                        Layout.preferredWidth: root.wrap || root.prose ? 0 : -1
                        Layout.alignment: Qt.AlignTop
                        readOnly: true
                        selectByMouse: true
                        persistentSelection: true
                        activeFocusOnPress: true
                        textFormat: TextEdit.RichText
                        wrapMode: root.wrap || root.prose ? TextEdit.WordWrap : TextEdit.NoWrap
                        font.family: root.prose ? Theme.fontSans : Theme.fontMono
                        font.pixelSize: Theme.px(root.prose ? 14 : 13)
                        color: Theme.fg
                        selectionColor: Theme.highlight
                        selectedTextColor: Theme.fg
                        text: `<div style="${root.css}">${root.escaped(root.text)}</div>`
                        Accessible.role: Accessible.EditableText
                        Accessible.name: qsTr("File text")
                        Accessible.readOnly: true
                    }
                }
                // .hb-qv__cut: a line, then the sentence (S8).
                Rectangle {
                    visible: root.cut
                    Layout.fillWidth: true
                    Layout.leftMargin: 16
                    Layout.rightMargin: 16
                    Layout.topMargin: 12
                    implicitHeight: 1
                    color: Theme.line
                }
                Label {
                    visible: root.cut
                    Layout.leftMargin: 16
                    Layout.topMargin: 12
                    style: Theme.text.caption
                    color: Theme.fgSubtle
                    text: qsTr("Showing the first 1 MB. Open in app to see all.")
                }
            }
        }
        WheelScroller {
            flickable: view
        }
    }
}
