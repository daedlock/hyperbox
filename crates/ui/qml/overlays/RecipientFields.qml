import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// One recipient list for all three address roles. Chip removal reports an index in
// the owner's original list, even when the roles are interleaved. A chip whose address is in
// `externalEmails` (lower case) is outside the person's domains (Settings › Compose).
ColumnLayout {
    id: fields
    spacing: 0

    property var recipients: []
    property var externalEmails: []
    property var suggestions: []
    property bool canAddCc: true
    property bool inline: false
    // The labels' column: wider when the owner puts a From line with the same column above.
    property int labelWidth: inline ? 28 : 64
    property bool ccShown: false
    property bool bccShown: false
    property int selectedRecipient: -1
    property int activeSuggestion: 0
    property bool suggestionsDismissed: false
    property string activeField: "to"
    readonly property var activeRow: rowFor(activeField)
    readonly property string activeText: activeRow.input.text
    readonly property bool suggesting: activeRow.input.activeFocus && suggestions.length > 0 && !suggestionsDismissed
    readonly property int invalidRecipient: recipients.findIndex(r => r.invalid)
    property alias toText: toRow.text
    readonly property alias toInput: toRow.input
    readonly property alias ccInput: ccRow.input
    readonly property alias bccInput: bccRow.input
    property alias trailing: tools.data
    property alias belowTo: toRow.below
    property alias showBelowTo: toRow.showBelow

    signal recipientEntered(string text, string field)
    signal suggestionAccepted(int index, string field)
    signal recipientRemoved(int index)
    signal ccClicked()
    signal bccClicked()

    function rowFor(field) {
        return field === "cc" ? ccRow : field === "bcc" ? bccRow : toRow
    }
    function reset(cc = false, bcc = false) {
        for (const row of [toRow, ccRow, bccRow]) row.input.clear()
        ccShown = cc || ccRow.indices.length > 0
        bccShown = bcc || bccRow.indices.length > 0
        activeField = "to"
        selectedRecipient = -1
        suggestionsDismissed = true
    }
    function commitPending() {
        for (const row of [toRow, ccRow, bccRow]) row.commit()
    }
    function selectInvalid() {
        if (invalidRecipient < 0) return false
        const row = rowFor(recipients[invalidRecipient].field || "to")
        row.input.forceActiveFocus(Qt.OtherFocusReason)
        selectedRecipient = invalidRecipient
        return true
    }
    function acceptSuggestion(index) {
        const row = activeRow
        suggestionAccepted(index, row.field)
        row.input.clear()
        suggestionsDismissed = true
    }
    function remove(index) {
        selectedRecipient = -1
        recipientRemoved(index)
    }
    onRecipientsChanged: {
        if (recipients.some(r => r.field === "cc")) ccShown = true
        if (recipients.some(r => r.field === "bcc")) bccShown = true
    }
    onSuggestionsChanged: {
        activeSuggestion = 0
        suggestionsDismissed = false
    }

    component AddressRow: ComposeField {
        id: row
        required property string field
        property alias text: input.text
        readonly property alias input: input
        readonly property var indices: {
            const result = []
            fields.recipients.forEach((r, i) => { if ((r.field || "to") === field) result.push(i) })
            return result
        }
        readonly property var invalid: fields.recipients.find(r => (r.field || "to") === field && r.invalid)
        Layout.fillWidth: true
        labelFor: input
        labelWidth: fields.labelWidth
        leftPadding: fields.inline ? 18 : 16
        rightPadding: fields.inline ? 12 : 16
        error: invalid ? qsTr("“%1” is not a valid address. Edit it or remove it to send.").arg(invalid.name) : ""

        function commit() {
            const text = input.text.trim()
            if (text !== "") {
                fields.recipientEntered(text, row.field)
                input.clear()
            }
        }
        Flow {
            id: line
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.leftMargin: !fields.inline && row.indices.length ? -8 : 0
            spacing: 6
            TapHandler {
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: input.forceActiveFocus(Qt.MouseFocusReason)
            }
            Repeater {
                model: row.indices
                delegate: RecipientChip {
                    required property int modelData
                    readonly property var person: fields.recipients[modelData]
                    width: Math.min(implicitWidth, line.width)
                    name: person?.name || person?.email || ""
                    email: person?.email ?? ""
                    invalid: person?.invalid ?? false
                    external: !invalid && !alias && fields.externalEmails.includes((person?.email ?? "").toLowerCase())
                    selected: modelData === fields.selectedRecipient
                    onRemoveClicked: fields.remove(modelData)
                }
            }
            T.TextField {
                id: input
                implicitWidth: Math.min(line.width, Math.max(12, Math.ceil(contentWidth) + 2))
                implicitHeight: 24
                padding: 0
                verticalAlignment: TextInput.AlignVCenter
                font.family: Theme.text.row.font.family
                font.pixelSize: Theme.text.row.font.pixelSize
                font.weight: Theme.text.row.font.weight
                color: Theme.fg
                selectionColor: Theme.accentSoft
                selectedTextColor: Theme.accentOnSoft
                renderType: Text.NativeRendering
                cursorDelegate: ComposeCaret { input: row.input; height: 18 }
                Accessible.role: Accessible.ComboBox
                Accessible.name: row.label
                Accessible.description: row.error
                onActiveFocusChanged: if (activeFocus) {
                    fields.activeField = row.field
                    fields.suggestionsDismissed = false
                    fields.selectedRecipient = -1
                }
                onTextEdited: fields.selectedRecipient = -1
                Keys.onPressed: event => {
                    if (event.modifiers & Qt.ControlModifier) return
                    const pick = event.key === Qt.Key_Tab || event.key === Qt.Key_Comma
                        || event.key === Qt.Key_Return || event.key === Qt.Key_Enter
                    if (fields.suggesting && (event.key === Qt.Key_Down || event.key === Qt.Key_Up)) {
                        const length = fields.suggestions.length
                        const step = event.key === Qt.Key_Down ? 1 : -1
                        fields.activeSuggestion = (fields.activeSuggestion + length + step) % length
                    } else if (fields.suggesting && pick) {
                        fields.acceptSuggestion(fields.activeSuggestion)
                    } else if (fields.suggesting && event.key === Qt.Key_Escape) {
                        fields.suggestionsDismissed = true
                    } else if (pick && text.trim() !== "") {
                        row.commit()
                    } else if (event.key === Qt.Key_Backspace && !text.length && row.indices.length) {
                        const last = row.indices[row.indices.length - 1]
                        if (fields.selectedRecipient === last) fields.remove(last)
                        else fields.selectedRecipient = last
                    } else {
                        return
                    }
                    event.accepted = true
                }
            }
        }
    }

    component CopyRow: AddressRow {
        id: copyRow
        readonly property bool empty: indices.length === 0 && input.text.length === 0 && input.preeditText.length === 0

        HoverHandler {
            id: rowHover
            parent: copyRow
            blocking: false
        }
        trailing: Item {
            width: 24
            height: 24
            IconButton {
                anchors.fill: parent
                objectName: copyRow.field === "cc" ? "hideCc" : "hideBcc"
                visible: rowHover.hovered && copyRow.empty
                focusPolicy: Qt.NoFocus
                onCard: true
                size: "sm"
                icon.name: "x"
                text: copyRow.field === "cc" ? qsTr("Hide Cc") : qsTr("Hide Bcc")
                onClicked: {
                    const returnFocus = copyRow.input.activeFocus
                    if (copyRow.field === "cc") fields.ccShown = false
                    else fields.bccShown = false
                    if (returnFocus) {
                        const reveal = copyRow.field === "cc" ? addCcButton : addBccButton
                        if (reveal.visible) reveal.forceActiveFocus(Qt.OtherFocusReason)
                        else toRow.input.forceActiveFocus(Qt.OtherFocusReason)
                    }
                }
            }
        }
    }

    component RevealButton: T.Button {
        id: button
        // On the line of a taller neighbour (the reply's mode switch).
        anchors.verticalCenter: parent?.verticalCenter
        implicitWidth: Math.ceil(implicitContentWidth + leftPadding + rightPadding)
        implicitHeight: 24
        horizontalPadding: 6
        verticalPadding: 0
        hoverEnabled: true
        Accessible.role: Accessible.Button
        background: Rectangle {
            radius: Theme.radiusSm
            color: button.hovered ? Theme.surfaceRaisedHover : "transparent"
            FocusRing { visible: button.visualFocus; radius: Theme.radiusSm }
        }
        contentItem: Label {
            verticalAlignment: Text.AlignVCenter
            style: Theme.text.caption
            color: button.hovered ? Theme.fgMuted : Theme.fgSubtle
            text: button.text
        }
    }

    AddressRow {
        id: toRow
        field: "to"
        label: qsTr("To")
        trailing: Row {
            id: tools
            spacing: 2
            RevealButton {
                id: addCcButton
                objectName: "addCc"
                visible: fields.canAddCc && !ccRow.visible
                text: qsTr("Cc")
                Accessible.name: qsTr("Add Cc")
                onClicked: {
                    fields.ccShown = true
                    ccRow.input.forceActiveFocus(Qt.OtherFocusReason)
                    fields.ccClicked()
                }
            }
            RevealButton {
                id: addBccButton
                objectName: "addBcc"
                visible: fields.canAddCc && !bccRow.visible
                text: qsTr("Bcc")
                Accessible.name: qsTr("Add Bcc")
                onClicked: {
                    fields.bccShown = true
                    bccRow.input.forceActiveFocus(Qt.OtherFocusReason)
                    fields.bccClicked()
                }
            }
        }
    }
    CopyRow {
        id: ccRow
        field: "cc"
        label: qsTr("Cc")
        visible: fields.ccShown
    }
    CopyRow {
        id: bccRow
        field: "bcc"
        label: qsTr("Bcc")
        visible: fields.bccShown
    }
    Autocomplete {
        parent: fields.activeRow
        x: Math.min(parent.width, fields.activeRow.leftPadding + fields.activeRow.labelWidth - (fields.inline ? 0 : 8))
        y: parent.height + Theme.space1
        width: Math.max(0, Math.min(320, parent.width - x - fields.activeRow.rightPadding))
        visible: fields.visible && fields.suggesting
        items: fields.suggestions
        query: fields.activeText
        currentIndex: fields.activeSuggestion
        onPicked: index => fields.acceptSuggestion(index)
    }
}
