import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// HB-205: a calendar's color from its menu, on the week page with the live model and the demo
// store (Family has Google's #fad165). The test clicks the real "more" button, "Color" and a hue,
// then reads the pick back from the store (the range is read again after the write); then the
// keyboard path (Shift F10, Down, Enter, Up, Enter) picks the account color; then Esc, and a
// click on "Google's color" goes back to the server's color. Last, "Show only this" twice.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var serverBar
    property var personalBar
    TestEvent { id: input }
    CalendarWeekPage { id: week; anchors.fill: parent }

    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    // A failed check stops the test, as the rest of a step builds on it.
    function check(ok, text) {
        if (!ok) throw new Error(text)
    }
    function accountOf(name) {
        for (const account of week.accounts)
            if (account.calendars.some(c => c.name === name)) return account
        return null
    }
    // The head of the account's group in the sidebar: the rows show only in an open group.
    function groupHead(name) {
        const group = find(week, i => i.visible && i.toggled !== undefined && i.text === accountOf(name)?.name)
        return find(group, i => i.toggle !== undefined && i.clicked !== undefined)
    }
    function calendarOf(name) {
        for (const account of week.accounts)
            for (const c of account.calendars) if (c.name === name) return c
        return null
    }
    function row(name) { return find(week, i => i.visible && i.modelData?.name === name && i.menuOpen !== undefined) }
    function more() { return find(row("Family"), i => i.objectName === "calendarMore") }
    function overlay(name) { return find(week.Window.window.contentItem, i => i.visible && i.objectName === name) }
    function colorMenu() { return find(week, i => i.visible && i.objectName === "calendarWeekSidebar")?.colorMenu }
    function block(title) { return find(week, i => i.visible && i.occurrence?.title === title && i.clicked !== undefined) }
    function family() { return calendarOf("Family") }
    function brunch() { return block("Brunch with the family") }
    // A step clicks only a button that shows and is enabled. A chosen color reads the range again
    // and makes new rows: the driver waits for their layout, or a click lands where the new button
    // was before its polish.
    function clickable(item) { return item?.visible && item.enabled }
    function click(item) {
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function key(code, modifiers = Qt.NoModifier) { input.keyClick(code, modifiers, -1) }

    StepDriver {
        id: driver
        interval: 50
        steps: [
            { what: "Family's account opens", until: () => clickable(groupHead("Family")),
              then: () => click(groupHead("Family")) },
            { what: "Family starts in Google's color", until: () => family()?.colors && brunch() && clickable(more()),
              then: () => {
                  test.serverBar = family().colors.bar
                  test.personalBar = calendarOf("Personal").colors.bar
                  check(family().pick === null && family().server && String(brunch().colors.bar) === String(test.serverBar), "Family starts in Google's color")
                  check(brunch().Accessible.name.endsWith(", Family · Gmail"), "the tooltip names the account: " + brunch().Accessible.name)
                  click(more())
              } },
            { what: "the menu has Color", until: () => clickable(overlay("calendarMenuColor")),
              then: () => click(overlay("calendarMenuColor")) },
            { what: "the color menu opens", until: () => colorMenu()?.opened && clickable(overlay("calendarColorPick11")),
              then: () => {
                  const server = overlay("calendarColorServer")
                  check(server?.Accessible.checked && !overlay("calendarColorAccount").Accessible.checked, "Google's color has the check")
                  check(week.week.picks.length === 12 && !!overlay("calendarColorPick11"), "twelve hues")
                  click(overlay("calendarColorPick11"))
              } },
            // The pick comes back from the store.
            { what: "the pick is saved", until: () => family().pick === 11 && !colorMenu().visible,
              then: () => {
                  check(String(family().colors.bar) === String(week.week.picks[11]) && String(brunch().colors.bar) === String(family().colors.bar), "Family and its Events are Pink")
                  check(String(calendarOf("Personal").colors.bar) === String(test.personalBar), "no other calendar moves")
                  check(more()?.activeFocus, "the focus is back on the more button")
              } },
            { what: "Shift F10 on the calendar's name",
              then: () => {
                  const name = find(row("Family"), i => i.text === "Family" && i.flat !== undefined)
                  name.forceActiveFocus(Qt.TabFocusReason)
                  key(Qt.Key_F10, Qt.ShiftModifier)
              } },
            { what: "the keyboard menu opens", until: () => overlay("calendarMenuColor"),
              then: () => {
                  key(Qt.Key_Down)
                  key(Qt.Key_Return)
              } },
            { what: "the color menu opens on the checked hue", until: () => colorMenu().opened,
              then: () => {
                  check(colorMenu().current === "11", "the keyboard starts on the checked hue")
                  key(Qt.Key_Up)
                  key(Qt.Key_Up)
                  check(colorMenu().current === "account", "Up goes to Account color")
                  key(Qt.Key_Return)
              } },
            { what: "the account color is saved", until: () => family().pick === "account" && clickable(more()),
              then: () => {
                  check(!family().colors && String(brunch().colors.bar) === String(Theme.cal1Bar2), "the account shade")
                  click(more())
              } },
            { what: "the menu has Color", until: () => clickable(overlay("calendarMenuColor")),
              then: () => click(overlay("calendarMenuColor")) },
            { what: "the color menu opens", until: () => colorMenu()?.opened,
              then: () => key(Qt.Key_Escape) },
            { what: "Esc closes the color menu", until: () => !colorMenu().visible && clickable(more()),
              then: () => {
                  check(family().pick === "account", "Esc changes nothing")
                  click(more())
              } },
            { what: "the menu has Color", until: () => clickable(overlay("calendarMenuColor")),
              then: () => click(overlay("calendarMenuColor")) },
            { what: "the color menu has Google's color", until: () => colorMenu()?.opened && clickable(overlay("calendarColorServer")),
              then: () => click(overlay("calendarColorServer")) },
            { what: "Google's color is saved", until: () => family().pick === null && clickable(more()),
              then: () => {
                  check(String(family().colors.bar) === String(test.serverBar), "back to Google's color")
                  click(more())
              } },
            // "Show only this" hides Personal and Birthdays; Family and the other accounts stay.
            { what: "the menu has Show only this", until: () => clickable(overlay("calendarMenuShowOnly")),
              then: () => click(overlay("calendarMenuShowOnly")) },
            { what: "only Family of Gmail shows", until: () => block("Weekly planning") && !block("Lunch with Lina") && clickable(more()),
              then: () => {
                  const hidden = week.hiddenCalendars
                  check(hidden.includes(calendarOf("Personal").key) && hidden.includes(calendarOf("Birthdays").key)
                        && !hidden.includes(family().key) && !hidden.includes(calendarOf("Team").key), "only Family of Gmail: " + hidden)
                  check(!!brunch(), "Family's events stay")
                  click(more())
              } },
            // A second time shows the account's calendars again.
            { what: "the menu has Show only this", until: () => clickable(overlay("calendarMenuShowOnly")),
              then: () => click(overlay("calendarMenuShowOnly")) },
            { what: "every calendar shows again", until: () => block("Lunch with Lina"),
              then: () => check(week.hiddenCalendars.length === 0, "every calendar is shown again: " + week.hiddenCalendars) },
        ]
    }
}
