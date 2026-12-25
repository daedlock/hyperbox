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
            writes = writes.concat([{key:key, title:title, from:from, until:until, id:id,guests:guests,meet:meet}])
            if (writes.length === 1) { waiting = id; writeConsentChanged(id,true) }
            else {
                if (writes.length === 3) meetCreationFailed()
                eventCreated(id, writes.length === 2 ? "Try again." : "", writes.length === 2)
            }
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
        // The old step timer allowed 130 ticks of 50 ms.
        timeout: 6500
        steps: [
            { what: "click a free slot", until: () => test.plane()?.enabled,
              then: () => input.mouseClick(test.plane(), test.slotX(), test.slotY(), Qt.LeftButton, Qt.NoModifier, -1) },
            { what: "quick create opens", until: () => test.card()?.opened,
              then: () => {
                  const card = test.card()
                  test.check(card.durationMinutes === 60 && card.calendarKey === "c:2", "default duration and writable calendar")
                  input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "escape cancels an upward drag", until: () => !test.card()?.visible,
              then: () => {
                  const plane = test.plane(), px = test.slotX(), py = test.slotY()
                  input.mousePress(plane, px, py, Qt.LeftButton, Qt.NoModifier, -1)
                  input.mouseMove(plane, px, py - week.hourHeight, -1, Qt.LeftButton, Qt.NoModifier)
                  test.check(week.draftLast - week.draftFirst === 60, "upward drag selects exactly one hour")
                  input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
                  input.mouseRelease(plane, px, py - week.hourHeight, Qt.LeftButton, Qt.NoModifier, -1)
                  test.check(!week.pickingSlot && !week.creating && fake.writes.length === 0, "escape cancels drag")
              } },
            { what: "drag 90 minutes",
              then: () => {
                  const plane = test.plane(), px = test.slotX(), py = test.slotY()
                  input.mousePress(plane, px, py, Qt.LeftButton, Qt.NoModifier, -1)
                  input.mouseMove(plane, px, py + week.hourHeight * 1.5, -1, Qt.LeftButton, Qt.NoModifier)
                  test.check(week.pickingSlot && week.draftLast - week.draftFirst === 90, "native drag selects 90 minutes")
                  input.mouseRelease(plane, px, py + week.hourHeight * 1.5, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "type the title and a guest, then save", until: () => test.card()?.opened,
              then: () => {
                  const card = test.card()
                  for (const c of "planning") input.keyClickChar(c, Qt.NoModifier, -1)
                  test.check(card.title === "planning", "event title starts focused")
                  const guests = test.inCard("calendarDraftGuests")
                  input.mouseClick(guests, 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
                  for (const c of "guest@example.com") input.keyClickChar(c, Qt.NoModifier, -1)
                  input.mouseClick(test.inCard("calendarDraftMeet"), 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
                  const save = test.inCard("calendarDraftSave")
                  test.check(save.enabled && save.text === "Save & invite", "valid guest enables invite: " + guests.text)
                  input.mouseClick(save, 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "cancel the consent",
              then: () => {
                  const card = test.card()
                  test.check(card.waitingForGoogle && card.saving, "consent shown on editor")
                  input.mouseClick(test.inCard("calendarCancelWriteConsent"), 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
                  test.check(!card.waitingForGoogle && card.editing && card.title === "planning", "consent cancellation preserves editable draft")
              } },
            { what: "an ambiguous save, then a retry",
              then: () => {
                  const card = test.card()
                  const save = test.inCard("calendarDraftSave")
                  input.mouseClick(save, 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
                  test.check(card.opened && card.errorText === "Try again." && card.canSave && !card.editing, "ambiguous save retains locked draft")
                  input.mouseClick(save, 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the retry saves; dismiss the Meet warning", until: () => !test.card().visible,
              then: () => {
                  const [first, attempt, retry] = fake.writes
                  test.check(first?.id && first.id === retry?.id && attempt.guests === retry.guests && retry.guests === '["guest@example.com"]'
                             && retry.meet && retry.key === "c:2" && retry.title === "planning"
                             && retry.until - retry.from === 90 * 60000, "retry retains time, guest and Meet under stable ID")
                  const warning = test.find(week, item => item.visible && item.tone === "warning"
                                            && item.text.startsWith("Event saved. Google could not create the Meet link."))
                  test.check(!!warning, "saved event must show the failed Meet warning")
                  const dismiss = test.find(warning, item => item.visible && item.clicked !== undefined && item.text === "Dismiss")
                  test.check(!!dismiss, "Meet warning has a dismiss action")
                  input.mouseClick(dismiss, dismiss.width / 2, dismiss.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                  test.check(!warning.visible && fake.writes.length === 3, "dismissing Meet warning must not re-submit the event")
                  // The old step returned here without a block and failed on its next tick (the warning is gone).
                  const block = test.find(week, item => item.occurrence?.key === "e:1")
                  test.check(!!block, "the existing event shows")
                  input.mouseClick(block, 6, 6, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "event details open", until: () => test.find(week, item => item.item?.objectName === "eventDetailsCard")?.item?.opened,
              then: () => {
                  const details = test.find(week, item => item.item?.objectName === "eventDetailsCard").item
                  test.check(details.event.key === "e:1" && !week.creating, "busy slots open existing events")
                  input.keyClick(Qt.Key_M, Qt.NoModifier, -1)
                  test.check(week.viewMode === "week", "view keys stay with event details")
                  input.keyClick(Qt.Key_E, Qt.NoModifier, -1)
              } },
            { what: "the editor owns D", until: () => week.editing,
              then: () => {
                  input.keyClick(Qt.Key_D, Qt.NoModifier, -1)
                  test.check(week.viewMode === "week" && !week.creating, "editor owns text shortcuts")
                  week.visible = false
              } },
            { what: "view keys, scopes and search",
              then: () => {
                  test.check(!week.editing, "hidden calendar closes event editor")
                  week.visible = true
                  week.forceActiveFocus()
                  input.keyClick(Qt.Key_D, Qt.NoModifier, -1)
                  test.check(week.viewMode === "day", "D opens day")
                  const side = test.find(week, item => item.objectName === "calendarWeekSidebar")
                  const dayButton = test.dayButton
                  test.check(dayButton(12,10)?.within && !dayButton(11,10)?.within, "Day highlights only the chosen date")
                  input.keyClick(Qt.Key_M, Qt.NoModifier, -1)
                  test.check(week.viewMode === "month", "M opens month")
                  test.check(week.week.startDate === "2026-10-26" && side.monthShown.getMonth() === 10 && dayButton(30,10)?.within
                      && !dayButton(31,9)?.within, "Month follows November focus")
              } },
            { what: "scoped busy marks across the entire month grid", until: () => test.dayButton(22,10)?.count === 1 && test.dayButton(23,10)?.count === 1,
              then: () => week.chooseScope("c:1") },
            // The mini month reads its marks once after a change (before the next frame).
            { what: "mini month follows scoped event counts",
              until: () => test.dayButton(22, 10)?.count === 0,
              then: () => {
                  const dayButton = test.dayButton
                  week.chooseScope("")
                  input.keyClick(Qt.Key_W, Qt.NoModifier, -1)
                  test.check(week.viewMode === "week" && dayButton(9,10)?.within && dayButton(15,10)?.within && !dayButton(16,10)?.within, "W highlights the seven-day week")
                  input.keyClick(Qt.Key_Slash, Qt.NoModifier, -1)
                  input.keyClickChar("d", Qt.NoModifier, -1)
                  input.keyClickChar("n", Qt.NoModifier, -1)
                  test.check(week.searchText === "dn" && !week.creating && week.viewMode === "week", "search owns text shortcuts")
                  test.plane().forceActiveFocus(Qt.TabFocusReason)
                  input.keyClick(Qt.Key_N, Qt.NoModifier, -1)
              } },
            { what: "N opens a draft", until: () => test.card().opened,
              then: () => {
                  input.keyClickChar("m", Qt.NoModifier, -1)
                  input.keyClickChar("j", Qt.NoModifier, -1)
                  test.check(test.card().title === "mj" && week.viewMode === "week", "N opens a draft and its title owns text shortcuts")
                  input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "a read-only scope",
              then: () => {
                  week.chooseScope("c:1")
                  test.check(!week.defaultCalendar, "read-only scope cannot write to another calendar")
              } },
        ]
    }
}
