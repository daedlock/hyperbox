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

    function openShortcuts() {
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
        showShortcuts: () => commands.openShortcuts()
        groups: () => {
            const page = commands.page
            const rows = []
            if (page.defaultCalendar)
                rows.push({id: "newEvent", label: qsTr("New event"), icon: "plus", kbd: "N", run: () => page.createOnDate(page.viewDate)})
            rows.push({id: "today", label: qsTr("Go to today"), icon: "calendar", kbd: "T", run: () => page.selectDate(page.today)},
                      {id: "previousRange", label: qsTr("Previous range"), icon: "chevron-left", kbd: "K", run: () => page.stepRange(-1)},
                      {id: "nextRange", label: qsTr("Next range"), icon: "chevron-right", kbd: "J", run: () => page.stepRange(1)})
            if (page.searchShown)
                rows.push({id: "search", label: qsTr("Search"), icon: "search", kbd: "/", run: () => page.focusSearch()})
            rows.push(...[
                ["day", qsTr("Day view"), "D"], ["week", qsTr("Week view"), "W"], ["month", qsTr("Month view"), "M"]
            ].map(([mode, label, kbd]) => ({id: "view:" + mode, label, kbd, icon: "calendar", current: mode === page.viewMode, run: () => page.changeView(mode, false, "palette")})))
            rows.push({id: "shortcuts", label: qsTr("Keyboard shortcuts"), icon: "keyboard", kbd: "?", run: () => commands.openShortcuts()})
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
                {title: qsTr("Calendar"), rows: [[qsTr("New event"), "N"], [qsTr("Today"), "T"], [qsTr("Next / previous"), "J K"], [qsTr("Search"), "/"]]},
                {title: qsTr("View"), rows: [[qsTr("Day"), "D"], [qsTr("Week"), "W"], [qsTr("Month"), "M"], [qsTr("Toggle sidebar"), "L"]]},
                {title: qsTr("Booking"), rows: [[qsTr("Save event type"), "Ctrl S"], [qsTr("Back to the calendar"), "Esc"]]},
                {title: qsTr("Workspace"), rows: [[qsTr("Mail"), "G M"], [qsTr("Calendar"), "G C"], [qsTr("Command palette"), "Ctrl K"], [qsTr("Settings"), "Ctrl ,"]]}
            ]
        }
    }
}
