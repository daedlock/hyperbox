import QtQuick
import Hyperbox
import Hyperbox.Ui

// What Calendar gives the command palette (CommandCenter): the actions of the event that has the
// keyboard focus, then Calendar's own actions. Also the Calendar shortcuts sheet, made on its
// first use.
Item {
    id: commands
    required property Item page
    readonly property bool opened: sheet.item?.visible ?? false
    readonly property var sources: [event, calendar]

    // `via`: the path that opened it (? by default), for the usage count.
    function openShortcuts(via = "shortcut") {
        Analytics.count("shortcuts_sheet", via)
        sheet.active = true
        sheet.item.open()
    }
    // The event block (week) or chip (month) that has the focus, or its part.
    function focusedEvent() {
        for (let item = commands.Window.activeFocusItem; item; item = item.parent) {
            if (item.occurrence?.key) return item
        }
        return null
    }

    CommandSource {
        id: event
        // The block the palette opened from: the focus goes to the palette's input.
        property Item block: null
        active: commands.page.activePage
        rank: 0
        prepare: () => { event.block = commands.focusedEvent() }
        groups: () => {
            const block = event.block, occurrence = block?.occurrence
            if (!occurrence) return []
            return [{title: qsTr("Event"), items: commands.page.eventActions(occurrence).map(action => Object.assign({}, action, {
                id: "event:" + action.id, hint: occurrence.title,
                run: () => commands.page.invokeEventAction(action.id, block, null, occurrence)}))}]
        }
    }
    CommandSource {
        id: calendar
        active: commands.page.activePage
        rank: 1
        showShortcuts: via => commands.openShortcuts(via)
        groups: () => {
            const page = commands.page
            const rows = []
            if (page.defaultCalendar)
                rows.push({id: "newEvent", label: qsTr("New event"), icon: "plus", kbd: Keymap.hint("calendar.newEvent"), run: () => page.createOnDate(page.viewDate)})
            rows.push({id: "today", label: qsTr("Go to today"), icon: "calendar", kbd: Keymap.hint("calendar.today"), run: () => page.selectDate(page.today)},
                      {id: "previousRange", label: qsTr("Previous range"), icon: "chevron-left", kbd: Keymap.hint("workspace.previous"), run: () => page.stepRange(-1)},
                      {id: "nextRange", label: qsTr("Next range"), icon: "chevron-right", kbd: Keymap.hint("workspace.next"), run: () => page.stepRange(1)})
            if (page.searchShown)
                rows.push({id: "search", label: qsTr("Search"), icon: "search", kbd: Keymap.hint("workspace.search"), run: () => page.focusSearch()})
            rows.push(...[
                ["day", qsTr("Day view"), Keymap.hint("calendar.dayView")], ["week", qsTr("Week view"), Keymap.hint("calendar.weekView")],
                ["month", qsTr("Month view"), Keymap.hint("calendar.monthView")]
            ].map(([mode, label, kbd]) => ({id: "view:" + mode, label, kbd, icon: "calendar", current: mode === page.viewMode, run: () => page.changeView(mode, false, "palette")})))
            rows.push({id: "shortcuts", label: qsTr("Keyboard shortcuts"), icon: "keyboard", kbd: Keymap.hint("workspace.shortcuts"), run: () => commands.openShortcuts("palette")})
            return [{title: qsTr("Calendar"), items: rows}]
        }
    }
    Loader {
        id: sheet
        active: false
        sourceComponent: ShortcutSheet {
            objectName: "calendarShortcutSheet"
            width: Math.min(720, parent?.width ?? 720)
            groups: [
                {title: qsTr("Calendar"), rows: [[qsTr("New event"), Keymap.hint("calendar.newEvent")], [qsTr("Today"), Keymap.hint("calendar.today")],
                    [qsTr("Next / previous"), Keymap.hint("workspace.next") + " " + Keymap.hint("workspace.previous")], [qsTr("Search"), Keymap.hint("workspace.search")]]},
                {title: qsTr("View"), rows: [[qsTr("Day"), Keymap.hint("calendar.dayView")], [qsTr("Week"), Keymap.hint("calendar.weekView")],
                    [qsTr("Month"), Keymap.hint("calendar.monthView")], [qsTr("Toggle sidebar"), Keymap.hint("workspace.toggleSidebar")]]},
                {title: qsTr("Booking"), rows: [[qsTr("Save event type"), Keymap.hint("booking.save")], [qsTr("Back to the calendar"), "Esc"]]},
                {title: qsTr("Workspace"), rows: [[qsTr("Mail"), Keymap.hint("app.goMail")], [qsTr("Calendar"), Keymap.hint("app.goCalendar")],
                    [qsTr("Command palette"), Keymap.hint("app.commandPalette")], [qsTr("Aliases"), Keymap.hint("app.aliases")], [qsTr("Settings"), Keymap.hint("app.settings")]]}
            ]
        }
    }
}
