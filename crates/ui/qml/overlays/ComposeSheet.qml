import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// A new message (C), as a 640 px sheet over the app; replies use the inline ReplyBar instead.
//     ComposeSheet {
//         accounts: [{ name: "Gmail", address: "hossam@example.com", tone: 1 }]
//         fromAddress: "hossam@example.com"
//         onFromChanged: address => …
//         recipients: [{ name: "Lina Haddad" }]
//         subject: draft.subject
//         body: draft.html
//         onRecipientTextChanged: suggestions = people.match(recipientText)
//         onSuggestionAccepted: index => …
//         onSendClicked: …
//     }
// The owner keeps the draft: the sheet shows it and reports each action. In To, typing shows the
// owner's `suggestions` under the field; Up and Down move the active one at once; Enter, Tab or a
// comma accepts it; Esc closes the list first, then the sheet (the draft stays). Backspace in the
// empty field selects the last recipient and a second press removes it. Ctrl Enter sends, unless a
// recipient is invalid: then that recipient is selected instead. Ctrl Shift Enter pops it out.
// Send is a SendButton: Ctrl Shift L opens Send later; a reply (`canSendAndArchive`) also has Send
// and archive, Ctrl Alt Enter.
T.Popup {
    id: control

    property string title: qsTr("New message")
    // "Draft saved", "Saving…".
    property bool statusError: false
    property string status: qsTr("Draft saved")
    // The addresses to send from, [{ name, address, tone }] (each account's address and aliases,
    // `name` the one people see), and the address the message is from. From is an inline Select;
    // a choice sends `fromChanged(address)`.
    property var accounts: []
    readonly property alias fromSelect: fromSelect
    property string fromAddress
    readonly property alias recipientEditor: fields
    property alias recipients: fields.recipients
    property alias selectedRecipient: fields.selectedRecipient
    property alias recipientText: fields.toText
    property alias suggestions: fields.suggestions
    property alias activeSuggestion: fields.activeSuggestion
    property alias subject: subjectInput.text
    // The HTML the body opens with (the editor's HTML). The app loads drafts with bodyEditor.load.
    property string body
    onBodyChanged: bodyEdit.load(body, "")
    // Plain text mode: no formats and no formatting bar.
    property alias plainText: bodyEdit.plainText
    // The formatting bar under the body; the Formatting button shows and hides it.
    property bool formatBarShown: true
    // Clipboard HTML → the editor's HTML (RichTextArea.cleanHtml).
    property alias cleanHtml: bodyEdit.cleanHtml
    // The app's spell checker (SpellCheck.engine); null: no spell check.
    property QtObject spelling: null
    readonly property alias spellCheck: spellCheck
    // [{ name, size, image, phase, progress }], as Attachment.
    property var attachments: []
    property bool sending: false
    // The parts that the app has: false hides the control (and its keys) until it is built.
    property bool canAttach: true
    // Returns true only when clipboard file URLs or an image were consumed.
    property var pasteAttachment: null
    readonly property bool attachmentDropActive: dropTarget.active
    function attachmentChipAt(index) { return fileTray.chipAt(index) }
    signal filesDropped(var urls)
    signal attachmentOpened(int index)
    signal attachmentOpenExternal(int index)

    property bool canSend: true
    property bool canSendLater: true
    property bool canSendAndArchive: false
    property bool canPopOut: true
    property alias canAddCc: fields.canAddCc

    readonly property alias toInput: fields.toInput
    readonly property alias bodyEditor: bodyEdit
    readonly property alias invalidRecipient: fields.invalidRecipient
    readonly property alias suggesting: fields.suggesting

    signal sendClicked()
    signal sendLaterChosen(date when)
    signal sendAndArchiveClicked()
    signal discardClicked()
    // The "…" button and its menu (Insert booking link, Share times): shown when the app has them.
    property bool canMore: false
    signal moreClicked(Item anchor)
    // Puts plain `text` at the body's caret; links stay links.
    function insertText(text) { bodyEdit.insertText(text) }
    // Replaces the text from `start` to `end` with plain `text`: a block that changes as it is
    // made (Share times). The body's caret position, for where that block starts.
    function replaceText(start, end, text) { bodyEdit.replaceText(start, end, text) }
    function caret() { return bodyEdit.cursorPosition }
    signal attachClicked()
    signal popOutClicked()
    signal fromChanged(string address)
    signal ccClicked()
    signal bccClicked()
    signal recipientRemoved(int index)
    // Enter or a comma with no list: the typed address.
    signal recipientEntered(string text, string field)
    signal suggestionAccepted(int index, string field)
    signal attachmentRemoved(int index)

    // Send, Send later (`at`: the time) and Send and archive check the recipients first.
    function send(at, archive) {
        if (!canSend) return
        fields.commitPending()
        if (fields.selectInvalid()) return
        if (at) sendLaterChosen(at)
        else if (archive) sendAndArchiveClicked()
        else sendClicked()
    }
    function openSendMenu() { sendButton.openMenu(true) }
    readonly property alias sendButton: sendButton
    // A new message starts in To; a draft with recipients starts at the end of its text.
    onAboutToShow: {
        spellCheck.ignored = []
        if (recipients.length === 0) {
            fields.toInput.focus = true
        } else {
            bodyEdit.focus = true
            bodyEdit.cursorPosition = bodyEdit.length
        }
    }

    // .hb-sheet: 640 px wide, at most the window's width; centered, 96 px from the top (the Compose
    // artboard). A modal places itself (docs/adr/0003).
    parent: T.Overlay.overlay
    x: Math.round(((parent ? parent.width : 0) - width) / 2)
    y: 96
    width: Math.min(640, parent ? parent.width : 640)
    implicitHeight: implicitContentHeight
    padding: 0
    modal: true
    focus: true
    T.Overlay.modal: Scrim {}

    contentItem: T.Control {
        id: card

        implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
        padding: 0
        transformOrigin: Item.Top
        Accessible.role: Accessible.Dialog
        Accessible.name: control.title

        Keys.onPressed: event => {
            if (event.key === Qt.Key_A && event.modifiers === (Qt.ControlModifier | Qt.ShiftModifier) && control.canAttach) {
                control.attachClicked()
                event.accepted = true
                return
            }
            if (event.key === Qt.Key_Escape && dropTarget.active) {
                dropTarget.cancel()
                event.accepted = true
                return
            }
            if (event.key === Qt.Key_L && event.modifiers === (Qt.ControlModifier | Qt.ShiftModifier) && control.canSendLater) {
                control.openSendMenu()
                event.accepted = true
                return
            }
            if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && (event.modifiers & Qt.ControlModifier)) {
                event.accepted = true
                if (event.modifiers & Qt.ShiftModifier) {
                    if (control.canPopOut)
                        control.popOutClicked()
                } else if (event.modifiers & Qt.AltModifier) {
                    if (control.canSendAndArchive)
                        control.send(null, true)
                } else
                    control.send()
            }
        }

        background: Surface {
            level: Theme.shadow.popover
            radius: Theme.radiusXl
            color: Theme.surfaceRaised
        }

        contentItem: ColumnLayout {
            spacing: 0

            // .hb-sheet__head: 48 px with its bottom border, padding 0 8px 0 16px, gap 4px.
            RowLayout {
                Layout.fillWidth: true
                Layout.preferredHeight: 47
                Layout.leftMargin: 16
                Layout.rightMargin: 8
                spacing: 4

                Label {
                    Layout.fillWidth: true
                    style: Theme.text.subtitle
                    elide: Text.ElideRight
                    text: control.title
                }
                // .hb-sheet__status: tabular numbers, margin-right 6px.
                Label {
                    Layout.rightMargin: 6
                    style: Theme.text.caption
                    color: control.statusError ? Theme.danger : Theme.fgSubtle
                    font.features: { "tnum": 1 }
                    text: control.status
                    Accessible.role: Accessible.StatusBar
                    Accessible.name: text
                }
                IconButton {
                    visible: control.canPopOut
                    size: "sm"
                    onCard: true
                    icon.name: "external"
                    text: qsTr("Open in its own window")
                    kbd: "Ctrl Shift Enter"
                    onClicked: control.popOutClicked()
                }
                IconButton {
                    size: "sm"
                    onCard: true
                    icon.name: "x"
                    text: qsTr("Close and keep draft")
                    kbd: "Esc"
                    onClicked: control.close()
                }
            }
            Separator {}

            ComposeField {
                Layout.fillWidth: true
                label: qsTr("From")
                labelFor: fromSelect.trigger

                // .hb-from: the inline Select (28px, its fill 8 px to the left of the text).
                Select {
                    id: fromSelect
                    enabled: control.accounts.length > 0
                    placeholder: qsTr("Choose an account")
                    variant: "inline"
                    label: qsTr("From")
                    // Room for a name and its address.
                    listWidth: 360
                    options: control.accounts.map(a => ({ value: a.address, label: a.name || a.address, hint: a.name ? a.address : "", account: a.tone }))
                    value: control.fromAddress
                    onActivated: address => { if (address !== control.fromAddress) control.fromChanged(address) }
                }
            }

            RecipientFields {
                id: fields
                Layout.fillWidth: true
                onCcClicked: control.ccClicked()
                onBccClicked: control.bccClicked()
                onRecipientEntered: (text, field) => control.recipientEntered(text, field)
                onRecipientRemoved: index => control.recipientRemoved(index)
                onSuggestionAccepted: (index, field) => control.suggestionAccepted(index, field)
            }

            ComposeField {
                Layout.fillWidth: true
                label: qsTr("Subject")
                labelFor: subjectInput

                T.TextField {
                    id: subjectInput
                    Layout.fillWidth: true
                    implicitHeight: 18
                    padding: 0
                    verticalAlignment: TextInput.AlignVCenter
                    font.family: Theme.text.row.font.family
                    font.pixelSize: Theme.text.row.font.pixelSize
                    font.weight: Theme.text.row.font.weight
                    color: Theme.fg
                    selectionColor: Theme.accentSoft
                    selectedTextColor: Theme.accentOnSoft
                    renderType: Text.NativeRendering
                    cursorDelegate: ComposeCaret {
                        input: subjectInput
                        height: 18
                    }
                    Accessible.role: Accessible.EditableText
                    Accessible.name: qsTr("Subject")
                }
            }

            Flickable {
                id: draftScroll
                Layout.fillWidth: true
                Layout.preferredHeight: Math.max(120, Math.min(360, (control.parent ? control.parent.height : 800) - 448
                    - (formatBar.visible ? formatBar.implicitHeight + 8 : 0)))
                contentWidth: width
                contentHeight: writingArea.height + fileTray.height
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                function showCaret() {
                    if (!bodyEdit.activeFocus) return
                    const cursor = bodyEdit.cursorRectangle
                    if (cursor.y + bodyEdit.y < contentY) contentY = cursor.y + bodyEdit.y
                    else if (cursor.y + bodyEdit.y + cursor.height > contentY + height)
                        contentY = cursor.y + bodyEdit.y + cursor.height - height
                }
                Item {
                    id: writingArea
                    width: draftScroll.width
                    height: Math.max(100, draftScroll.height - fileTray.height, bodyEdit.implicitHeight + 32)
                    TapHandler {
                        enabled: !bodyEdit.activeFocus
                        onTapped: bodyEdit.forceActiveFocus(Qt.MouseFocusReason)
                    }
                    StyleMetrics { id: bodyMetrics; style: Theme.text.body }
                    RichTextArea {
                        id: bodyEdit
                        x: 16; y: 16
                        width: Math.min(parent.width - 32, 52 * bodyMetrics.ch)
                        height: parent.height - 32
                        implicitHeight: contentHeight
                        onCursorRectangleChanged: draftScroll.showCaret()
                        pasteAttachment: control.canAttach ? control.pasteAttachment : null
                        padding: 0
                        wrapMode: TextEdit.Wrap
                        font.family: Theme.text.body.font.family
                        font.pixelSize: Theme.text.body.font.pixelSize
                        font.weight: Theme.text.body.font.weight
                        color: Theme.fg
                        selectionColor: Theme.accentSoft
                        selectedTextColor: Theme.accentOnSoft
                        renderType: Text.NativeRendering
                        cursorDelegate: ComposeCaret {
                            input: bodyEdit
                            height: 18
                        }
                        Accessible.role: Accessible.EditableText
                        Accessible.name: qsTr("Message")
                        Component.onCompleted: if (control.body) load(control.body, "")

                        SpellCheck {
                            id: spellCheck
                            editor: bodyEdit
                            engine: control.spelling
                        }
                    }

                    ComposeDropArea {
                        id: dropTarget
                        anchors.fill: parent
                        enabled: control.canAttach
                        onFilesDropped: urls => control.filesDropped(urls)
                    }
                }
                ComposeFileTray {
                    id: fileTray
                    x: 16; y: writingArea.height
                    width: parent.width - 32
                    height: implicitHeight
                    files: control.attachments
                    onOpened: index => control.attachmentOpened(index)
                    onOpenExternal: index => control.attachmentOpenExternal(index)
                    onRemoved: index => control.attachmentRemoved(index)
                }
            }

            FormatBar {
                id: formatBar
                objectName: "formatBar"
                visible: control.formatBarShown && !control.plainText
                editor: bodyEdit
                Layout.leftMargin: 12
                Layout.rightMargin: 12
                Layout.bottomMargin: 8
            }
            Separator {}
            // .hb-sheet__foot: 56 px with its top border, padding 0 12px, gap 4px.
            RowLayout {
                Layout.fillWidth: true
                Layout.preferredHeight: 55
                Layout.leftMargin: 12
                Layout.rightMargin: 12
                spacing: 4

                IconButton {
                    id: attachButton
                    visible: control.canAttach
                    size: "sm"
                    onCard: true
                    icon.name: "paperclip"
                    text: qsTr("Attach files")
                    kbd: "Ctrl Shift A"
                    onClicked: control.attachClicked()
                }
                IconButton {
                    objectName: "formatToggle"
                    visible: !control.plainText
                    size: "sm"
                    onCard: true
                    icon.name: "type"
                    text: control.formatBarShown ? qsTr("Hide formatting") : qsTr("Formatting")
                    active: control.formatBarShown
                    onClicked: control.formatBarShown = !control.formatBarShown
                }
                IconButton {
                    size: "sm"
                    onCard: true
                    icon.name: "trash"
                    text: qsTr("Discard draft")
                    onClicked: control.discardClicked()
                }
                IconButton {
                    id: sheetMore
                    objectName: "composeMore"
                    visible: control.canMore
                    size: "sm"
                    onCard: true
                    icon.name: "more"
                    text: qsTr("More")
                    onClicked: control.moreClicked(sheetMore)
                }
                Item { Layout.fillWidth: true }
                SendButton {
                    id: sendButton
                    Layout.leftMargin: 8
                    onCard: true
                    canSend: control.canSend
                    sending: control.sending
                    canSendLater: control.canSendLater
                    canArchive: control.canSendAndArchive
                    onSendClicked: control.send()
                    onSendLaterChosen: when => control.send(when)
                    onSendAndArchiveClicked: control.send(null, true)
                }
            }
        }
    }

    // In: opacity, translateY 8 → 0 and scale 0.985 → 1 over duration-slow (ease-enter).
    enter: Transition { PopIn { target: card; fromY: 8; fromScale: 0.985; duration: Theme.duration.slow } }
    exit: Transition { PopOut { target: card } }
}
