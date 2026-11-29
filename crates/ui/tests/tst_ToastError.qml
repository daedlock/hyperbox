import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. The error Toast (HB-077): the alert icon in danger, Dismiss,
// duration-toast-error-life, an alert for screen readers, at most two lines of 560 px; F6 moves the
// focus to the action (or Dismiss) and pauses the time; Esc closes it and gives the focus back; a
// click on Dismiss closes it.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function same(a, b) {
        return Qt.colorEqual(a, b)
    }
    function find(item, pred) {
        if (pred(item)) return item
        for (const child of item.children) {
            const found = find(child, pred)
            if (found) return found
        }
        return null
    }
    function dismissOf(t) {
        return find(t.contentItem, i => i.text === "Dismiss" && i.clicked !== undefined)
    }
    TestEvent { id: events }

    property int dismissals: 0
    property int actions: 0

    TextField { id: home; x: 40; y: 40; width: 320; label: "Search" }

    Toast {
        id: toast
        tone: "error"
        message: "Couldn’t move 3 threads to Travel. The server didn’t answer."
        action: "Try again"
        onDismissed: test.dismissals += 1
        onActionClicked: test.actions += 1
    }
    Toast {
        id: long
        tone: "error"
        message: "“Car for Friday” wasn’t sent. Gmail rejected the message because one of the attachments looks unsafe, and it will not accept it again in this form, so remove it and send again."
    }

    Component.onCompleted: {
        check(toast.lifetime === Theme.timing.durationToastErrorLife, "an error stays for duration-toast-error-life")
        home.input.forceActiveFocus(Qt.TabFocusReason)
        toast.show()
        long.show()
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the toasts open", until: () => toast.opened && long.opened,
              then: () => {
                  const icon = find(toast.contentItem, i => i.name === "alert")
                  check(icon && same(icon.color, Theme.danger), "the alert icon is in danger")
                  check(toast.contentItem.Accessible.role === Accessible.AlertMessage, "an error is an alert")
                  check(dismissOf(toast) && dismissOf(toast).visible, "an error has Dismiss")
                  check(long.width === 560, "a long error is 560 px wide; got " + long.width)
                  const text = find(long.contentItem, i => i.maximumLineCount === 2)
                  check(text && text.lineCount === 2 && text.truncated, "a long error is cut after two lines")
                  long.close()
              } },
            { what: "the long one closes", until: () => !long.visible,
              then: () => events.keyClick(Qt.Key_F6, Qt.NoModifier, -1) },
            { what: "F6 moves the focus to the action", until: () => toast.paused,
              then: () => {
                  check(find(toast.contentItem, i => i.text === "Try again" && i.clicked !== undefined).activeFocus, "the action has the focus")
                  const left = toast.remaining
                  test.later = () => check(toast.remaining === left, "the time is paused while the focus is in the toast")
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "Esc closes the toast", until: () => !toast.visible,
              then: () => {
                  test.later()
                  check(test.dismissals === 1 && test.actions === 0, "Esc dismisses with no action")
                  check(home.input.activeFocus, "the focus is back where it was")
                  toast.action = ""
                  toast.show()
              } },
            { what: "the toast opens again", until: () => toast.opened,
              then: () => {
                  events.keyClick(Qt.Key_F6, Qt.NoModifier, -1)
                  check(dismissOf(toast).activeFocus, "with no action, F6 goes to Dismiss")
                  events.mouseClick(dismissOf(toast), 13, 13, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "Dismiss closes it", until: () => !toast.visible,
              then: () => check(test.dismissals === 2, "a click on Dismiss dismisses") },
        ]
    }
    property var later: () => {}
}
