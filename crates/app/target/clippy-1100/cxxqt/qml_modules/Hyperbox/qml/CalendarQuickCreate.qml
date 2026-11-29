import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui

// EventCreate, quick mode. The draft block in the grid is this popup's anchor.
CalendarQuickCard {
    id: card
    objectName: "calendarQuickCreate"
    bodyHeight: column.implicitHeight
    blockDismissal: saving || repeatForm.pickerVisible
    required property var choices
    required property date day
    required property int firstMinute
    required property int lastMinute
    required property string calendarKey
    required property var formatClock
    property string requestId
    property string errorText
    property bool saving: false
    property bool waitingForGoogle: false
    property bool uncertain: false
    readonly property bool editing: !saving && !uncertain
    property bool addMeet: false
    readonly property var guests: guestField.guests
    signal cancelConsentRequested()
    property alias title: titleInput.text
    signal saveRequested(string calendar, string title, double start, double end, string requestId, string guestsJson, bool addMeet, string recurrenceJson)
    signal timeEdited(int first, int last)
    signal dismissed()
    readonly property int startMinute: parseClock(startTime.text)
    readonly property int endMinute: parseClock(endTime.text, true)
    readonly property date start: atMinute(startMinute)
    readonly property date end: atMinute(endMinute)
    readonly property bool validRange: startMinute >= 0 && endMinute > startMinute && start < end
        && start.getHours() * 60 + start.getMinutes() === startMinute
        && (endMinute === 1440 || end.getHours() * 60 + end.getMinutes() === endMinute)
    readonly property bool canSave: !saving && title.trim().length > 0 && validRange
        && !repeatForm.error && choices.some(c => c.value === calendarKey)
    readonly property int durationMinutes: validRange ? Math.round((end - start) / 60000) : 0

    function atMinute(value) {
        return new Date(day.getFullYear(), day.getMonth(), day.getDate(), 0, value)
    }
    function parseClock(input, isEnd = false) {
        let text = input.trim()
        if (isEnd && (text === "24:00" || firstMinute > 0 && text === formatClock(1440, false))) return 1440
        // Accept the displayed locale's time and common keyboard input such as 9, 09:15, 2 pm.
        const local = Date.fromLocaleTimeString(Format.locale, text, Locale.ShortFormat)
        if (!isNaN(local.getTime())) return local.getHours() * 60 + local.getMinutes()
        const match = /^(\d{1,2})(?::?(\d{2}))?\s*(am|pm)?$/i.exec(text)
        if (!match) return -1
        let hour = Number(match[1]), minute = Number(match[2] || 0)
        if (minute >= 60 || (match[3] ? hour < 1 || hour > 12 : hour > 23)) return -1
        if (match[3]) hour = hour % 12 + (match[3].toLowerCase() === "pm" ? 12 : 0)
        return hour * 60 + minute
    }
    function draftFields() {
        return { title, calendarKey, requestId, startText: startTime.text, endText: endTime.text,
            guestText: guestField.text, guestList: guestField.guests, addMeet, uncertain: uncertain || saving, errorText,
            repeat: { preset: repeatForm.preset, frequency: repeatForm.frequency, weekdays: repeatForm.weekdays,
                ending: repeatForm.ending, monthly: repeatForm.monthly, until: Qt.formatDate(repeatForm.until,"yyyy-MM-dd"),
                interval: repeatForm.intervalText, count: repeatForm.countText } }
    }
    function restoreFields(fields) {
        title = fields.title; calendarKey = fields.calendarKey; requestId = fields.requestId
        startTime.text = fields.startText; endTime.text = fields.endText
        guestField.reset(fields.guestList ?? []); guestField.text = fields.guestText; guestField.adding = !!fields.guestText
        addMeet = fields.addMeet; uncertain = fields.uncertain; errorText = fields.errorText
        const repeat = fields.repeat
        repeatForm.preset = repeat.preset; repeatForm.frequency = repeat.frequency; repeatForm.weekdays = repeat.weekdays
        repeatForm.ending = repeat.ending; repeatForm.monthly = repeat.monthly
        repeatForm.intervalText = repeat.interval; repeatForm.countText = repeat.count
        repeatForm.until = new Date(repeat.until+"T12:00:00")
        place(); open()
    }
    function begin(key, id) {
        calendarKey = key
        requestId = id
        title = ""
        guestField.reset([])
        addMeet = false
        repeatForm.reset()
        uncertain = false
        waitingForGoogle = false
        startTime.text = formatClock(firstMinute, false)
        endTime.text = formatClock(lastMinute, false)
        errorText = ""
        saving = false
        place()
        open()
    }
    function submit() {
        if (!canSave) return
        if (!guestField.commit()) { guestField.open(); return }
        saving = true
        errorText = ""
        saveRequested(calendarKey, title.trim(), start.getTime(), end.getTime(), requestId,
            JSON.stringify(guestField.emails), addMeet, repeatForm.rule ? JSON.stringify(repeatForm.rule) : "")
    }
    function finish(id, error, uncertainOutcome) {
        if (id !== requestId) return
        saving = false
        waitingForGoogle = false
        uncertain = !!uncertainOutcome
        errorText = error
        if (!error) close()
    }
    function preview() {
        if (validRange) timeEdited(startMinute, endMinute)
    }

    onOpened: titleInput.forceActiveFocus(Qt.PopupFocusReason)
    onClosed: dismissed()

    component TimeInput: T.TextField {
        id: field
        Layout.preferredWidth: Math.ceil(Math.max(metrics.advanceWidth("00:00"), metrics.advanceWidth(text))) + 2
        Layout.minimumWidth: 28
        implicitHeight: Theme.controlMd
        padding: 0
        FontMetrics { id: metrics; font: field.font }
        enabled: card.editing
        selectByMouse: true
        verticalAlignment: TextInput.AlignVCenter
        font: Theme.text.control.font
        color: Theme.fg
        renderType: Text.NativeRendering
        selectionColor: Theme.accentSoft; selectedTextColor: Theme.accentOnSoft
        onEditingFinished: card.preview()
        onAccepted: titleInput.forceActiveFocus()
        background: Rectangle {
            radius: Theme.radiusSm
            color: parent.hovered || parent.activeFocus ? Theme.surfaceRaisedHover : "transparent"
            FocusRing { visible: field.activeFocus; radius: parent.radius }
        }
    }

    contentItem: Flickable {
        id: scroll
        clip: true
        contentWidth: width; contentHeight: column.implicitHeight + card.verticalInset * 2
        boundsBehavior: Flickable.StopAtBounds
        ColumnLayout {
            id: column
            anchors { left: parent.left; right: parent.right; top: parent.top
                      leftMargin: card.formInset; rightMargin: card.formInset; topMargin: card.verticalInset }
            spacing: 0
            RowLayout {
                Layout.fillWidth: true; spacing: Theme.space2
                Layout.preferredHeight: Theme.controlMd
                Select {
                    Layout.fillWidth: true; Layout.minimumWidth: 0
                    variant: "inline"; constrainInlineWidth: true; label: qsTr("Calendar")
                    options: card.choices; value: card.calendarKey
                    enabled: card.editing
                    onActivated: key => card.calendarKey = key
                }
                IconButton {
                    text: qsTr("Close event editor"); icon.name: "x"; size: "sm"; kbd: "Esc"
                    enabled: !card.saving
                    onClicked: card.close()
                }
            }
            CalendarTitleInput {
                id: titleInput; objectName: "calendarDraftTitle"
                readOnly: !card.editing
                onAccepted: if (!inputMethodComposing) card.submit()
            }
            CalendarFormRow {
                Layout.topMargin: Theme.space2
                iconName: "calendar"
                Text {
                    Layout.fillWidth: true; Layout.preferredHeight: Theme.controlMd
                    font: Theme.text.label.font; color: Theme.fg
                    textFormat: Text.PlainText; renderType: Text.NativeRendering
                    verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight
                    text: Format.locale.toString(card.day, "dddd, MMMM d, yyyy")
                }
            }
            CalendarFormRow {
                TimeInput { id: startTime; objectName: "calendarDraftStart"; Accessible.name: qsTr("Start time") }
                Label { style: Theme.text.control; text: "–"; color: Theme.fgMuted }
                TimeInput { id: endTime; objectName: "calendarDraftEnd"; Accessible.name: qsTr("End time") }
                Label {
                    Layout.fillWidth: true; elide: Text.ElideRight
                    visible: card.validRange; color: Theme.fgMuted; style: Theme.text.caption
                    font.features: { "tnum": 1 }
                    text: Format.eventLength(card.durationMinutes)
                }
            }
            CalendarRecurrence {
                id: repeatForm; objectName: "calendarDraftRecurrence"
                Layout.fillWidth: true; day: card.day; enabled: card.editing
            }
            Rectangle { Layout.fillWidth: true; Layout.topMargin: Theme.space2; Layout.bottomMargin: Theme.space2; implicitHeight: 1; color: Theme.line }
            CalendarFormRow {
                iconName: "mail"
                CalendarGuestInput {
                    id: guestField
                    objectName: "calendarDraftGuests"
                    readOnly: !card.editing
                    organizerEmails: [card.choices.find(c => c.value === card.calendarKey)?.address].filter(Boolean)
                }
            }
            CalendarMeetButton {
                objectName: "calendarDraftMeet"
                added: card.addMeet
                enabled: card.editing
                onClicked: card.addMeet = !card.addMeet
            }
            RowLayout {
                visible: card.waitingForGoogle; Layout.fillWidth: true
                Label { Layout.fillWidth: true; text: qsTr("Waiting for Google…"); color: Theme.fgMuted }
                Button {
                    objectName: "calendarCancelWriteConsent"
                    size: "sm"; variant: "ghost"; text: qsTr("Cancel"); onClicked: card.cancelConsentRequested()
                }
            }
            Label {
                Layout.fillWidth: true; wrapMode: Text.WordWrap; color: Theme.danger
                visible: text.length > 0
                text: card.errorText || repeatForm.error || guestField.error || (card.validRange ? "" : qsTr("Choose an end time after the start."))
            }
            Rectangle { Layout.fillWidth: true; Layout.topMargin: Theme.space2; implicitHeight: 1; color: Theme.line }
            RowLayout {
                Layout.fillWidth: true; Layout.topMargin: Theme.space3
                Item { Layout.fillWidth: true }
                Button {
                    objectName: "calendarDraftSave"
                    variant: "primary"; text: card.uncertain ? qsTr("Retry") : card.guests.length || guestField.pending ? qsTr("Save & invite") : qsTr("Save"); enabled: card.canSave
                    loading: card.saving; loadingLabel: qsTr("Saving…")
                    onClicked: card.submit()
                }
            }
        }
        WheelScroller { flickable: scroll; enabled: scroll.contentHeight > scroll.height }
    }
}
