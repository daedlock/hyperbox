import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property double startMs: new Date(2024, 10, 3, 1, 25, 19, 321).getTime()
    readonly property double endMs: new Date(2024, 10, 3, 15, 0).getTime()
    readonly property var event: ({key:"e:1", title:"Team planning", guests:[], etag:"draft", startMs:startMs, endMs:endMs})
    property var writes: []
    TestEvent { id: input }
    QtObject {
        id: fake
        signal eventCreated(string id, string error, bool uncertain)
        signal writeConsentChanged(string id, bool waiting)
        property bool askForConsent: true
        property string pendingId
        function newEventId() { return "example" }
        function updateEvent(payload,id) {
            if (askForConsent) {
                pendingId = id
                writeConsentChanged(id, true)
            } else {
                test.writes.push(JSON.parse(payload))
                eventCreated(id, "", false)
            }
        }
        function cancelConsent() {
            askForConsent = false
            writeConsentChanged(pendingId, false)
            eventCreated(pendingId, "Calendar permission was cancelled.", false)
        }
    }
    CalendarEventEditor { id: editor; model:fake }
    function find(item, predicate) {
        if (!item) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const hit = find(child,predicate)
            if (hit) return hit
        }
        return null
    }
    function control(name) { return find(editor.contentItem, i => i.objectName === name) }
    function click(item) { if (!item) return false; input.mouseClick(item,item.width/2,item.height/2,Qt.LeftButton,Qt.NoModifier,-1); return true }
    // A failed check stops the test, as the rest of a step builds on it.
    function check(ok, text) { if (!ok) throw new Error(text) }
    function startButton() { return control("editEventStart") }
    function endButton() { return control("editEventEnd") }
    function pop() { return editor.schedulePicker }
    Component.onCompleted: editor.begin(event)
    StepDriver {
        id: driver
        interval: 60
        timeout: 7800
        steps: [
            { what: "the editor opens", until: () => editor.opened && test.startButton(),
              then: () => {
                  const startLabel = test.startButton().Accessible.name
                  const endLabel = test.endButton().Accessible.name
                  test.check(startLabel.includes("2024") && startLabel.includes("1:25 AM") && endLabel.includes("3:00 PM")
                      && startLabel.toLowerCase().includes("start") && endLabel.toLowerCase().includes("end"),
                      "accessible full dates and 12-hour times for both boundaries")
                  test.click(test.startButton())
              } },
            { what: "the start picker opens", until: () => test.pop()?.opened,
              then: () => {
                  const pop = test.pop()
                  test.check(pop.when.getTime() === test.startMs && !pop.error && pop.allowPast, "existing past instant including subminutes")
                  input.keyClick(Qt.Key_Left, Qt.NoModifier,-1)
                  input.keyClick(Qt.Key_Return, Qt.NoModifier,-1)
                  input.keyClick(Qt.Key_Escape, Qt.NoModifier,-1)
              } },
            { what: "Esc cancels the start picker", until: () => !test.pop().visible,
              then: () => {
                  test.check(editor.startValue.getTime() === test.startMs && test.startButton().activeFocus, "cancel preserves instant and focus")
                  test.click(test.endButton())
              } },
            { what: "the end picker opens", until: () => test.pop().opened,
              then: () => {
                  input.keyClick(Qt.Key_Tab, Qt.NoModifier,-1)
                  input.keyClick(Qt.Key_A, Qt.ControlModifier,-1)
                  for (const c of "4:45 pm") input.keyClickChar(c,Qt.NoModifier,-1)
                  test.check(test.pop().minutes === 16*60+45, "keyboard time input")
                  input.keyClick(Qt.Key_Return,Qt.NoModifier,-1)
              } },
            { what: "Apply closes the end picker", until: () => !test.pop().visible,
              then: () => {
                  test.check(editor.endValue.getHours() === 16 && editor.endValue.getMinutes() === 45, "Apply updates end")
                  test.click(test.control("saveEditedEvent"))
              } },
            { what: "the save waits for consent", until: () => editor.waiting,
              then: () => {
                  const cancel = test.find(editor.contentItem, i => i.visible && i.text === "Cancel sign-in" && i.clicked !== undefined)
                  test.check(test.click(cancel) && !test.writes.length, "cancel consent before any edit is written")
              } },
            { what: "the cancelled consent keeps the edit", until: () => editor.visible && !editor.waiting && !editor.saving,
              then: () => {
                  test.check(editor.failure && editor.endValue.getHours() === 16 && editor.endValue.getMinutes() === 45 &&
                      test.control("editEventTitle").text === "Team planning", "cancelled permission discarded the edit")
                  test.click(test.control("saveEditedEvent"))
              } },
            { what: "the edit is saved", until: () => !editor.visible,
              then: () => {
                  const writes = test.writes
                  test.check(writes[0]?.startMs === test.startMs && writes[0]?.endMs === new Date(2024,10,3,16,45).getTime(), "edit only end preserves original start instant")
                  editor.begin(Object.assign({}, test.event, {allDay:true,startDate:"2024-03-08",endDate:"2024-03-11"}))
              } },
            { what: "the all-day editor opens", until: () => editor.opened,
              then: () => test.click(test.endButton()) },
            { what: "the all-day end picker opens", until: () => test.pop().opened,
              then: () => {
                  const pop = test.pop()
                  test.check(pop.dateOnly && pop.day.getDate() === 10 && !test.find(pop.contentItem,i => i.visible && i.Accessible.name === "Time" && i.inputMethodHints !== undefined),
                      "all-day inclusive last day without a time field")
                  input.keyClick(Qt.Key_Right,Qt.NoModifier,-1)
                  input.keyClick(Qt.Key_Space,Qt.NoModifier,-1)
                  test.click(test.find(pop.contentItem,i => i.text === "Apply" && i.clicked !== undefined))
              } },
            { what: "Apply closes the all-day picker", until: () => !test.pop().visible,
              then: () => test.click(test.control("saveEditedEvent")) },
            { what: "the all-day edit is saved", until: () => !editor.visible,
              then: () => {
                  const writes = test.writes
                  test.check(writes[1]?.startDate === "2024-03-08" && writes[1]?.endDate === "2024-03-12", "save restores exclusive all-day end")
                  console.info("PASS: compact editor date picker, consent recovery and all-day boundaries")
              } },
        ]
    }
}
