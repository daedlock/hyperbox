import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. Dialog `details` and `extra` (HB-077, HB-091; artboard
// RemoveAccount): the details in fg, focus first on Cancel, Tab in the order extra, Cancel,
// confirm, a click on the extra action closes with no change and then fires extraClicked(); the
// top at 96 px, centered both ways in a window under 560 px high.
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
    function button(text) {
        return find(dialog.contentItem, i => i.text === text && i.clicked !== undefined)
    }
    function key(k, modifiers) {
        events.keyClick(k, modifiers ?? Qt.NoModifier, -1)
    }
    TestEvent { id: events }

    property var log: []

    Dialog {
        id: dialog
        title: "Remove Work?"
        body: "Hyperbox deletes this account’s mail from this computer."
        details: ["2 unsent messages in the Outbox will be deleted."]
        extraText: "Open Outbox"
        confirmText: "Remove account"
        danger: true
        onExtraClicked: test.log.push("extra:" + dialog.opened)
        onAccepted: test.log.push("accepted")
        onRejected: test.log.push("rejected")
    }

    Component.onCompleted: dialog.open()

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the dialog opens", until: () => dialog.opened,
              then: () => {
                  check(dialog.y === 96, "the top is 96 px from the window top; got " + dialog.y)
                  const detail = find(dialog.contentItem, i => i.text === "2 unsent messages in the Outbox will be deleted.")
                  check(detail && same(detail.color, Theme.fg), "the detail line is in fg")
                  check(button("Cancel").activeFocus, "the focus starts on Cancel")
                  const extra = button("Open Outbox")
                  check(extra.variant === "ghost" && extra.x < button("Cancel").x, "the extra action is a ghost button at the left")
                  test.key(Qt.Key_Tab)
                  check(button("Remove account").activeFocus, "Tab goes from Cancel to the confirm")
                  test.key(Qt.Key_Tab)
                  check(extra.activeFocus, "Tab wraps to the extra action; the focus stays in the dialog")
                  test.key(Qt.Key_Tab, Qt.ShiftModifier)
                  check(button("Remove account").activeFocus, "Shift Tab goes back")
                  events.mouseClick(extra, extra.width / 2, extra.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the extra action closes the dialog", until: () => !dialog.visible,
              then: () => {
                  check(test.log.length === 1 && test.log[0] === "extra:false", "extraClicked() after the close, with no accept or reject; got " + test.log)
                  test.Window.window.height = 480
                  dialog.open()
              } },
            { what: "the dialog opens in a low window", until: () => dialog.opened,
              then: () => {
                  check(Math.abs(dialog.y - (480 - dialog.height) / 2) <= 1, "under 560 px high, the dialog is centered; got y " + dialog.y)
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc closes it", until: () => !dialog.visible,
              then: () => check(test.log[1] === "rejected", "Esc rejects") },
        ]
    }
}
