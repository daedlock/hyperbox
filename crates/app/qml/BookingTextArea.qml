import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// A labelled text box of several lines: the look of TextField (.hb-field) with a body that
// grows from `minLines` to `maxLines`, then scrolls. For a description, an email text, a message.
T.Control {
    id: root
    property string label
    property bool hideLabel: false
    property alias text: input.text
    property alias placeholderText: placeholder.text
    property string hint
    property string error
    property int minLines: 3
    property int maxLines: 8
    readonly property alias input: input
    readonly property bool showFocus: enabled && input.activeFocus
    readonly property string message: error !== "" ? error : hint
    readonly property color borderColor: !enabled ? Theme.line
        : error !== "" ? Theme.danger
        : showFocus ? Theme.accentSolid
        : boxHover.hovered ? Theme.controlHover
        : Theme.lineStrong

    implicitWidth: Math.round(implicitContentWidth)
    implicitHeight: Math.round(implicitContentHeight)
    padding: 0

    contentItem: ColumnLayout {
        spacing: 6
        Label {
            visible: !root.hideLabel
            Layout.fillWidth: true
            style: Theme.text.label
            color: root.enabled ? Theme.fg : Theme.fgDisabled
            elide: Text.ElideRight
            text: root.label
            TapHandler { onTapped: input.forceActiveFocus(Qt.MouseFocusReason) }
        }
        Rectangle {
            id: box
            Layout.fillWidth: true
            readonly property real line: 20
            Layout.preferredHeight: Math.min(root.maxLines, Math.max(root.minLines, Math.ceil(input.contentHeight / line))) * line + 14
            radius: Theme.radiusMd
            // The field look: transparent on its ground, a line-strong edge.
            color: root.enabled ? "transparent" : Theme.surface
            border.width: 1
            border.color: root.borderColor
            HoverHandler { id: boxHover }
            Rings {
                visible: root.showFocus
                rings: root.error !== "" ? Theme.shadow.focus.rings : [{ width: 3, color: Theme.accentSoft }]
                radius: Theme.radiusMd
            }
            Flickable {
                id: flick
                anchors { fill: parent; leftMargin: 12; rightMargin: 12; topMargin: 7; bottomMargin: 7 }
                contentWidth: width
                contentHeight: input.implicitHeight
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                T.TextArea {
                    id: input
                    width: flick.width
                    // As the Qt styles do: else it keeps the height of the text on one line, and
                    // a text edit draws only the lines inside its height.
                    implicitHeight: contentHeight
                    padding: 0
                    wrapMode: TextEdit.Wrap
                    font.family: Theme.fontSans
                    font.pixelSize: Theme.px(13)
                    font.weight: Font.Normal
                    color: root.enabled ? Theme.fg : Theme.fgDisabled
                    selectionColor: Theme.accentSoft
                    selectedTextColor: Theme.accentOnSoft
                    renderType: Text.NativeRendering
                    Accessible.role: Accessible.EditableText
                    Accessible.name: root.label
                    Accessible.description: root.message
                    // Tab leaves the box, as in a form.
                    Keys.onTabPressed: nextItemInFocusChain(true).forceActiveFocus(Qt.TabFocusReason)
                    Keys.onBacktabPressed: nextItemInFocusChain(false).forceActiveFocus(Qt.BacktabFocusReason)
                    onCursorRectangleChanged: {
                        const c = cursorRectangle
                        if (c.y < flick.contentY) flick.contentY = c.y
                        else if (c.y + c.height > flick.contentY + flick.height) flick.contentY = c.y + c.height - flick.height
                    }
                    Text {
                        id: placeholder
                        visible: input.text === "" && !input.preeditText
                        width: parent.width
                        font: input.font
                        color: Theme.fgSubtle
                        wrapMode: Text.Wrap
                        textFormat: Text.PlainText
                        renderType: Text.NativeRendering
                    }
                }
                WheelScroller { flickable: flick }
            }
        }
        Label {
            visible: root.message !== ""
            Layout.fillWidth: true
            style: Theme.text.caption
            color: root.error !== "" ? Theme.danger : Theme.fgMuted
            wrapMode: Text.Wrap
            text: root.message
            Accessible.role: root.error !== "" ? Accessible.AlertMessage : Accessible.StaticText
        }
    }
}
