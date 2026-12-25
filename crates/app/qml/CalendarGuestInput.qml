import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui

// The guests of an event (EventCreate artboard, the people row), for quick create and the
// editor: one chip per guest with a remove button, then "Add guests" (a "+" once there are
// guests) that opens an input. Enter, Tab, comma and semicolon make a chip; a pasted list makes
// one each, through the composer's address parser. Typed text that is not a chip yet is added
// on blur and by commit() (Save); an invalid address stays in the input with `error`.
ColumnLayout {
    id: field
    Layout.fillWidth: true
    Layout.minimumWidth: 0
    spacing: 0

    // [{email, name, organizer}]: a guest without an email (name only) or the organizer has no
    // remove button.
    property var guests: []
    // Addresses that are on the event already without a chip (your own address).
    property var organizerEmails: []
    property bool readOnly: false
    property string error: ""
    property string note: ""
    property bool adding: false
    property int selected: -1
    property alias text: input.text
    readonly property bool pending: input.text.trim().length > 0 || input.preeditText.length > 0
    readonly property var emails: guests.map(g => g.email).filter(Boolean)

    function removable(guest) { return !!guest.email && !guest.organizer }
    function reset(list) {
        guests = list
        input.clear()
        error = ""; note = ""; adding = false; selected = -1
    }
    // The chip goes away with its button: focus stays in an open input.
    function remove(index) {
        guests = guests.filter((_, i) => i !== index)
        selected = -1
        note = ""
        if (adding || pending) input.forceActiveFocus(Qt.OtherFocusReason)
    }
    function open() {
        adding = true
        input.forceActiveFocus(Qt.OtherFocusReason)
    }
    // Makes a chip of each typed address. Returns false while an invalid address is left.
    function commit() {
        const typed = input.text.trim()
        if (!typed) { error = ""; return true }
        const next = guests.slice()
        const invalid = [], notes = new Map()
        for (const person of JSON.parse(Composer.recipients(typed))) {
            const key = person.email.toLowerCase()
            const same = next.find(g => g.email.toLowerCase() === key)
            if (person.invalid)
                invalid.push(person.name !== person.email ? quoted(person.name) + " <" + person.email + ">" : person.email)
            else if (notes.has(key))
                continue
            else if (same?.organizer || organizerEmails.some(e => e.toLowerCase() === key))
                notes.set(key, qsTr("%1 is the organizer of this event.").arg(person.email))
            else if (same)
                notes.set(key, qsTr("%1 is already a guest.").arg(same.email))
            else
                next.push({email: person.email, name: person.name, organizer: false})
        }
        if (next.length !== guests.length) guests = next
        input.text = invalid.join(", ")
        selected = -1
        note = [...notes.values()].join(" ")
        error = invalid.length === 1 ? qsTr("“%1” is not a valid email address.").arg(invalid[0])
              : invalid.length ? qsTr("Some addresses are not valid. Correct them or remove them.") : ""
        return invalid.length === 0
    }
    // A name kept in the input is quoted again, or its comma would split it on the next commit.
    function quoted(name) {
        return /[,;<>"]/.test(name) ? "\"" + name.replace(/"/g, "") + "\"" : name
    }
    // Only an address separator outside quotes and angle brackets ends an address.
    function insideAddress(text) {
        return (text.split("\"").length - 1) % 2 === 1 || text.lastIndexOf("<") > text.lastIndexOf(">")
    }

    Flow {
        id: line
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        spacing: Theme.space2

        Repeater {
            model: field.guests
            delegate: Item {
                id: slot
                required property var modelData
                required property int index
                implicitWidth: Math.min(chip.implicitWidth, line.width)
                implicitHeight: Theme.controlMd
                RecipientChip {
                    id: chip
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width
                    name: slot.modelData.name || slot.modelData.email
                    email: slot.modelData.email ?? ""
                    // While a save runs the x stays, disabled: chips that lost it would reflow the rows.
                    removable: field.removable(slot.modelData)
                    enabled: !field.readOnly
                    removeAlwaysVisible: true
                    selected: slot.index === field.selected
                    onRemoveClicked: field.remove(slot.index)
                }
            }
        }
        T.Button {
            id: add
            objectName: "addGuest"
            // While a save runs it stays, disabled: an empty guest row would show only its icon.
            visible: !field.adding && !field.pending
            enabled: !field.readOnly
            implicitWidth: Math.max(26, Math.ceil(implicitContentWidth))
            implicitHeight: Theme.controlMd
            padding: 0
            hoverEnabled: true
            text: qsTr("Add guests")
            Accessible.name: text
            onClicked: field.open()
            contentItem: Item {
                implicitWidth: field.guests.length ? 26 : label.implicitWidth
                implicitHeight: Theme.controlMd
                Label {
                    id: label
                    anchors.verticalCenter: parent.verticalCenter
                    visible: !field.guests.length
                    style: Theme.text.control
                    color: add.enabled ? Theme.fgMuted : Theme.fgDisabled
                    text: add.text
                }
                Icon {
                    anchors.centerIn: parent
                    visible: field.guests.length > 0
                    name: "plus"
                    size: 14
                    color: add.enabled ? Theme.fgMuted : Theme.fgDisabled
                }
            }
            background: Rectangle {
                radius: Theme.radiusXs
                color: add.hovered ? Theme.surfaceRaisedHover : "transparent"
                FocusRing { visible: add.visualFocus; radius: parent.radius }
            }
        }
        T.TextField {
            id: input
            objectName: "guestInput"
            visible: field.adding || field.pending
            width: Math.min(line.width, Math.max(105, Math.ceil(Math.max(contentWidth, prompt.implicitWidth)) + 2))
            implicitHeight: Theme.controlMd
            padding: 0
            readOnly: field.readOnly
            selectByMouse: true
            verticalAlignment: TextInput.AlignVCenter
            font: Theme.text.control.font
            color: Theme.fg
            selectionColor: Theme.accentSoft
            selectedTextColor: Theme.accentOnSoft
            renderType: Text.NativeRendering
            Accessible.name: qsTr("Guest name or email")
            Accessible.description: field.error || field.note
            background: Item {
                FocusRing { visible: input.activeFocus; radius: Theme.radiusXs }
            }
            // The text before the current edit: textEdited comes before textChanged.
            property string before: ""
            // Text, not Label: the prompt is centered as the input centers its text, so both share
            // a baseline. The input's baselineOffset can stay at an old height (it read 13 px in a
            // 32 px field after a click on Add guests), so the prompt does not anchor to it.
            Text {
                id: prompt
                anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
                verticalAlignment: Text.AlignVCenter
                visible: !input.text && !input.preeditText
                font: input.font
                color: Theme.fgMuted
                renderType: Text.NativeRendering
                text: qsTr("Name or email")
            }
            onTextEdited: {
                field.error = ""
                field.note = ""
                field.selected = -1
                // A paste (keys, middle click) inserts more than one character at once: a list or
                // several lines become chips. A typed separator commits only through Keys.
                let start = 0, end = 0
                while (start < before.length && before[start] === text[start]) ++start
                while (end < before.length - start && end < text.length - start
                       && before[before.length - 1 - end] === text[text.length - 1 - end]) ++end
                const inserted = text.slice(start, text.length - end)
                if (/[\r\n]/.test(text) || inserted.length > 1 && /[,;]/.test(inserted) && !field.insideAddress(text))
                    field.commit()
            }
            onTextChanged: before = text
            onActiveFocusChanged: {
                // A switch to another window leaves the half-typed text alone.
                if (activeFocus || focusReason === Qt.ActiveWindowFocusReason) return
                field.commit()
                field.selected = -1
                if (!field.pending) field.adding = false
            }
            Keys.onPressed: event => {
                if (inputMethodComposing || event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier)) return
                const typed = text.trim() !== ""
                const separator = event.key === Qt.Key_Comma || event.key === Qt.Key_Semicolon
                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                    // Never the form's Enter: an empty input neither saves nor moves on.
                    field.commit()
                } else if (event.key === Qt.Key_Tab && typed) {
                    // An invalid address stays and Tab moves on: blur shows the error.
                    if (!field.commit()) return
                } else if (separator && cursorPosition === text.length && !field.insideAddress(text)) {
                    // The separator goes in after an invalid address, so the next one stays apart.
                    if (!field.commit()) return
                } else if (event.key === Qt.Key_Escape && (typed || field.adding)) {
                    input.clear()
                    field.error = ""
                    field.note = ""
                    field.adding = false
                    add.forceActiveFocus(Qt.OtherFocusReason)
                } else if (event.key === Qt.Key_Backspace && !text.length && !preeditText.length) {
                    let last = field.guests.length - 1
                    while (last >= 0 && !field.removable(field.guests[last])) --last
                    if (last < 0) return
                    if (field.selected === last) field.remove(last)
                    else field.selected = last
                } else {
                    return
                }
                event.accepted = true
            }
        }
    }
    Label {
        Layout.fillWidth: true
        visible: text.length > 0
        wrapMode: Text.WordWrap
        style: Theme.text.caption
        color: Theme.fgMuted
        text: field.note
    }
}
