import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. ColorSwatches (HB-077, artboard AccountPage): one tab stop; Left,
// Right, Home and End move the focus without choosing; Space and Enter choose; a click chooses; a
// mark in use names its account and says it swaps. Rings for tones 5 … 8 (AccountMark). With
// `colors`: one 28 px circle per color, and a ring around the chosen one (.ed__swatch).
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function key(k) {
        events.keyClick(k, Qt.NoModifier, -1)
    }
    function swatch(i) {
        return swatches.contentItem.children[i]
    }
    TestEvent { id: events }

    property var chosen: []

    Column {
        x: 40
        y: 40
        spacing: 16
        Button { id: before; text: "Before" }
        ColorSwatches {
            id: swatches
            label: "Color for Work"
            value: 3
            usedBy: ({ 1: "Gmail", 2: "Fastmail" })
            onChosen: tone => {
                test.chosen.push(tone)
                value = tone
            }
        }
        Button { id: after; text: "After" }
        ColorSwatches {
            id: circles
            label: "Color"
            colors: ["#3b82f6", "#f97316", "#84cc16"]
            value: 2
            onChosen: tone => value = tone
        }
    }

    Component.onCompleted: before.forceActiveFocus(Qt.TabFocusReason)

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "Tab moves into the group", until: () => true,
              then: () => test.key(Qt.Key_Tab) },
            { what: "the group has the focus", until: () => swatches.activeFocus,
              then: () => {
                  check(swatches.currentIndex === 2, "the keyboard starts on the chosen mark, Green")
                  check(swatch(2).showFocus, "the chosen mark shows the focus ring")
                  test.key(Qt.Key_Right)
                  check(swatches.currentIndex === 3 && swatches.value === 3, "Right moves the focus without choosing")
                  test.key(Qt.Key_End)
                  check(swatches.currentIndex === 7, "End goes to the last mark")
                  test.key(Qt.Key_Right)
                  check(swatches.currentIndex === 7, "Right stops at the end")
                  test.key(Qt.Key_Home)
                  check(swatches.currentIndex === 0, "Home goes to the first mark")
                  check(swatch(0).Accessible.name === "Blue, used by Gmail", "a mark in use names its account")
                  test.key(Qt.Key_Space)
                  check(test.chosen.length === 1 && test.chosen[0] === 1 && swatch(0).isChecked, "Space chooses Blue (the owner swaps with Gmail)")
                  test.key(Qt.Key_Left)
                  check(swatches.currentIndex === 0, "Left stops at the start")
                  test.key(Qt.Key_Right)
                  test.key(Qt.Key_Return)
                  check(test.chosen.length === 2 && test.chosen[1] === 2, "Enter chooses Orange")
                  test.key(Qt.Key_Tab)
              } },
            { what: "Tab leaves the group: one tab stop", until: () => after.activeFocus,
              then: () => {
                  events.mouseClick(swatch(5), 16, 16, Qt.LeftButton, Qt.NoModifier, -1)
                  check(test.chosen.length === 3 && test.chosen[2] === 6 && swatches.value === 6, "a click chooses the orange ring")
                  check(swatches.activeFocus && !swatch(5).showFocus, "a click focuses the group without a ring")
                  const mark = swatch(5).contentItem.children[0].children[0]
                  check(mark.ring && mark.border.width === 2 && mark.color.a === 0, "tone 6 is a 2 px ring")
                  const items = circles.contentItem.children.filter(c => c.tone !== undefined)
                  check(circles.count === 3 && items.length === 3, "one circle per color: " + items.length)
                  check(items[0].width === 28 && items[0].height === 28, "a circle is 28 px")
                  const fill = items[2].children.find(c => c.radius === c.width / 2 && c.border.width === 0 && c.color.a === 1)
                  check(!!fill && Qt.colorEqual(fill.color, "#84cc16"), "the third circle has the third color")
                  const ringOf = i => items[i].children.find(c => c.color.a === 0 && c.radius > 14)
                  check(ringOf(1).border.width === 2 && ringOf(0).border.width === 0, "the chosen color is ringed")
                  events.mouseClick(items[0], 14, 14, Qt.LeftButton, Qt.NoModifier, -1)
                  check(circles.value === 1 && ringOf(0).border.width === 2 && ringOf(1).border.width === 0, "a click chooses the first color")
                  check(!items[0].contentItem.children[0].visible, "no account mark in a circle")
              } },
        ]
    }
}
