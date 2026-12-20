import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui

// Quick create on the app's week page and the demo store (artboard EventCreate): a dragged slot,
// a title, then "All day" on ("on" in the out file name) or off, the pointer over it ("hover").
//   hyperbox-capture file://…/CalendarAllDay.qml on-dark.png 1280 800 dark
Item {
    id: test
    readonly property string name: String(Qt.application.arguments[2]).replace(/^.*\//, "")
    property bool busy: true
    property int step: 0
    property int tries: 0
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
    function named(parent, name) { return find(parent, i => i.objectName === name) }

    Timer {
        interval: 80; repeat: true; running: test.busy
        onTriggered: {
            if (++test.tries > 150) { console.error("FAIL: timed out at step " + test.step); test.busy = false; return }
            if (test.run()) { ++test.step; test.tries = 0 }
        }
    }
    function run() {
        const quick = find(calendar, i => i.item?.objectName === "calendarQuickCreate")?.item
        switch (step) {
        case 0: {
            const plane = named(calendar, "calendarSlotInput")
            if (calendar.viewMode !== "week" || !plane?.enabled || calendar.weekModel.loading) return false
            const x = plane.width * 3.5 / 7, y = calendar.hourHeight * 16
            input.mousePress(plane, x, y, Qt.LeftButton, Qt.NoModifier, -1)
            input.mouseMove(plane, x, y + calendar.hourHeight * 0.75, -1, Qt.LeftButton, Qt.NoModifier)
            input.mouseRelease(plane, x, y + calendar.hourHeight * 0.75, Qt.LeftButton, Qt.NoModifier, -1)
            return true
        }
        case 1: {
            if (!quick?.opened) return false
            for (const c of "Design handoff") input.keyClickChar(c, Qt.NoModifier, -1)
            const toggle = named(quick.contentItem, "calendarDraftAllDay")
            if (name.includes("on")) input.mouseClick(toggle, toggle.width - 4, toggle.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
            if (name.includes("hover")) input.mouseMove(toggle, toggle.width - 4, toggle.height / 2, -1, Qt.NoButton, Qt.NoModifier)
            return true
        }
        case 2:
            busy = false
            return true
        }
        return false
    }
}
