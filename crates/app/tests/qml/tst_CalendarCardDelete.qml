import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Delete, and the Backspace that the delete key of a Mac laptop
// sends, ask to delete the event whose card is open, as they do on the event itself. On an event
// that the person cannot change they do nothing.
Item {
    id: test
    readonly property bool busy: driver.busy
    TestEvent { id: input }
    CalendarWeekPage { id: page; anchors.fill: parent; weekModel: fake; demoMode: true }
    QtObject {
        id: fake
        property string initialDate: "2026-11-12"
        property string weekJson: "{}"
        property string error: ""
        property bool onlineMode: false
        property int writes: 0
        signal calendarStatus(string key, string state, string message)
        signal openConsent(string url)
        signal refreshFinished(string key, string start, string state, string message, real retryAfterSeconds)
        signal eventCreated(string requestId, string error, bool uncertain)
        signal writeConsentChanged(string requestId, bool waiting)
        function newEventId() { return "card-delete" }
        function actOnEvent(key, etag, verb, scope, id) { ++writes }
        function loadWeek(start, scope, hidden) {
            const events = ["own", "other"].map((role, i) => ({
                role, key: "e:" + i, accountId: 1, calendarKey: "c:1", account: "Work", calendar: "Team", title: role,
                column: 0, columns: 1, tone: 1, shade: 1, day: 2, span: 1, startMinute: 600 + 60 * i, endMinute: 660 + 60 * i,
                startMs: new Date(2026, 10, 11, 10 + i).getTime(), endMs: new Date(2026, 10, 11, 11 + i).getTime(), allDay: false,
                startDate: "2026-11-11", endDate: "2026-11-11", etag: "rev", guests: [], response: "yes",
                recurringInstance: false, pending: false, webUrl: "", joinUrl: "", meetingProvider: "",
                canRemove: false, canRespond: false, editable: role === "own", cancelled: false
            }))
            weekJson = JSON.stringify({ startDate: start, accounts: [{ key: "a:1", name: "Work", tone: 1,
                calendars: [{ key: "c:1", name: "Team", shade: 1, writable: true, primary: true }] }], events })
        }
    }
    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function popup(name) { return find(page, i => i.item?.objectName === name)?.item }
    function block(role) { return find(page, i => i.visible && i.clicked !== undefined && i.occurrence?.role === role) }
    function check(ok, what) { if (!ok) throw new Error(what) }
    function press(key) { input.keyClick(key, Qt.NoModifier, -1) }
    readonly property bool rests: !popup("eventDetailsCard")?.visible && !popup("calendarEventAction")?.visible

    function asks(name, code) {
        return [
            { what: name + ": the event", until: () => test.rests && block("own"), then: () => {
                  block("own").forceActiveFocus(Qt.TabFocusReason)
                  press(Qt.Key_Return)
              } },
            { what: name + ": its card", until: () => popup("eventDetailsCard")?.opened, then: () => press(code) },
            { what: name + " asks to delete it", until: () => popup("calendarEventAction")?.opened && popup("calendarEventAction").deleting, then: () => {
                  check(fake.writes === 0, "nothing is deleted before the answer")
                  press(Qt.Key_Escape)
              } },
        ]
    }
    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            ...test.asks("Delete", Qt.Key_Delete),
            ...test.asks("Backspace", Qt.Key_Backspace),
            { what: "the event of someone else", until: () => test.rests && block("other"), then: () => {
                  block("other").forceActiveFocus(Qt.TabFocusReason)
                  press(Qt.Key_Return)
              } },
            { what: "its card", until: () => popup("eventDetailsCard")?.opened, then: () => {
                  press(Qt.Key_Delete)
                  check(popup("eventDetailsCard").opened && !popup("calendarEventAction")?.visible, "Delete does nothing there")
              } },
        ]
    }
}
