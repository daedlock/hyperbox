import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui

// Guests capture: quick create (left) and the editor (right), each with three guests entered
// through the real keys. hyperbox-capture file://…/CalendarGuests.qml out.png 1280 800 dark
Rectangle {
    id: root
    color: Theme.canvas
    property bool busy: true
    property int step: 0
    readonly property date day: new Date(2026, 10, 12, 12)
    TestEvent { id: input }
    QtObject {
        id: fakeModel
        function newEventId() { return "44444444444444444444444444444444" }
        function updateEvent(json, id) {}
        signal eventCreated(string id, string error, bool uncertain)
        signal writeConsentChanged(string id, bool waiting)
    }
    Item { id: left; x: 40; y: 40; width: 2; height: 2 }
    Item { id: right; x: 1236; y: 40; width: 2; height: 2 }
    CalendarQuickCreate {
        id: create
        anchorItem: left
        day: root.day; firstMinute: 960; lastMinute: 1005; calendarKey: ""
        choices: [{value: "c:1", label: "Team", hint: "Work", account: 1, address: "me@example.com"}]
        formatClock: minute => Qt.formatTime(new Date(2026, 10, 12, 0, minute), "h:mm AP")
    }
    CalendarEventEditor { id: edit; model: fakeModel; ownAddress: "me@example.com" }
    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function type(text) { for (const c of text) input.keyClickChar(c, Qt.NoModifier, -1) }
    function click(item) { input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    Component.onCompleted: create.begin("c:1", "55555555555555555555555555555555")
    Timer {
        interval: 100; repeat: true; running: root.busy
        onTriggered: {
            if (root.step === 0 && create.opened) {
                root.type("Design handoff")
                root.click(root.find(create.contentItem, i => i.objectName === "addGuest"))
                root.type("Lina Haddad <lina@example.com>, omar@example.org; dana@example.net")
                input.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
                root.click(root.find(create.contentItem, i => i.objectName === "calendarDraftTitle"))
                edit.begin({key: "e:1", title: "Design review", etag: "\"v1\"", calendar: "Team", account: "Work", tone: 2,
                    recurringInstance: false, allDay: false, startMs: Date.UTC(2026, 10, 12, 14), endMs: Date.UTC(2026, 10, 12, 15),
                    guests: [{email: "me@example.com", name: "me@example.com", status: "organizer"},
                             {email: "lina@example.com", name: "Lina Haddad", status: "accepted"},
                             {email: "omar@example.org", name: "Omar Said", status: "unanswered"}]}, right)
                root.step = 1
            } else if (root.step === 1 && edit.opened) {
                root.click(root.find(edit.contentItem, i => i.objectName === "addGuest"))
                root.type("dana@example.net")
                input.keyClick(Qt.Key_Tab, Qt.NoModifier, -1)
                root.click(root.find(edit.contentItem, i => i.objectName === "editEventTitle"))
                root.step = 2
            } else if (root.step === 2) {
                root.busy = false
            }
        }
    }
}
