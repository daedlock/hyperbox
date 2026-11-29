import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

Item {
    id: test
    readonly property bool busy: driver.busy
    property var createTitle
    property var createValues
    readonly property date day: new Date(2026, 10, 17, 12)
    readonly property string calendarName: "A long shared calendar name for the whole design department"
    readonly property string accountName: "shared-calendar-owner@example.org"

    TestEvent { id: input }
    QtObject {
        id: fakeModel
        function newEventId() { return "layout" }
        signal eventCreated(string id, string error, bool uncertain)
        signal writeConsentChanged(string id, bool waiting)
    }
    Item { id: eventAnchor; x: 10; y: 10; width: 2; height: 2 }
    CalendarQuickCreate {
        id: create
        anchorItem: eventAnchor
        day: test.day
        firstMinute: 405
        lastMinute: 465
        calendarKey: ""
        choices: [{value:"c:1", label:test.calendarName, hint:test.accountName, account:1}]
        formatClock: minute => Qt.formatTime(new Date(2026,10,17,0,minute), "h:mm AP")
    }
    CalendarEventEditor { id: edit; model: fakeModel }

    function find(item, predicate) {
        if (!item) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const found = find(child, predicate)
            if (found) return found
        }
        return null
    }
    function requireItem(parent, predicate, description) {
        const found = find(parent, predicate)
        if (!found) throw new Error("missing " + description)
        return found
    }
    function named(card, name) {
        return requireItem(card.contentItem, i => i.objectName === name, name)
    }
    function check(ok, message) {
        if (!ok) throw new Error(message)
    }
    function near(a, b, what) {
        check(Number.isFinite(a) && Number.isFinite(b) && Math.abs(a-b) <= 1,
              what + " expected " + b + " px, observed " + a + " px")
    }
    function pos(card, item, dx = 0, dy = 0) {
        return item.mapToItem(card.contentItem, dx, dy)
    }
    function verifyHeader(card) {
        const close = requireItem(card.contentItem, i => i.text === "Close event editor" && i.clicked !== undefined, "close button")
        const label = requireItem(card.contentItem, i => i.truncated !== undefined && i.text?.includes(calendarName), "long calendar name")
        check(label.truncated, "long calendar name must elide")
        check(pos(card,label,label.width).x <= pos(card,close).x, "long calendar name overlaps Close")
        check(pos(card,close,close.width).x <= card.width, "Close extends outside card")
        if (card === create) {
            const picker = requireItem(card.contentItem, i => i.label === "Calendar" && i.trigger, "calendar selector")
            check(pos(card,picker.trigger,picker.trigger.width).x <= pos(card,close).x,
                  "long calendar selector covers Close")
        }
    }
    function verifyGuest(card, field) {
        const add = requireItem(field, i => i.objectName === "addGuest", "Add guests button")
        const label = requireItem(add, i => i.text === "Add guests" && i.truncated !== undefined, "Add guests label")
        check(add.visible && label.visible, "an empty guest row shows Add guests")
        near(pos(card,label).x,pos(card,field).x,"Add guests left edge")
        add.forceActiveFocus(Qt.TabFocusReason)
        input.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
        const entry = requireItem(field, i => i.objectName === "guestInput", "guest input")
        const prompt = requireItem(entry, i => i.text === "Name or email", "guest prompt")
        check(entry.activeFocus && prompt.visible && !add.visible, "Add guests opens the input with its prompt")
        // The text line from the cursor, where Qt draws the text: the input's baselineOffset can
        // keep an old height (13 px in a 32 px field), and the prompt once followed it.
        const promptLine = pos(card,prompt,0,prompt.height / 2)
        near(promptLine.x,pos(card,field).x,"guest prompt left edge")
        input.keyClickChar("a", Qt.NoModifier, -1)
        check(entry.text === "a" && !prompt.visible, "typed character replaces the prompt")
        const typedLine = pos(card,entry,entry.leftPadding,entry.cursorRectangle.y + entry.cursorRectangle.height / 2)
        near(typedLine.x,promptLine.x,"guest text left edge")
        near(typedLine.y,promptLine.y,"guest text line")
        input.keyClick(Qt.Key_Backspace, Qt.NoModifier, -1)
        check(entry.text === "" && prompt.visible, "clearing the guest field restores its prompt")
        input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
        check(card.visible && add.visible && add.activeFocus && !entry.visible, "Escape closes the input, not the form")
    }
    function verifyForm(card, editing) {
        verifyHeader(card)
        const title = named(card, editing ? "editEventTitle" : "calendarDraftTitle")
        const start = named(card, editing ? "editEventStart" : "calendarDraftStart")
        const guests = named(card, editing ? "editGuestAddress" : "calendarDraftGuests")
        const date = editing ? named(card,"editEventDate")
            : requireItem(card.contentItem, i => i.text?.includes("2026") && i.truncated !== undefined, "event date")
        const meet = requireItem(card.contentItem, i => i.text === "Add Google Meet" && i.truncated !== undefined, "Meet action label")
        const valueX = pos(card,start).x
        for (const field of [date,guests,meet]) near(pos(card,field).x,valueX,"form value column")
        near(valueX - pos(card,title).x,28,"icon and text column offset")
        verifyGuest(card,guests)
        if (!editing) {
            createTitle = pos(card,title)
            createValues = valueX
        } else {
            near(pos(card,title).x,createTitle.x,"create/edit title left edge")
            near(pos(card,title).y,createTitle.y,"create/edit title top")
            near(valueX,createValues,"create/edit shared value column")
        }
    }
    Component.onCompleted: create.begin("c:1","layout")
    // The old limit was for the whole test, not for each step.
    Timer { interval: 4320; running: true; onTriggered: if (driver.busy) driver.fail("calendar form alignment timed out") }
    StepDriver {
        id: driver
        interval: 24
        timeout: 4320
        steps: [
            { what: "the quick create form lines up", until: () => create.opened,
              then: () => {
                  test.verifyForm(create,false)
                  create.close()
              } },
            { what: "the quick create form closes", until: () => !create.visible,
              then: () => edit.begin({key:"e:1", title:"Review", calendar:test.calendarName, account:test.accountName,
                  tone:1, recurringInstance:false, allDay:false, startMs:test.day.getTime(),
                  endMs:test.day.getTime()+3600000, guests:[]}, eventAnchor) },
            { what: "the event editor lines up with the quick create form", until: () => edit.opened,
              then: () => {
                  test.verifyForm(edit,true)
                  edit.close()
              } },
            { what: "the event editor closes", until: () => !edit.visible },
        ]
    }
}
