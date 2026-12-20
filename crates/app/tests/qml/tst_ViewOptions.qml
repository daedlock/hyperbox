import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. View options on the demo engine with real clicks and keys
// (Hyperbox UI ViewOptions README, reading.md V1-V10): the button opens the
// popover, Show only Unread filters the list (the dot, the chip, "1 of 16 threads", the end
// line), the thread you read stays (V6), the chip's x shows all again, Shift V and the keyboard
// group by date (headers with counts, J skips them), and Reset gives back the default view.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var pane: shell.listPane
    readonly property var view: shell.listPane.listView
    readonly property var options: shell.listOptions
    readonly property var popover: shell.listOptions.popover
    TestEvent { id: input }
    QtObject { id: fakeWindow; signal closing(var event); function close() {} }
    Component.onCompleted: shell.compose.window = fakeWindow
    AppShell { id: shell; anchors.fill: parent }

    function find(item, predicate) {
        if (!item || !item.visible) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const result = find(child, predicate)
            if (result) return result
        }
        return null
    }
    function named(root, name) { return find(root, c => c.objectName === name) }
    function click(item) {
        check(item !== null, "a control to click")
        if (item) input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function key(value, modifiers = Qt.NoModifier) { input.keyClick(value, modifiers, -1) }
    function check(ok, detail) { if (!ok) console.error("FAIL: " + detail) }
    readonly property var button: named(pane, "viewOptionsButton")

    StepDriver {
        id: driver
        steps: [
            { what: "list ready", until: () => shell.threads.threadCount === 16 && view.count === 16 && button !== null,
              then: () => {
                  check(button.text === "View options" && !pane.viewModified, "V1: no dot on the default view")
                  check(pane.footerEnd === "16 threads", "V1: the footer counts threads, got " + pane.footerEnd)
                  check(pane.count === "1 unread", "the header has the quiet unread count, got " + pane.count)
                  click(button)
              } },
            { what: "the button opens the popover", until: () => popover.opened,
              then: () => {
                  check(pane.viewOpen && button.active, "the button shows its open state")
                  check(named(popover.contentItem, "viewReset").enabled === false, "Reset is disabled on the default view")
                  click(named(popover.contentItem, "onlyUnread"))
              } },
            { what: "Show only Unread filters the list", until: () => view.count === 1 && pane.viewModified,
              then: () => {
                  check(button.text === "View options, changed", "V8: the button's name says changed")
                  check(named(pane, "filterChip-unread") !== null, "V5: the chip shows under search")
                  check(pane.footerEnd === "1 of 16 threads", "V5: footer 1 of 16, got " + pane.footerEnd)
                  check(pane.filterEnd === "Only unread threads show.", "V5: the end line, got " + pane.filterEnd)
                  check(named(popover.contentItem, "viewReset").enabled, "Reset is enabled on a changed view")
                  key(Qt.Key_Escape)
              } },
            { what: "Esc closes the popover", until: () => !popover.opened && !popover.visible,
              then: () => {
                  check(button.activeFocus, "V2: the focus goes back to the button")
                  click(view.itemAtIndex(0))
              } },
            // The open thread is read after a moment: it stays in the list, now read (V6).
            { what: "the read thread stays", until: () => shell.threads.unreadCount === 0 && !view.itemAtIndex(0)?.unread,
              then: () => {
                  check(view.count === 1, "V6: the read thread stays under Unread, rows " + view.count)
                  check(pane.footerEnd === "1 of 16 threads", "V6: the kept row still counts, got " + pane.footerEnd)
                  click(named(pane, "filterChip-unread"))
              } },
            { what: "the chip removes the filter", until: () => view.count === 16 && !pane.viewModified,
              then: () => {
                  check(pane.filterChips.length === 0 && pane.filterEnd === "", "V7: no chip and no end line")
                  view.forceActiveFocus()
                  key(Qt.Key_V, Qt.ShiftModifier)
              } },
            { what: "Shift V opens the popover with the focus on Density",
              until: () => popover.opened && find(named(popover.contentItem, "viewDensity"), c => c.activeFocus && c.visualFocus) !== null,
              then: () => {
                  key(Qt.Key_Tab)
                  key(Qt.Key_Tab)
                  check(named(popover.contentItem, "viewGroup").trigger.activeFocus, "Tab reaches Group by")
                  key(Qt.Key_Space)
              } },
            { what: "the Group by list opens", until: () => named(popover.contentItem, "viewGroup").open,
              then: () => {
                  key(Qt.Key_Down)
                  key(Qt.Key_Return)
              } },
            { what: "grouped by date", until: () => pane.grouped && pane.groups.length > 0,
              then: () => {
                  check(pane.groups[0].key === "today" && pane.groups[0].count === 4, "V3: Today has 4 threads: " + JSON.stringify(pane.groups))
                  check(!pane.groups.some(g => g.key === "week"), "V3: an empty group is hidden")
                  check(view.section.property === "group", "the list makes a section per group")
                  key(Qt.Key_Escape)
              } },
            { what: "the popover closes", until: () => !popover.visible,
              then: () => {
                  view.forceActiveFocus()
                  view.currentIndex = 3
                  key(Qt.Key_J)
              } },
            { what: "J skips the header", until: () => view.currentIndex === 4,
              then: () => {
                  check(view.currentItem.subject !== undefined, "J lands on a thread row, not a header")
                  check(shell.threads.data(shell.threads.index(4, 0), 0x0100 + 15) === "yesterday", "the next row is in the next group")
              } },
            // A click within 250 ms of a close is the press that closed it (ListViewOptions.toggle).
            { what: "a moment after the close", until: () => Date.now() - popover.closedAt > 300,
              then: () => click(button) },
            { what: "the popover opens again", until: () => popover.opened,
              then: () => click(named(popover.contentItem, "viewReset")) },
            { what: "Reset gives back the default view", until: () => !pane.viewModified && !pane.grouped,
              then: () => {
                  check(pane.groups.length === 0, "no groups after Reset")
                  check(view.count === 16 && pane.footerEnd === "16 threads", "every thread shows again")
                  click(named(popover.contentItem, "onlyPeople"))
              } },
            { what: "Show only People hides automated mail", until: () => view.count === 9 && pane.viewModified,
              then: () => {
                  check(named(pane, "filterChip-people") !== null, "the People chip shows under search")
                  check(pane.footerEnd === "9 of 16 threads", "footer 9 of 16, got " + pane.footerEnd)
                  check(pane.filterEnd === "Only threads from people show.", "the people end line, got " + pane.filterEnd)
                  for (let i = 0; i < view.count; i++) {
                      const idx = shell.threads.index(i, 0)
                      check(!shell.threads.data(idx, 0x0100 + 9), "row " + i + " (" + shell.threads.data(idx, 0x0100 + 1) + ") is not automated")
                  }
                  click(named(popover.contentItem, "onlyFiles"))
              } },
            { what: "Show only People and Files keeps only personal threads with files", until: () => view.count === 4,
              then: () => {
                  check(named(pane, "filterChip-files") !== null && named(pane, "filterChip-people") !== null, "both chips show")
                  check(pane.footerEnd === "4 of 16 threads", "footer 4 of 16, got " + pane.footerEnd)
                  check(pane.filterEnd === "Only threads from people with files show.", "the combined end line, got " + pane.filterEnd)
                  key(Qt.Key_Escape)
              } },
            { what: "Esc closes the popover after People filter", until: () => !popover.opened && !popover.visible,
              then: () => click(named(pane, "filterChip-files")) },
            { what: "the Files chip leaves People on", until: () => view.count === 9 && pane.filterChips.length === 1,
              then: () => click(named(pane, "filterChip-people")) },
            { what: "the People chip shows all threads again", until: () => view.count === 16 && !pane.viewModified,
              then: () => {
                  check(pane.filterChips.length === 0 && pane.filterEnd === "", "no chips and no end line after clearing People")
              } },
        ]
    }
}
