import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. The send menu's choices that go with a send, with real clicks:
// "Remind me if no reply" (In 1 day, In 3 days, In 1 week, Pick a date…) shows its check and a
// "Remind in 3 days" button before Send that opens the menu again; choosing it again takes it
// away; `remindFor` counts from the send time (now, or a scheduled time). "Cancel if someone
// replies" shows only in a reply and toggles. `reset()` clears both.
Item {
    id: test
    width: 900
    height: 700
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function click(item) {
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    readonly property var button: reply.sendButton
    function menu() { return button.menu }
    function item(name) {
        const m = menu()
        for (let i = 0; i < m.count; i++)
            if (m.itemAt(i).objectName === name) return m.itemAt(i)
        return null
    }
    function remindButton() {
        for (const child of button.children)
            if (child.objectName === "remindButton") return child
        return null
    }
    TestEvent { id: events }

    // Wednesday, November 11, 2026, 09:20.
    readonly property date wednesday: new Date(2026, 10, 11, 9, 20)

    InlineReply {
        id: reply
        x: 20
        y: 440
        width: 640
        to: ["Lina Haddad"]
        recipients: [{ name: "Lina Haddad", email: "lina@example.com", field: "to" }]
        Component.onCompleted: sendButton.clock = () => test.wednesday
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "a new message: no cancel choice", until: () => reply.width > 0,
              then: () => {
                  check(!test.remindButton().visible, "no reminder button before a choice")
                  test.click(test.button.menuButton)
              } },
            { what: "the menu offers the reminders", until: () => test.button.menuOpen && test.menu().opened,
              then: () => {
                  check(!test.item("cancelOnReply").visible, "Cancel if someone replies is for replies only")
                  check(test.item("remind:1").visible && test.item("remind:3").visible && test.item("remind:7").visible
                        && test.item("remind:pick").visible, "In 1 day, In 3 days, In 1 week, Pick a date…")
                  check(test.item("remind:3").meta === "Sat 09:20", "In 3 days says when; got " + test.item("remind:3").meta)
                  check(!test.item("remind:3").checked, "nothing is chosen yet")
                  test.click(test.item("remind:3"))
              } },
            { what: "In 3 days is chosen", until: () => !test.button.menuOpen && test.remindButton().visible,
              then: () => {
                  check(test.remindButton().text === "Remind in 3 days", "the button says it; got " + test.remindButton().text)
                  const now = test.button.remindFor(null)
                  check(now.getTime() === test.wednesday.getTime() + 3 * 86400000, "3 days after a send now")
                  const later = test.button.remindFor(new Date(2026, 10, 12, 8, 0))
                  check(later.getDate() === 15 && later.getHours() === 8, "3 days after a scheduled send; got " + later)
                  test.click(test.remindButton())
              } },
            { what: "the reminder button opens the menu with the check", until: () => test.button.menuOpen && test.menu().opened,
              then: () => {
                  check(test.item("remind:3").checked && !test.item("remind:1").checked, "In 3 days has the check")
                  test.click(test.item("remind:3"))
              } },
            { what: "choosing it again takes it away", until: () => !test.button.menuOpen,
              then: () => {
                  check(!test.button.reminding && !test.remindButton().visible, "no reminder")
                  check(test.button.remindFor(null) === null, "remindFor is null")
                  test.button.canCancelOnReply = true
                  test.click(test.button.menuButton)
              } },
            { what: "a reply offers Cancel if someone replies", until: () => test.button.menuOpen && test.menu().opened,
              then: () => {
                  check(test.item("cancelOnReply").visible && !test.item("cancelOnReply").checked, "it shows, off")
                  test.click(test.item("cancelOnReply"))
              } },
            { what: "Cancel if someone replies is on", until: () => !test.button.menuOpen,
              then: () => {
                  check(test.button.cancelOnReply, "on")
                  test.click(test.button.menuButton)
              } },
            { what: "its check stays", until: () => test.button.menuOpen && test.menu().opened,
              then: () => {
                  check(test.item("cancelOnReply").checked, "checked")
                  test.click(test.item("remind:pick"))
              } },
            { what: "Pick a date opens the picker", until: () => test.button.remindPicker?.visible === true,
              then: () => {
                  const picker = test.button.remindPicker
                  check(picker.confirmText === "Remind me" && !picker.showSendSummary, "its button says Remind me, with no send summary")
                  picker.schedule()
              } },
            { what: "the picked time is the reminder", until: () => test.button.remindPicker?.visible === false && test.remindButton().visible,
              then: () => {
                  check(test.button.remindDate !== null && test.button.remindDate.getDate() === 12, "the picked day; got " + test.button.remindDate)
                  check(test.remindButton().text === "Remind Thu 08:00", "the button says when; got " + test.remindButton().text)
                  test.button.reset()
                  check(!test.button.reminding && !test.button.cancelOnReply && !test.remindButton().visible, "reset clears both")
              } },
        ]
    }
}
