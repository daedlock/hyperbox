import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui

// The event time wheel on the app's week page and the demo store (artboards EventTimeStart,
// EventTimeEnd): quick create from a dragged slot, or (an out file name with "edit") the editor of
// the saved event; then the start ("start" in the name) or the end time opens its wheel, Down
// turns it two rows, and the capture shows the wheel with the form and the week following it.
// Prints "WALK: …" lines; a failed check is an error.
//   hyperbox-capture file://…/CalendarTimeWheel.qml create-start-dark.png 1280 800 dark
Item {
    id: test
    readonly property string name: String(Qt.application.arguments[2]).replace(/^.*\//, "")
    readonly property bool editing: name.includes("edit")
    readonly property bool startSide: name.includes("start")
    property bool busy: true
    property int step: 0
    property int tries: 0
    property bool inStep: false
    property var button: null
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
    function button_(parent, label) { return find(parent, i => i.visible && i.clicked !== undefined && i.text === label) }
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
        case 0: { // Drag Thursday 16:00-16:45 on the week page.
            const plane = named(calendar, "calendarSlotInput")
            if (calendar.viewMode !== "week" || !plane?.enabled || calendar.weekModel.loading) return false
            const x = plane.width * 3.5 / 7, y = calendar.hourHeight * 16
            input.mousePress(plane, x, y, Qt.LeftButton, Qt.NoModifier, -1)
            input.mouseMove(plane, x, y + calendar.hourHeight * 0.75, -1, Qt.LeftButton, Qt.NoModifier)
            input.mouseRelease(plane, x, y + calendar.hourHeight * 0.75, Qt.LeftButton, Qt.NoModifier, -1)
            return true
        }
        case 1:
            if (!quick?.opened) return false
            type("Design handoff")
            if (editing) return click(named(quick.contentItem, "calendarDraftSave"))
            button = named(quick.contentItem, startSide ? "calendarDraftStart" : "calendarDraftEnd")
            step = 4
            return click(button)
        case 2: {
            const event = block("Design handoff")
            if (quick?.visible || !click(event)) return false
            return true
        }
        case 3:
            if (!details?.opened) return false
            return click(button_(details.contentItem, "Edit event"))
        case 4:
            if (!editor?.opened) return false
            button = named(editor.contentItem, startSide ? "editEventStart" : "editEventEnd")
            return click(button)
        case 5: {
            if (!button.wheelItem?.opened) return false
            const before = button.minute
            key(Qt.Key_Down)
            key(Qt.Key_Down)
            console.warn("WALK: " + button.label + " " + before + " -> target row " + button.wheelItem.target)
            return true
        }
        case 6: {
            const wheel = button.wheelItem
            if (wheel.position !== wheel.target) return false
            const form = editing ? editor : quick
            console.warn("WALK: settled on " + button.minute + "; form " + (editing ? form.startValue + " - " + form.endValue : form.startMinute + "-" + form.endMinute))
            busy = false
            return true
        }
        }
        return false
    }
}
