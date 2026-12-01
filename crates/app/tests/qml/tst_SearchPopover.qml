import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The search popover: a click on a filter, the grey completion and Tab, Backspace on a chip, a
// query error and its fix, Esc, the keyboard in the filter row, the quiet error out of focus, and
// a press outside.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy
    AppShell { id: shell; anchors.fill: parent }
    TestEvent { id: input }
    readonly property var field: shell.listPane.search
    readonly property var assistant: shell.searchAssistant
    function expect(condition, message) { if (!condition) console.error("FAIL: " + message) }
    function key(value, modifiers = Qt.NoModifier) { input.keyClick(value, modifiers, -1) }
    function type(text) { for (const c of text) input.keyClickChar(c, Qt.NoModifier, -1) }
    function find(item, match) {
        if (!item) return null
        if (item.visible !== false && match(item)) return item
        for (const c of item.children ?? []) { const hit = find(c, match); if (hit) return hit }
        return null
    }
    function click(item) { input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function today() {
        const d = new Date(), pad = n => String(n).padStart(2, "0")
        return d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate())
    }
    StepDriver {
        id: driver
        interval: 25
        timeout: 8000
        steps: [
            { what: "the inbox loads", until: () => shell.threads.threadCount >= 14,
              then: () => test.field.input.forceActiveFocus(Qt.ShortcutFocusReason) },
            { what: "focus opens every filter", until: () => test.assistant.mode === "filters" && test.assistant.popover.opened,
              then: () => test.click(test.find(test.assistant.popover.contentItem, i => i.text === "Unread" && i.clicked !== undefined)) },
            { what: "a click on Unread adds its chip", until: () => test.field.chips.length === 1,
              then: () => {
                  test.expect(test.field.chips[0] === "is:unread", "Unread is is:unread: " + test.field.chips)
                  test.expect(test.field.input.activeFocus, "the focus stays in the field")
                  test.type("lin")
              } },
            { what: "a plain word gets a grey completion and no popover", until: () => test.field.completion !== "",
              then: () => {
                  test.expect(test.assistant.mode === "", "the popover stays closed while a word is typed")
                  test.key(Qt.Key_Tab)
              } },
            { what: "Tab makes the person a chip", until: () => test.field.chips.length === 2,
              then: () => {
                  test.expect(test.field.chips[1].startsWith("from:") && test.field.text === "", "Tab: a from: chip, " + test.field.chips)
                  test.key(Qt.Key_Backspace)
              } },
            { what: "Backspace opens the last chip again as text", until: () => test.field.chips.length === 1,
              then: () => {
                  test.expect(test.field.text.startsWith("from:"), "the chip's query is the text: " + test.field.text)
                  test.field.clearQuery()
                  test.type("after:soon")
              } },
            { what: "an unfinished clause is no error yet", until: () => test.field.text === "after:soon",
              then: () => {
                  test.expect(test.assistant.mode !== "problem" && test.field.problem === "", "no error while the clause is typed")
                  test.key(Qt.Key_Return)
              } },
            { what: "Enter shows the error and its fix", until: () => test.assistant.mode === "problem",
              then: () => {
                  test.expect(test.field.problem.includes("after:soon") && test.field.problemStart === 0, "the field marks the clause")
                  test.expect(shell.listPane.footerTone !== "danger", "the list footer never shows a query error")
                  test.key(Qt.Key_Return)
              } },
            { what: "Enter takes the first fix", until: () => test.field.chips.length === 1,
              then: () => {
                  test.expect(test.field.chips[0] === "after:" + test.today() && test.field.text === "", "after:soon became Today: " + test.field.chips)
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc closes the popover and keeps the query", until: () => test.assistant.mode === "",
              then: () => {
                  test.expect(test.field.chips.length === 1 && test.field.input.activeFocus, "Esc only closed the popover")
                  test.type("x")
                  test.key(Qt.Key_Backspace)
              } },
            { what: "an edit opens it again", until: () => test.assistant.mode === "filters",
              then: () => { test.key(Qt.Key_Down); test.key(Qt.Key_Right) } },
            { what: "↓ and → move in the filter row", until: () => test.assistant.current === 1,
              then: () => test.key(Qt.Key_Return) },
            { what: "Enter on To waits for a person", until: () => test.assistant.pendingKey === "to" && test.assistant.mode === "options",
              then: () => {
                  test.expect(test.field.pendingLabel === "To", "the open chip says To")
                  test.key(Qt.Key_Escape)
                  test.key(Qt.Key_Escape)
              } },
            { what: "a second Esc drops the open chip", until: () => test.assistant.pendingKey === "",
              then: () => {
                  test.field.clearQuery()
                  test.type("after:soon ")
                  shell.listPane.listView.forceActiveFocus()
              } },
            { what: "out of focus, the error is quiet", until: () => !test.field.input.activeFocus && test.field.problem !== "",
              then: () => {
                  test.expect(test.assistant.mode === "" && !test.assistant.popover.opened, "no popover out of focus")
                  test.expect(test.find(test.field, i => i.Accessible.name === test.field.problem && i.clicked !== undefined) !== null, "the alert shows in the field")
                  test.field.clearQuery()
                  test.field.input.forceActiveFocus(Qt.ShortcutFocusReason)
              } },
            { what: "the popover opens again", until: () => test.assistant.popover.opened,
              // The reader takes no focus on a click.
              then: () => input.mouseClick(shell, shell.width - 200, shell.height / 2, Qt.LeftButton, Qt.NoModifier, -1) },
            { what: "a press in the reader closes it", until: () => !test.assistant.popover.visible && !test.field.input.activeFocus },
        ]
    }
}
