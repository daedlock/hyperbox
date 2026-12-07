import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui

// Guests capture on the app's week page and the demo store (no real account): quick create from
// a dragged slot with three guests, or (an out file name with "edit") the editor of a saved event
// with three guests. The page's own wiring gives the account address, so typing it gets the
// organizer note before the guests go in. Prints "WALK: …" lines; a failed check is an error.
//   hyperbox-capture file://…/CalendarGuestsWeek.qml create-dark.png 1280 800 dark
Item {
    id: test
    readonly property bool editing: String(Qt.application.arguments[2]).includes("edit")
    property bool busy: true
    property int step: 0
    property int tries: 0
    property bool inStep: false
    property string own
    TestEvent { id: input }
    CalendarWeekPage { id: calendar; anchors.fill: parent; gravatar: false }

    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function popup(name) { return find(calendar, i => i.item?.objectName === name)?.item }
    function named(parent, name) { return find(parent, i => i.objectName === name) }
    function button(parent, label) { return find(parent, i => i.visible && i.clicked !== undefined && i.text === label) }
    function block(title) { return find(calendar, i => i.visible && i.occurrence?.title === title && i.clicked !== undefined) }
    function click(item) {
        if (!item?.visible || !item.enabled) return false
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        return true
    }
    function type(text) { for (const c of text) input.keyClickChar(c, Qt.NoModifier, -1) }
    function key(code) { input.keyClick(code, Qt.NoModifier, -1) }
    function check(ok, text) {
        if (!ok) { console.error("FAIL step " + step + ": " + text); busy = false }
        return ok
    }
    // The own address, three guests one after another (Enter, Tab, comma).
    function addGuests(card, row) {
        if (!check(click(named(card.contentItem, "addGuest")), "Add guests")) return false
        type(own); key(Qt.Key_Return)
        if (!check(row.note === own + " is the organizer of this event." && !row.guests.length, "own address: " + row.note)) return false
        console.info("WALK: own address " + own + " -> note: " + row.note)
        type("Lina Haddad <lina@example.com>"); key(Qt.Key_Return)
        type("omar@example.org"); key(Qt.Key_Tab)
        type("dana@example.net,")
        if (!check(row.emails.join("|") === "lina@example.com|omar@example.org|dana@example.net", "three guests: " + row.emails)) return false
        console.info("WALK: three guests -> " + JSON.stringify(row.guests.map(g => g.name)))
        return true
    }

    Timer {
        interval: 80; repeat: true; running: test.busy
        onTriggered: {
            if (test.inStep) return
            if (++test.tries > 150) { test.check(false, "timed out"); return }
            test.inStep = true
            if (test.run()) { ++test.step; test.tries = 0 }
            test.inStep = false
        }
    }
    function run() {
        const quick = popup("calendarQuickCreate"), editor = popup("calendarEventEditor"), details = popup("eventDetailsCard")
        switch (step) {
        case 0: { // Drag Sunday 13:00-14:00 on the week page.
            const plane = named(calendar, "calendarSlotInput")
            if (calendar.viewMode !== "week" || !plane?.enabled || calendar.weekModel.loading) return false
            const x = plane.width * 6.5 / 7, y = calendar.hourHeight * 13
            input.mousePress(plane, x, y, Qt.LeftButton, Qt.NoModifier, -1)
            input.mouseMove(plane, x, y + calendar.hourHeight, -1, Qt.LeftButton, Qt.NoModifier)
            input.mouseRelease(plane, x, y + calendar.hourHeight, Qt.LeftButton, Qt.NoModifier, -1)
            return true
        }
        case 1: {
            if (!quick?.opened) return false
            own = quick.choices.find(c => c.value === quick.calendarKey)?.address ?? ""
            if (!check(own.includes("@"), "the page gives the account address: " + own)) return false
            type(editing ? "Guest review" : "Design handoff")
            if (editing) return click(named(quick.contentItem, "calendarDraftSave"))
            if (!addGuests(quick, named(quick.contentItem, "calendarDraftGuests"))) return false
            if (!check(named(quick.contentItem, "calendarDraftSave").text === "Save & invite", "Save & invite")) return false
            busy = false // capture quick create with three guests
            return true
        }
        case 2: {
            const event = block("Guest review")
            if (quick?.visible || !click(event)) return false
            return true
        }
        case 3:
            if (!details?.opened) return false
            return click(button(details.contentItem, "Edit event"))
        case 4: {
            if (!editor?.opened) return false
            if (!check(editor.ownAddress === own, "the page gives the editor the account address: " + editor.ownAddress)) return false
            if (!addGuests(editor, named(editor.contentItem, "editGuestAddress"))) return false
            return click(named(editor.contentItem, "saveEditedEvent"))
        }
        case 5: { // Saved: the store has the three guests; open the editor again for the capture.
            const saved = calendar.events.find(e => e.title === "Guest review")
            if (editor?.visible || !saved?.guests.some(g => g.email === "dana@example.net")) return false
            console.info("WALK: saved guests -> " + JSON.stringify(saved.guests.map(g => g.email)))
            return click(block("Guest review"))
        }
        case 6:
            if (!details?.opened) return false
            return click(button(details.contentItem, "Edit event"))
        case 7: {
            if (!editor?.opened) return false
            const row = named(editor.contentItem, "editGuestAddress")
            if (!check(row.emails.join("|").includes("lina@example.com|omar@example.org|dana@example.net"), "saved guests are chips: " + row.emails)) return false
            busy = false // capture the editor of the saved event
            return true
        }
        }
        return false
    }
}
