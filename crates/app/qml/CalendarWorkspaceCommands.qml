import QtQuick
import Hyperbox
import Hyperbox.Ui

// Created on the first invocation in Calendar, so the inactive workspace has no global shortcuts.
Item {
    id: commands
    required property Item calendarPage
    readonly property bool opened: palette.visible || shortcuts.visible

    function openPalette() {
        shortcuts.close()
        palette.query = ""
        palette.open()
        palette.input.forceActiveFocus()
    }
    function openShortcuts() { palette.close(); shortcuts.open() }
    // The palette's Booking commands (booking.md "Entry points"); `open(view)` opens a booking page.
    function bookingRows(open, copied) {
        if (!BookingKit.loaded) return []
        if (!BookingKit.turnedOn) return [{label: qsTr("Set up booking"), icon: "link", run: () => open("setup")}]
        return BookingKit.eventTypes.map(t => ({label: qsTr("Copy booking link: %1").arg(t.title), icon: "link",
                                         run: () => { BookingKit.copy(t.url); copied(t.title) }}))
            .concat([{label: qsTr("New event type"), icon: "plus", run: () => open("new")},
                     {label: qsTr("Bookings"), icon: "people", run: () => open("bookings")}])
    }

    CommandPalette {
        id: palette
        objectName: "calendarCommandPalette"
        placeholder: qsTr("Find a calendar command")
        shortcutLink: true
        groups: {
            if (!visible) return []
            const page = commands.calendarPage
            const rows = [
                {label: qsTr("Go to today"), icon: "calendar", kbd: "T", run: () => page.selectDate(page.today)},
                {label: qsTr("Previous range"), icon: "chevron-left", kbd: "K", run: () => page.stepRange(-1)},
                {label: qsTr("Next range"), icon: "chevron-right", kbd: "J", run: () => page.stepRange(1)}
            ]
            if (page.defaultCalendar)
                rows.unshift({label: qsTr("New event"), icon: "plus", kbd: "N", run: () => page.createOnDate(page.viewDate)})
            rows.push(...[
                ["day", qsTr("Day view"), "D"], ["week", qsTr("Week view"), "W"], ["month", qsTr("Month view"), "M"]
            ].map(([mode, label, kbd]) => ({label, kbd, icon: "calendar", current: mode === page.viewMode, run: () => page.changeView(mode)})))
            const workspace = [
                {label: qsTr("Open Mail"), icon: "mail", kbd: "G M", run: () => page.mailRequested(Qt.TabFocusReason)},
                {label: qsTr("Settings"), icon: "settings", kbd: "Ctrl ,", run: () => page.settingsRequested(Qt.TabFocusReason)},
                {label: qsTr("Keyboard shortcuts"), icon: "keyboard", kbd: "?", run: commands.openShortcuts}
            ]
            const text = query.trim().toLocaleLowerCase()
            const booking = commands.bookingRows(view => page.openBooking(view), title => page.bookingCopied(title))
            return [{title: qsTr("Calendar"), items: rows}, {title: qsTr("Booking"), items: booking}, {title: qsTr("Workspace"), items: workspace}]
                .map(group => ({title: group.title, items: group.items.filter(row => row.label.toLocaleLowerCase().includes(text))}))
                .filter(group => group.items.length)
        }
        onActivated: item => Qt.callLater(item.run)
        onShortcutsRequested: commands.openShortcuts()
    }
    ShortcutSheet {
        id: shortcuts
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
