import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Settings › Appearance › Account in the list: four cards (Bar, Dot,
// Icon, Avatar), two per row, with a preview each; a click chooses; one tab stop, the arrows choose; the chosen card has the fg edge
// and its check; the previews show the person's accounts (their colors and icons) with three or
// more, else the samples; Comfortable makes the rows taller and keeps the Dot style's dot by the
// time; one card per row when the room is short.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 900
    height: 400

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function key(k) {
        events.keyClick(k, Qt.NoModifier, -1)
    }
    TestEvent { id: events }
    // The visible items under `item` named `name`.
    function named(item, name) {
        let out = item.visible && item.objectName === name ? [item] : []
        for (const c of item.children) out = out.concat(named(c, name))
        return out
    }
    property real compactHeight: 0

    property var chosen: []
    Column {
        x: 20
        y: 20
        spacing: 12
        Button { id: before; text: "Before" }
        AccountStyleChoice {
            id: choice
            width: 720
            value: "bar"
            accounts: [{ tone: 1, iconPath: "M3 3h18", letter: "G" }, { tone: 7, iconPath: "", letter: "F" }, { tone: 9, iconPath: "", letter: "W" }]
            onActivated: v => { test.chosen.push(v); value = v }
        }
    }

    StepDriver {
        id: driver
        steps: [
            { what: "four cards", until: () => true,
              then: () => {
                  check(choice.cards.count === 4 && !choice.stacked, "four cards, two per row")
                  const bar = choice.cards.itemAt(0)
                  check(bar.chosen && bar.background.border.width === 1.5 && Qt.colorEqual(bar.background.border.color, Theme.fg), "the chosen card's fg edge")
                  check(choice.rows[1].tone === 7 && choice.rows[1].letter === "F", "the previews show the person's accounts")
                  events.mouseClick(choice.cards.itemAt(2), 40, 20, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click chooses", until: () => choice.value === "icon",
              then: () => {
                  check(test.chosen.join() === "icon", "activated(icon)")
                  before.forceActiveFocus(Qt.TabFocusReason)
                  test.key(Qt.Key_Tab)
              } },
            { what: "one tab stop", until: () => choice.activeFocus,
              then: () => {
                  test.key(Qt.Key_Left)
                  check(choice.value === "dot", "Left chooses Dot")
                  test.key(Qt.Key_End)
                  check(choice.value === "avatar", "End chooses Avatar")
                  test.key(Qt.Key_Home)
                  check(choice.value === "bar", "Home chooses Bar")
                  test.key(Qt.Key_Up)
                  check(choice.value === "bar", "Up stops at the first")
                  const dot = choice.cards.itemAt(1)
                  check(named(dot, "previewTimeDot").length === 3, "Compact: the dot by the time")
                  test.compactHeight = dot.height
                  choice.density = "comfortable"
              } },
            { what: "Comfortable: taller rows, the dot still by the time", until: () => choice.cards.itemAt(1).height > test.compactHeight,
              then: () => {
                  const dot = choice.cards.itemAt(1)
                  check(named(dot, "previewTimeDot").length === 3, "Comfortable: the dot by the time")
                  choice.accounts = []
                  choice.width = 400
              } },
            { what: "narrow: one card per row; no accounts: the samples", until: () => choice.stacked,
              then: () => check(choice.rows[0].letter === "W" && choice.rows.length === 3, "the samples fill in") },
        ]
    }
}
