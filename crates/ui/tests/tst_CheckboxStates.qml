import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. Checkbox states for select-all and locked boxes (Hyperbox UI,
// Checkbox README): mixed draws the on fill with a 7 × 2 dash; locked draws control-locked on
// control-locked-fill, never toggles on a click or Space, stays in the keyboard path and shows
// its reason; an animated box shows a change only after its delay.
Item {
    id: test
    width: 400
    height: 200
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function same(a, b) {
        return Qt.colorEqual(a, b)
    }
    TestEvent { id: events }
    property int lockedClicks: 0

    Row {
        x: 40
        y: 40
        spacing: 24
        Checkbox { id: mixed; text: "Mail, all accounts"; mixed: true }
        Checkbox { id: off; text: "Off" }
        Checkbox {
            id: locked
            text: "Delete, Gmail"
            locked: true
            reason: "Turn on Search and read for Gmail first"
            onClicked: test.lockedClicks += 1
        }
        Checkbox { id: animated; text: "Animated"; animated: true }
        Checkbox { id: later; text: "Later"; animated: true; delay: 3000 }
    }

    // The dash and the check: the content's two marks.
    function marks(box) {
        return box.contentItem.children
    }

    Component.onCompleted: {
        // Tests run with reduced motion, where every delay is 0.
        Theme.motionScale = 1
        check(same(mixed.background.color, Theme.primary) && marks(mixed)[1].opacity === 1 && marks(mixed)[0].opacity === 0,
              "mixed: the on fill with the dash, no check")
        check(mixed.Accessible.checkStateMixed, "mixed is announced as mixed")
        check(same(locked.background.color, Theme.controlLockedFill) && same(locked.background.border.color, Theme.controlLocked),
              "locked: control-locked on control-locked-fill")
        check(!same(locked.background.border.color, off.background.border.color) || !same(locked.background.color, off.background.color),
              "a locked box reads apart from an off one")
        check(locked.activeFocusOnTab, "a locked box stays in the keyboard path")
        events.mouseClick(locked, 7, 7, Qt.LeftButton, Qt.NoModifier, -1)
        check(!locked.checked && test.lockedClicks === 1, "a click on a locked box is reported and changes nothing")
        locked.forceActiveFocus(Qt.TabFocusReason)
        events.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
        check(!locked.checked, "Space does not toggle a locked box")
        events.mouseMove(locked, 7, 7, -1, Qt.NoButton, Qt.NoModifier)
        animated.checked = true
        later.checked = true
    }

    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { what: "an animated check comes in; one with a longer delay waits", until: () => marks(animated)[0].opacity === 1,
              then: () => {
                  check(same(animated.background.color, Theme.primary), "its fill is on")
                  check(marks(later)[0].opacity === 0 && !same(later.background.color, Theme.primary), "the delayed box has not changed yet: " + marks(later)[0].opacity + " " + later.background.color + " scale " + Theme.motionScale)
              } },
            { what: "the locked box's tooltip gives the reason", layout: false,
              until: () => locked.data.some(c => c.item && c.item.visible && c.item.text === locked.reason),
              then: () => events.mouseMove(test, 380, 180, -1, Qt.NoButton, Qt.NoModifier) },
            { what: "the tooltip closes", until: () => !locked.tooltipWanted, then: () => {} },
            { what: "the delayed check comes in", until: () => marks(later)[0].opacity === 1, then: () => {} },
        ]
    }
}
