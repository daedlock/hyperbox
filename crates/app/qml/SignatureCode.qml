import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The HTML mode's code (artboard Signatures, "html"): one block per line with a 2ch hanging indent,
// wrapped everywhere. A note says which parts Hyperbox edits; an edit makes the signature the
// person's own HTML (after a short pause, so the preview follows the typing, not each key).
Rectangle {
    id: root

    required property QtObject editor
    property bool custom: false
    readonly property alias text: code

    radius: Theme.radiusLg
    color: Theme.surface
    border.width: 1
    border.color: Theme.line
    clip: true

    // The code as rich text: each line a paragraph with a hanging indent.
    function load(source) {
        const ch = metrics.averageCharacterWidth * 2
        const esc = s => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
        code.text = source.split("\n").map(line => "<p style=\"margin:0; margin-left:" + ch + "px; text-indent:-" + ch + "px; white-space:pre-wrap\">"
            + (line === "" ? "&nbsp;" : esc(line)) + "</p>").join("")
    }
    function plain() { return code.getText(0, code.length).split("\u2029").join("\n").split("\u00a0").join(" ") }

    FontMetrics { id: metrics; font: code.font }
    Component.onCompleted: load(editor.source)
    Connections {
        target: root.editor
        function onSourceChanged() { if (!code.activeFocus) root.load(root.editor.source) }
    }
    Timer {
        id: apply
        interval: 300
        onTriggered: root.editor.setCustomHtml(root.plain())
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 1
        spacing: 0
        RowLayout {
            visible: !root.custom
            Layout.fillWidth: true
            Layout.margins: 10
            Layout.leftMargin: 14
            Layout.rightMargin: 14
            spacing: 8
            Icon { Layout.alignment: Qt.AlignTop; Layout.topMargin: 2; name: "info"; size: 13; color: Theme.fgMuted }
            Label {
                Layout.fillWidth: true
                Layout.preferredWidth: 0
                style: Theme.text.caption
                color: Theme.fgMuted
                wrapMode: Text.WordWrap
                textFormat: Text.StyledText
                text: qsTr("Hyperbox edits the parts marked %1. If you change the HTML, it becomes your own and the design tools stop.")
                    .arg("<font face=\"" + Theme.fontMono + "\">data-hb</font>")
            }
        }
        Separator { visible: !root.custom; Layout.fillWidth: true }
        Flickable {
            id: scroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 120
            contentHeight: code.implicitHeight
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            WheelScroller { flickable: scroll }
            TextEdit {
                id: code
                objectName: "signatureCode"
                width: scroll.width
                padding: 12
                leftPadding: 14
                rightPadding: 14
                textFormat: TextEdit.RichText
                wrapMode: TextEdit.Wrap
                font.family: Theme.fontMono
                font.pixelSize: Theme.px(12)
                color: Theme.fg
                selectionColor: Theme.accentSoft
                selectedTextColor: Theme.accentOnSoft
                selectByMouse: true
                persistentSelection: false
                renderType: Text.NativeRendering
                Accessible.role: Accessible.EditableText
                Accessible.name: qsTr("HTML")
                onTextChanged: if (activeFocus) apply.restart()
                onCursorRectangleChanged: {
                    if (cursorRectangle.y < scroll.contentY) scroll.contentY = cursorRectangle.y
                    else if (cursorRectangle.y + cursorRectangle.height > scroll.contentY + scroll.height)
                        scroll.contentY = cursorRectangle.y + cursorRectangle.height - scroll.height
                }
            }
        }
        Separator { Layout.fillWidth: true }
        RowLayout {
            Layout.fillWidth: true
            Layout.margins: 10
            Layout.leftMargin: 14
            Layout.rightMargin: 14
            spacing: 8
            Icon { name: "shield"; size: 12; color: Theme.fgMuted }
            Label {
                Layout.fillWidth: true
                Layout.preferredWidth: 0
                style: Theme.text.caption
                color: Theme.fgMuted
                wrapMode: Text.WordWrap
                text: qsTr("When you send, Hyperbox removes scripts, forms and remote fonts.")
            }
        }
    }
}
