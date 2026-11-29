import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui

// Calendar colors capture on the app's week page and the demo store (no real account): calendars in their
// server colors (artboard CalendarWeek, lever `color`). The out file name picks the state:
// "menu" (the Family calendar menu), "chooser" (its color menu), "picked" (Pink picked from the
// menu), "account" (every calendar set to its account color: the fallback); else the server colors.
//   hyperbox-capture file://…/CalendarColors.qml picked-dark.png 1280 800 dark
Item {
    id: test
    readonly property string out: String(Qt.application.arguments[2])
    readonly property string state: ["menu", "chooser", "picked", "account"].find(s => out.includes(s)) ?? ""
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
    function click(item) {
        if (!item?.visible || !item.enabled) return false
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        return true
    }
    function calendarOf(name) {
        for (const account of calendar.accounts)
            for (const c of account.calendars) if (c.name === name) return c
        return null
    }
    function more(name) {
        const row = find(calendar, i => i.visible && i.modelData?.name === name && i.menuOpen !== undefined)
        return find(row, i => i.objectName === "calendarMore")
    }
    function menuItem(name) { return find(calendar.Window.window.contentItem, i => i.visible && i.objectName === name) }

    Timer {
        interval: 100; repeat: true; running: test.busy
        onTriggered: {
            if (++test.tries > 100) { console.error("FAIL: stalled at step " + test.step); test.busy = false; return }
            if (test.advance()) { test.step++; test.tries = 0 }
        }
    }
    function advance() {
        const family = calendarOf("Family")
        switch (step) {
        case 0:
            if (!family?.colors) return false
            if (state === "account") {
                for (const account of calendar.accounts)
                    for (const c of account.calendars) calendar.weekModel.setCalendarColor(c.key, "account")
                step = 9
                return true
            }
            if (state === "") { busy = false; return false }
            return click(more("Family"))
        case 1:
            if (state === "menu") { busy = false; return false }
            return click(menuItem("calendarMenuColor"))
        case 2:
            if (state === "chooser") { busy = false; return false }
            return click(menuItem("calendarColorPick11"))
        case 3:
            if (family.pick !== 11) return false
            console.info("WALK: Family picked Pink, bar " + family.colors.bar)
            busy = false
            return false
        case 10:
            if (calendar.accounts.some(a => a.calendars.some(c => c.pick !== "account"))) return false
            busy = false
            return false
        }
        return false
    }
}
