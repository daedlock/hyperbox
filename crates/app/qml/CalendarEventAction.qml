import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

CalendarQuickCard {
    id: panel
    objectName: "calendarEventAction"
    required property var model
    property var occurrence
    property var openCalendar: url => Qt.openUrlExternally(url)
    property bool handoffFailed: false
    signal completed(string message)
    property string action
    property string scope: "this"
    property string requestId
    property string failure
    property bool saving: false
    property bool waiting: false
    property bool uncertain: false
    readonly property bool deleting: action === "delete"
    readonly property bool removing: action === "remove"
    readonly property bool recurring: occurrence?.recurringInstance === true
    readonly property string responseText: action === "accepted" ? qsTr("Yes") : action === "tentative" ? qsTr("Maybe") : qsTr("No")
    bodyHeight: form.implicitHeight
    blockDismissal: saving

    function begin(anchor, point, event, verb) {
        anchorItem = anchor
        anchorPoint = point
        occurrence = event
        action = verb
        scope = "this"
        requestId = model.newEventId()
        saving = false
        waiting = false
        uncertain = false
        failure = ""
        handoffFailed = false
        place()
        open()
        if (!deleting && !removing && occurrence.recurringInstance === false) submit()
    }
    function submit() {
        if (saving) return
        saving = true
        failure = ""
        if (!uncertain) Analytics.count(deleting ? "event_delete" : removing ? "event_remove" : "invite_reply", "calendar")
        model.actOnEvent(occurrence.key, occurrence.etag ?? "", action, scope, requestId)
    }
    Connections {
        target: panel.model
        ignoreUnknownSignals: true
        function onWriteConsentChanged(id, value) {
            if (panel.visible && id === panel.requestId) panel.waiting = value
        }
        function onEventCreated(id, error, ambiguous) {
            if (!panel.visible || id !== panel.requestId) return
            panel.saving = false
            panel.waiting = false
            panel.failure = error
            panel.uncertain = ambiguous === true
            if (!error) {
                panel.close()
                panel.completed(panel.removing ? qsTr("Removed from your calendar.") : panel.deleting ? qsTr("Event deleted.") : qsTr("Response sent."))
            }
        }
    }
    onOpened: cancel.forceActiveFocus(Qt.PopupFocusReason)
    onClosed: {
        if (anchorItem?.visible) anchorItem.forceActiveFocus(Qt.PopupFocusReason)
        anchorItem = null
        anchorPoint = null
    }
    contentItem: Flickable {
        id: scroller
        clip: true
        contentWidth: width
        contentHeight: form.implicitHeight + 28
        boundsBehavior: Flickable.StopAtBounds
        ColumnLayout {
            id: form
            anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 22; rightMargin: 22; topMargin: 14 }
            spacing: 9
            Label { Layout.fillWidth: true; style: Theme.text.title; text: panel.removing ? qsTr("Remove from my calendar?") : panel.deleting ? qsTr("Delete event?") : qsTr("Respond %1?").arg(panel.responseText) }
            Label { Layout.fillWidth: true; wrapMode: Text.WordWrap; text: panel.occurrence?.title ?? "" }
            Select {
                objectName: "calendarActionScope"
                visible: panel.recurring && !panel.removing
                enabled: !panel.saving && !panel.uncertain
                Layout.fillWidth: true
                label: qsTr("Apply to")
                options: {
                    const list = [{ value: "this", label: qsTr("This event") }]
                    list.push({ value: "following", label: qsTr("This and following events") })
                    list.push({ value: "all", label: qsTr("All events in the series") })
                    return list
                }
                value: panel.scope
                onActivated: value => panel.scope = value
            }
            Label {
                Layout.fillWidth: true; wrapMode: Text.WordWrap; color: Theme.fgMuted
                visible: text.length > 0
                text: panel.waiting ? qsTr("Waiting for Google…")
                    : panel.removing ? qsTr("This removes only this event from your calendar. The organizer may see a declined response.")
                    : panel.deleting && panel.occurrence?.guests?.some(g => g.status !== "organizer") ? qsTr("Guests will receive a cancellation.")
                    : panel.occurrence?.recurringInstance == null ? qsTr("Changes apply only to this event.") : ""
            }
            Label {
                Layout.fillWidth: true; wrapMode: Text.WordWrap; color: Theme.danger
                visible: panel.failure.length > 0; text: panel.failure
            }
            Button {
                visible: !!panel.failure && panel.scope === "following" && !panel.removing
                variant: "ghost"; icon.name: "external"; text: qsTr("Open in Google Calendar")
                onClicked: panel.handoffFailed = !panel.openCalendar(panel.occurrence?.webUrl || "https://calendar.google.com/calendar/")
            }
            Label {
                visible: panel.handoffFailed; Layout.fillWidth: true; wrapMode: Text.WordWrap
                color: Theme.danger; text: qsTr("Could not open Google Calendar.")
            }
            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                Button { id: cancel; variant: "ghost"; text: panel.waiting ? qsTr("Cancel sign-in") : qsTr("Cancel"); enabled: panel.waiting || !panel.saving; onClicked: panel.waiting ? panel.model.cancelConsent() : panel.close() }
                Button {
                    objectName: "calendarActionConfirm"
                    variant: panel.deleting || panel.removing ? "danger" : "primary"
                    enabled: !panel.saving; loading: panel.saving
                    text: panel.uncertain ? qsTr("Retry") : panel.removing ? qsTr("Remove") : panel.deleting ? qsTr("Delete") : qsTr("Send response")
                    onClicked: panel.submit()
                }
            }
        }
        WheelScroller { flickable: scroller; enabled: scroller.contentHeight > scroller.height }
    }
}
