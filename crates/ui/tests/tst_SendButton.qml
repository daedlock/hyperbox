import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. SendButton in an InlineReply, with real clicks and keys: the
// times Send later offers on each kind of day; the chevron and Ctrl Shift L open the menu; a time
// sends `sendLaterChosen` with that time; "Pick a date and time…" opens the DateTimePicker and
// Schedule sends its time; Send and archive shows in a reply that can archive, and Ctrl Alt Enter
// runs it; an invalid recipient stops Send later as it stops Send.
Item {
    id: test
    width: 900
    height: 700
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function key(k, modifiers) {
        events.keyClick(k, modifiers ?? Qt.NoModifier, -1)
    }
    function find(item, pred) {
        if (!item) return null
        if (pred(item)) return item
        for (const child of item.children) {
            const found = find(child, pred)
            if (found) return found
        }
        return null
    }
    function click(item) {
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function menu() { return reply.sendButton.menu }
    function item(name) {
        const m = menu()
        for (let i = 0; i < m.count; i++)
            if (m.itemAt(i).objectName === name) return m.itemAt(i)
        return null
    }
    // The presets at `now`, as "key HH:MM d" (d: the day of the month).
    function presetText(now) {
        return reply.sendButton.presets(now).map(p => p.key + " " + Qt.formatTime(p.when, "HH:mm") + " " + p.when.getDate()).join(", ")
    }
    TestEvent { id: events }

    property var log: []
    // Wednesday, November 11, 2026, 09:20.
    readonly property date wednesday: new Date(2026, 10, 11, 9, 20)

    InlineReply {
        id: reply
        x: 20
        // At the bottom, as in the reader: the menu opens above the button.
        y: 440
        width: 640
        to: ["Lina Haddad"]
        recipients: [{ name: "Lina Haddad", email: "lina@example.com", field: "to" }]
        canSendAndArchive: true
        onSendClicked: test.log.push("send")
        onSendLaterChosen: when => test.log.push("later " + when.getDate() + " " + Qt.formatTime(when, "HH:mm"))
        onSendAndArchiveClicked: test.log.push("archive")
        Component.onCompleted: sendButton.clock = () => test.wednesday
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the times of each day", until: () => reply.width > 0,
              then: () => {
                  check(test.presetText(new Date(2026, 10, 11, 9, 20)) === "laterToday 13:00 11, evening 18:00 11, tomorrow 08:00 12",
                        "a Wednesday morning: later today on the next hour, this evening, tomorrow; got " + test.presetText(new Date(2026, 10, 11, 9, 20)))
                  check(test.presetText(new Date(2026, 10, 11, 10, 40)).startsWith("laterToday 14:00"), "13:40 rounds up to 14:00")
                  check(test.presetText(new Date(2026, 10, 11, 2, 29)).startsWith("laterToday 06:00 11"),
                        "02:29 rounds up to 06:00, never back to 05:00; got " + test.presetText(new Date(2026, 10, 11, 2, 29)))
                  check(test.presetText(new Date(2026, 10, 11, 12, 0, 20)).startsWith("laterToday 15:00"), "12:00:20: the seconds do not count")
                  check(test.presetText(new Date(2026, 10, 11, 14, 0)).startsWith("laterToday 17:00"), "14:00 gives 17:00, before 18:00")
                  check(!test.presetText(new Date(2026, 10, 11, 14, 1)).startsWith("laterToday"), "14:01 would be 18:00: no later today")
                  check(test.presetText(new Date(2026, 10, 11, 15, 0)) === "evening 18:00 11, tomorrow 08:00 12",
                        "15:00: later today would be 18:00, so only this evening; got " + test.presetText(new Date(2026, 10, 11, 15, 0)))
                  check(test.presetText(new Date(2026, 10, 11, 17, 45)) === "tomorrow 08:00 12", "17:45: tomorrow only")
                  check(test.presetText(new Date(2026, 10, 13, 9, 0)).endsWith("tomorrow 08:00 14, monday 08:00 16"), "a Friday: Monday morning too")
                  check(test.presetText(new Date(2026, 10, 14, 20, 0)) === "tomorrow 08:00 15, monday 08:00 16", "a Saturday evening: Monday morning too")
                  check(test.presetText(new Date(2026, 10, 15, 20, 0)) === "tomorrow 08:00 16", "a Sunday: tomorrow is Monday, once")
                  check(reply.sendButton.menuButton.Accessible.name === "Send later" && reply.sendButton.menuButton.kbd === "Ctrl Shift L",
                        "the chevron is named Send later, with Ctrl Shift L in its tooltip")
                  test.click(reply.sendButton.menuButton)
              } },
            { what: "a click on the chevron opens the menu", until: () => reply.sendButton.menuOpen && test.menu().opened,
              then: () => {
                  check(test.item("sendAndArchive").visible && test.item("sendAndArchive").kbd === "Ctrl Alt Enter", "Send and archive shows, with its keys")
                  check(test.item("sendLater:tomorrow").meta === "Thu 08:00", "Tomorrow morning says Thu 08:00; got " + test.item("sendLater:tomorrow").meta)
                  check(!test.item("sendLater:monday").visible, "no Monday morning on a Wednesday")
                  check(test.find(test.menu().contentItem, i => i.text === "Hyperbox must be open at that time.") !== null, "the note says Hyperbox must be open")
                  const m = test.menu()
                  const bottom = m.contentItem.mapToItem(null, 0, m.contentItem.height).y
                  const button = reply.sendButton.menuButton.mapToItem(null, 0, 0)
                  check(bottom <= button.y, "the menu opens above the button; menu bottom " + bottom + ", button top " + button.y)
                  check(Math.abs(m.contentItem.mapToItem(null, m.contentItem.width, 0).x - (button.x + reply.sendButton.menuButton.width)) <= 8,
                        "the menu's right edge is at the chevron's")
                  test.click(test.item("sendLater:tomorrow"))
              } },
            { what: "Tomorrow morning sends at its time", until: () => !reply.sendButton.menuOpen,
              then: () => {
                  check(test.log.join() === "later 12 08:00", "sendLaterChosen(tomorrow at 08:00); got " + test.log)
                  reply.editor.forceActiveFocus()
                  test.key(Qt.Key_L, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "Ctrl Shift L opens the menu from the body", until: () => reply.sendButton.menuOpen && test.menu().opened,
              then: () => {
                  check(test.menu().currentIndex === 0 && test.menu().keyboardCurrent, "the first item is current, for the arrows")
                  test.click(test.item("sendLater:pick"))
              } },
            { what: "Pick a date and time opens the picker", until: () => reply.sendButton.pickerOpen,
              then: () => {
                  const picker = reply.sendButton.picker
                  check(picker.day.getDate() === 12 && picker.minutes === 480, "the picker starts on tomorrow at 08:00")
                  picker.schedule()
              } },
            { what: "Schedule sends the picked time", until: () => !reply.sendButton.pickerOpen,
              then: () => {
                  check(test.log[1] === "later 12 08:00", "the picked time; got " + test.log)
                  reply.editor.forceActiveFocus()
              } },
            // The key goes to the body once it has the focus: on a slow machine the picker's close
            // gives it back a moment later.
            { what: "the body has the focus again", until: () => reply.editor.activeFocus,
              then: () => {
                  test.key(Qt.Key_Return, Qt.ControlModifier | Qt.AltModifier)
                  check(test.log[2] === "archive", "Ctrl Alt Enter sends and archives; got " + test.log)
                  reply.canSendAndArchive = false
                  test.key(Qt.Key_Return, Qt.ControlModifier | Qt.AltModifier)
                  check(test.log.length === 3, "Ctrl Alt Enter does nothing where archive is not possible")
                  test.click(reply.sendButton.menuButton)
              } },
            { what: "the menu opens without Send and archive", until: () => reply.sendButton.menuOpen && test.menu().opened,
              then: () => {
                  check(!test.item("sendAndArchive").visible, "no Send and archive where the thread cannot be archived")
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc closes the menu", until: () => !reply.sendButton.menuOpen,
              then: () => {
                  reply.recipients = [{ name: "lina@", email: "lina@", field: "to", invalid: true }]
                  reply.send(new Date(2026, 10, 12, 8, 0))
                  check(test.log.length === 3, "an invalid recipient stops Send later; got " + test.log)
                  reply.canSend = false
                  check(!reply.sendButton.menuButton.enabled, "the chevron is disabled while Send is")
              } },
        ]
    }
}
