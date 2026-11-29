import QtQuick
import QtQuick.Window
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The event editor through its real controls: a new start keeps the event's length (also when
// the end was put before the start), the time row does not move when a time changes, a long
// title shows its start when it loses the focus, the guest prompt sits on the text line after a
// guest is added, a save keeps the guest rows, and the picker shows its focused day after a key.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var saved: null
    property real endX
    property real height0
    readonly property Item scene: Window.window.contentItem
    function ms(d, h, m) { return new Date(2026, 10, d, h, m || 0).getTime() }
    readonly property var guest: (n, status) => ({email: n + "@example.com", name: n + "@example.com", status: status})

    TestEvent { id: input }
    QtObject {
        id: fakeModel
        function newEventId() { return "edit" }
        function updateEvent(json, id) { test.saved = JSON.parse(json) }
        signal eventCreated(string id, string error, bool uncertain)
        signal writeConsentChanged(string id, bool waiting)
    }
    Item { id: anchor; x: 40; y: 30; width: 1; height: 1 }
    CalendarEventEditor { id: edit; model: fakeModel; ownAddress: "me@example.com" }

    function find(item, match) {
        if (!item) return null
        if (item.visible !== false && match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    // Hidden items too, as a focus ring before it shows.
    function anyItem(item, match) {
        if (match(item)) return item
        for (const child of item.children) {
            const hit = anyItem(child, match)
            if (hit) return hit
        }
        return null
    }
    function need(match, what) {
        const hit = find(scene, match)
        if (!hit) throw new Error("missing " + what)
        return hit
    }
    function named(n) { return need(i => i.objectName === n, n) }
    function picker() { return edit.schedulePicker }
    function timeField() { return need(i => typeof i.step === "function" && i.inputMethodHints !== undefined, "time field") }
    function day(d) { return need(i => i.chosen !== undefined && i.date !== undefined && !i.outside && i.date.getDate() === d, "day " + d) }
    function apply() { click(need(i => i.text === "Apply" && i.clicked !== undefined, "Apply")) }
    function click(item) { input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function type(text) { for (const c of text) input.keyClickChar(c, Qt.NoModifier, -1) }
    function check(ok, message) { if (!ok) throw new Error(message) }
    function leftOf(item) { return item.mapToItem(scene, 0, 0).x }
    function setTime(text) { const t = timeField(); t.forceActiveFocus(); t.selectAll(); type(text) }

    Component.onCompleted: edit.begin({key: "e:1", title: "Sprint planning", calendar: "Team", account: "Work", tone: 1,
        recurringInstance: true, allDay: false, startMs: ms(16, 13), endMs: ms(16, 14, 30), etag: "v1",
        guests: [guest("me", "organizer"), guest("mahmoud", "accepted"), guest("dmitri", "accepted"), guest("badi", "accepted")]},
        anchor, Qt.point(0, 0))

    StepDriver {
        id: driver
        interval: 40
        timeout: 4000
        steps: [
            { what: "the editor opens", until: () => edit.opened, then: () => {
                test.endX = leftOf(named("editEventEnd"))
                click(named("editEventStart"))
            } },
            { what: "a new start on another day moves the end", until: () => picker()?.opened, then: () => {
                setTime("16:30")
                click(day(23))
                apply()
            } },
            { what: "the end keeps the length", until: () => !picker().visible, then: () => {
                check(edit.startValue.getTime() === new Date(2026, 10, 23, 16, 30).getTime(), "start " + edit.startValue)
                check(edit.endValue.getTime() === new Date(2026, 10, 23, 18).getTime(), "end " + edit.endValue)
                check(Math.abs(leftOf(named("editEventEnd")) - test.endX) < 0.5, "the end moved from " + test.endX + " to " + leftOf(named("editEventEnd")))
                check(!!need(i => i.text === "1 hr 30 min", "length"), "length")
                click(named("editEventEnd"))
            } },
            { what: "an end before the start", until: () => picker()?.opened, then: () => { click(day(18)); apply() } },
            { what: "save refuses it", until: () => !picker().visible, then: () => {
                click(named("saveEditedEvent"))
                check(edit.failure === "Choose an end after the start." && test.saved === null, "failure '" + edit.failure + "'")
                click(named("editEventDate"))
            } },
            { what: "a new start after a wrong end uses the event's own length", until: () => picker()?.opened, then: () => {
                click(day(20))
                apply()
            } },
            { what: "the range is right again", until: () => !picker().visible, then: () => {
                check(edit.endValue.getTime() === new Date(2026, 10, 20, 18).getTime(), "end " + edit.endValue)
                check(edit.failure === "", "failure stays")
                click(named("editEventStart"))
            } },
            { what: "a key in the grid shows the focused day", until: () => picker()?.opened, then: () => {
                const ring = d => anyItem(day(d), i => i.rings !== undefined)
                check(!ring(21).visible, "a ring before any key")
                input.keyClick(Qt.Key_Right, Qt.NoModifier, -1)
                check(ring(21).visible, "no ring on the focused day")
                input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
            } },
            { what: "a long title, then the focus leaves it", until: () => !picker().visible, then: () => {
                const title = named("editEventTitle")
                title.forceActiveFocus()
                title.selectAll()
                type("A very long event title that does not fit on one line of the card")
                check(title.contentWidth > title.width, "the title fits; make it longer")
                click(named("addGuest"))
                check(Math.abs(title.positionToRectangle(0).x) < 1, "the title shows its end: " + title.positionToRectangle(0).x)
            } },
            { what: "a guest is added", then: () => {
                type("new.person@example.org")
                input.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
            } },
            { what: "the prompt is on the text line", then: () => {
                const field = named("guestInput")
                const prompt = find(field, i => i.text === "Name or email")
                check(prompt?.visible, "no prompt")
                const promptLine = prompt.mapToItem(scene, 0, prompt.baselineOffset).y
                const cursor = field.cursorRectangle
                const cursorMiddle = field.mapToItem(scene, 0, cursor.y + cursor.height / 2).y
                const promptMiddle = prompt.mapToItem(scene, 0, prompt.height / 2).y
                check(Math.abs(promptMiddle - cursorMiddle) <= 1, "prompt middle " + promptMiddle + ", cursor middle " + cursorMiddle)
                check(promptLine > field.mapToItem(scene, 0, field.height / 2).y, "prompt baseline above the middle")
                input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
            } },
            { what: "save", then: () => { test.height0 = edit.height; click(named("saveEditedEvent")) } },
            { what: "saving keeps the guest rows", until: () => edit.saving, then: () => {
                check(edit.height === test.height0, "the card changed from " + test.height0 + " to " + edit.height)
                check(test.saved?.startMs === new Date(2026, 10, 20, 16, 30).getTime() && test.saved.endMs === new Date(2026, 10, 20, 18).getTime(),
                      "saved " + JSON.stringify(test.saved))
                fakeModel.eventCreated("edit", "", false)
            } },
            { what: "the editor closes", until: () => !edit.visible },
        ]
    }
}
