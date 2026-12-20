import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

Item {
    id: test
    readonly property bool busy: driver.busy
    TestEvent { id: input }
    CalendarWeekPage { id: week; anchors.fill: parent; demoMode: true; weekModel: fake }
    QtObject {
        id: fake
        property string initialDate: "2026-11-12"
        property string weekJson: "{}"
        property string error: ""
        property bool onlineMode: false
        property var writes: []
        property int serial: 0
        signal calendarStatus(string key, string state, string message)
        signal openConsent(string url)
        signal refreshFinished(string key, string start, string state, string message, real retryAfterSeconds)
        signal meetCreationFailed()
        signal eventCreated(string requestId, string error, bool uncertain)
        signal writeConsentChanged(string requestId, bool waiting)
        property string waiting: ""
        function cancelConsent() {
            writeConsentChanged(waiting, false)
            eventCreated(waiting, "Calendar permission was cancelled.", false)
            waiting = ""
        }
        function newEventId() { return "fake-" + ++serial }
        function loadMonth(start, scope, hidden) {
            loadWeek(start, scope, hidden)
            const data = JSON.parse(weekJson)
            data.events = scope === "c:1" ? [] : [Object.assign({}, data.events[0], {day: 27, span: 2, allDay: true})]
            weekJson = JSON.stringify(data)
        }
        function loadWeek(start, scope, hidden) {
            const busyEvent = {key:"e:1",calendarKey:"c:2",calendar:"My events",account:"Work",
                title:"Existing event",day:2,startMinute:600,endMinute:660,startMs:Date.UTC(2026,10,11,10),
                endMs:Date.UTC(2026,10,11,11),startDate:"2026-11-11",endDate:"2026-11-11",
                column:0,columns:1,tone:1,shade:2,editable:true,span:1,allDay:false,pending:false,cancelled:false,guests:[],role:"viewer",response:"",location:"",notes:""}
            weekJson = JSON.stringify({startDate: start, accounts: [
                {key:"a:1",name:"Work",tone:1,calendars:[
                    {key:"c:1",name:"Read only",shade:1,writable:false},
                    {key:"c:2",name:"My events",shade:2,writable:true,primary:true}]}], events:[busyEvent]})
        }
        function createEvent(key, title, from, until, id, guests, meet) {
            writes = writes.concat([{key, title, from, until, id, guests, meet}])
            eventCreated(id, "", false)
        }
        function createAllDayEvent(key, title, startDate, endDate, id, guests, meet, recurrence) {
            writes = writes.concat([{key, title, startDate, endDate, id, guests, meet, recurrence, allDay: true}])
            eventCreated(id, "", false)
        }
    }

    // A day of the mini month on the screen.
    function dayButton(d, m) {
        const side = find(week, item => item.objectName === "calendarWeekSidebar")
        return find(side, item => item.visible && item.dateValue?.getDate() === d && item.dateValue.getMonth() === m)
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
    // A failed check stops the test, as the rest of a step builds on it.
    function check(ok, text) {
        if (!ok) throw new Error(text)
    }
    function plane() { return find(week, item => item.objectName === "calendarSlotInput") }
    function card() { return find(week, item => item.item?.objectName === "calendarQuickCreate")?.item }
    function inCard(name) { return find(card().contentItem, item => item.objectName === name) }
    // The slot at 10:00 on the first day.
    function slotX() { return plane().width / 14 }
    function slotY() { return 10 * week.hourHeight }

    StepDriver {
        id: driver
        interval: 50
        timeout: 6500
        steps: [
            { what: "click a free slot", until: () => test.plane()?.enabled,
              then: () => input.mouseClick(test.plane(), test.slotX(), test.slotY(), Qt.LeftButton, Qt.NoModifier, -1) },
            { what: "turn on All day by its label", until: () => test.card()?.opened,
              then: () => {
                  for (const c of "offsite") input.keyClickChar(c, Qt.NoModifier, -1)
                  const toggle = test.inCard("calendarDraftAllDay")
                  test.check(toggle?.visible && !toggle.checked && test.inCard("calendarDraftStart").visible, "the times show while All day is off")
                  // The label, at the control's right end, toggles the box too.
                  input.mouseClick(toggle, toggle.width - 4, toggle.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                  test.check(test.card().allDay && toggle.checked, "a click on the label turns All day on")
                  test.check(!test.inCard("calendarDraftStart").visible, "All day hides the times")
              } },
            { what: "Space turns it off and on again",
              then: () => {
                  const toggle = test.inCard("calendarDraftAllDay")
                  toggle.forceActiveFocus(Qt.TabFocusReason)
                  input.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
                  test.check(!test.card().allDay && test.inCard("calendarDraftStart").visible, "Space turns All day off")
                  input.mouseClick(toggle, 7, toggle.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                  test.check(test.card().allDay, "a click on the box turns All day on")
                  input.mouseClick(test.inCard("calendarDraftSave"), 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the save sends the day, not times", until: () => !test.card().visible,
              then: () => {
                  const w = fake.writes[0]
                  test.check(fake.writes.length === 1 && w.allDay && w.title === "offsite" && w.key === "c:2"
                             && w.startDate === "2026-11-09" && w.endDate === "2026-11-10" && w.recurrence === "",
                             "all-day save: " + JSON.stringify(w))
              } },
            { what: "a new draft starts with All day off",
              then: () => input.mouseClick(test.plane(), test.slotX(), test.slotY(), Qt.LeftButton, Qt.NoModifier, -1) },
            { what: "check and close", until: () => test.card()?.opened,
              then: () => {
                  test.check(!test.card().allDay && test.inCard("calendarDraftStart").visible, "All day resets for a new event")
                  input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } }
        ]
    }
}
