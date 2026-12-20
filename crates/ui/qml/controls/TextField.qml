import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// A labelled text input for forms (sign-in, IMAP setup):
//     TextField { label: qsTr("Email address"); icon: "mail"; hint: qsTr("…"); error: form.emailError }
// An error replaces the hint and turns the border danger. `trailing` takes items after the input,
// such as an IconButton. The label and the hint (or error) are the input's accessible name and
// description.
T.Control {
    id: root

    property string label
    // The label is only the input's accessible name: a field whose row already names it (a
    // SettingRow, the account page's Name).
    property bool hideLabel: false
    property alias text: input.text
    property alias placeholderText: placeholder.text
    property alias echoMode: input.echoMode
    // Shown but not editable, as while a form is checked: the box on surface, the text muted
    // (.hb-field.is-readonly). It keeps focus.
    property alias readOnly: input.readOnly
    property string hint
    property string error
    // The error state with its words elsewhere (a status line beside the field): the danger
    // border and focus ring, no message under the box.
    property bool invalid: false
    readonly property bool showError: error !== "" || invalid
    // An icon name before the input.
    property string icon
    // Fixed text before the input, in the box ("book.<domain>/" before a link name).
    property string prefix
    property alias trailing: trailingRow.data
    // Draws a state without input, for the gallery and the state matrix: hover | focus.
    property string forceState: ""
    readonly property alias input: input

    readonly property bool showFocus: enabled && (input.activeFocus || forceState === "focus")
    readonly property bool showHover: enabled && (boxHover.hovered || forceState === "hover")
    // Form control states (system README): an error keeps the danger border on hover and with focus;
    // disabled is a surface box with a line border, never opacity.
    readonly property color borderColor: !enabled ? Theme.line
        : showError ? Theme.danger
        : showFocus ? Theme.accentSolid
        : showHover ? Theme.controlHover
        : Theme.lineStrong
    readonly property string message: error !== "" ? error : hint

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    padding: 0

    // .hb-field: a column with gap 6px: the label, the box, the hint.
    contentItem: ColumnLayout {
        spacing: 6

        Label {
            visible: !root.hideLabel
            Layout.fillWidth: true
            style: Theme.text.label
            color: root.enabled ? Theme.fg : Theme.fgDisabled
            elide: Text.ElideRight
            text: root.label
            // A click on the label focuses the input, as an HTML <label> does.
            TapHandler { onTapped: input.forceActiveFocus(Qt.MouseFocusReason) }
        }

        // .hb-field__box: height 40px, padding 0 12px inside a 1 px border, gap 8px.
        T.Control {
            id: box
            Layout.fillWidth: true
            implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
            leftPadding: 13
            rightPadding: 13
            topPadding: 1
            bottomPadding: 1

            // Over the input too: the box shows hover wherever the pointer is in it.
            HoverHandler { id: boxHover }

            background: Rectangle {
                // 32 px, transparent on its ground, a line-strong edge (the Settings field).
                implicitHeight: Theme.controlMd
                radius: Theme.radiusMd
                color: !root.enabled || root.readOnly ? Theme.surface : "transparent"
                border.width: 1
                border.color: root.borderColor
                StateFade on border.color { instant: () => root.showHover || root.showFocus }

                // .hb-field__box:focus-within: 0 0 0 3px accent-soft around the box; with an error,
                // the shadow-focus rings, so focus shows next to the danger border.
                Rings {
                    visible: root.showFocus
                    rings: root.showError ? Theme.shadow.focus.rings : [{ width: 3, color: Theme.accentSoft }]
                    radius: Theme.radiusMd
                }
            }

            contentItem: RowLayout {
                spacing: 8

                Icon {
                    visible: root.icon !== ""
                    name: root.icon
                    size: 15
                    color: root.enabled ? Theme.fgSubtle : Theme.fgDisabled
                }

                // .bk-slug__pre: 400 14px/20px fg-subtle, flush with the input (gap 0).
                Label {
                    visible: root.prefix !== ""
                    Layout.rightMargin: -8
                    style: Theme.text.body
                    lineHeight: Theme.px(20)
                    color: root.enabled ? Theme.fgSubtle : Theme.fgDisabled
                    text: root.prefix
                    TapHandler { onTapped: input.forceActiveFocus(Qt.MouseFocusReason) }
                }

                T.TextField {
                    id: input
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    // Browsers give an <input> 2 px side padding (see SearchField); none after a
                    // prefix, so the name follows it.
                    Layout.leftMargin: root.prefix !== "" ? 0 : 2
                    Layout.rightMargin: 2
                    padding: 0
                    verticalAlignment: TextInput.AlignVCenter
                    // .hb-field__box input: 400 13px, the row size; there is no token for it.
                    font.family: Theme.fontSans
                    font.pixelSize: Theme.px(13)
                    font.weight: Font.Normal
                    color: !root.enabled ? Theme.fgDisabled : root.readOnly ? Theme.fgMuted : Theme.fg
                    selectionColor: Theme.accentSoft
                    selectedTextColor: Theme.accentOnSoft
                    passwordCharacter: "•"
                    renderType: Text.NativeRendering
                    // Set here so the contract holds and is testable; Qt fills it only while a screen reader runs.
                    Accessible.role: Accessible.EditableText
                    Accessible.name: root.label
                    Accessible.description: root.message

                    // Templates draw no placeholder: this is it. A plain Text, not a Label: CSS draws
                    // the placeholder in the input's own line, so it is centered as the input centers
                    // its text (a Label's half-leading shift put it 1 px low).
                    Text {
                        id: placeholder
                        visible: input.text === "" && !input.preeditText
                        anchors.fill: parent
                        verticalAlignment: Text.AlignVCenter
                        font: input.font
                        color: root.enabled ? Theme.fgSubtle : Theme.fgDisabled
                        elide: Text.ElideRight
                        textFormat: Text.PlainText
                        renderType: Text.NativeRendering
                    }
                }

                Row {
                    id: trailingRow
                    visible: children.length > 0
                    spacing: 8
                }
            }
        }

        Label {
            visible: root.message !== ""
            Layout.fillWidth: true
            style: Theme.text.caption
            color: !root.enabled ? Theme.fgDisabled : root.error !== "" ? Theme.danger : Theme.fgMuted
            wrapMode: Text.Wrap
            text: root.message
            Accessible.role: root.error !== "" ? Accessible.AlertMessage : Accessible.StaticText
        }
    }
}
