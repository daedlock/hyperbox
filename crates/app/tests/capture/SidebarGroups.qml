import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../qml"

// Capture driver for the account groups (artboard "Account groups" on the Sidebar page): the mail
// panel and the calendar panel at first launch (every group closed) and with one group open, as
// the artboard's frames. Demo accounts, example.com addresses.
//   hb capture crates/app/tests/capture/SidebarGroups.qml /tmp/groups-dark.png 1040 992 dark
Rectangle {
    id: test
    property bool busy: true
    color: Theme.canvas

    readonly property date day: new Date(2026, 10, 12, 12)
    function folders(list) {
        return [{ key: "inbox", folder: "", label: "Inbox", icon: "inbox", depth: 0, count: 0 }].concat(
            list.map(([label, depth, count]) => ({ key: "", folder: label, label: label, icon: "folder", depth: depth ?? 0, count: count ?? 0 })))
    }
    readonly property var mail: [
        { id: 1, name: "Gmail", tone: 1, address: "you@example.com", new: 4,
          rows: folders([["Promotions"], ["Social"], ["Updates"], ["Receipts"], ["Travel"], ["2026", 1]]) },
        { id: 2, name: "Outlook", tone: 2, address: "you@example.org", new: 2,
          rows: folders([["Clients", 0, 3], ["Invoices"], ["Newsletters", 0, 1]]) },
        { id: 3, name: "Work", tone: 3, address: "you@work.example.com", new: 6,
          rows: folders([["Hiring"], ["Legal"], ["Board"], ["Templates"]]) },
        { id: 4, name: "iCloud", tone: 4, address: "you@example.net", new: 0, rows: folders([["Family"], ["Archive 2025"]]) },
        { id: 5, name: "Fastmail", tone: 5, address: "you@mail.example.com", new: 0, rows: folders([["Running"], ["Book club"]]) }
    ]
    function calendars(key, names) {
        return names.map((name, i) => ({ name: name, key: key + ":" + name, shade: 1 + i % 3 }))
    }
    readonly property var calendarAccounts: [
        { key: "gmail", name: "Gmail", tone: 1, calendars: calendars("gmail", ["Personal", "Family", "Birthdays", "Holidays in Egypt", "Todoist"]) },
        { key: "outlook", name: "Outlook", tone: 2, calendars: calendars("outlook", ["Calendar"]) },
        { key: "work", name: "Work", tone: 3, calendars: calendars("work", ["Team", "Interviews", "Releases", "On call"]) },
        { key: "icloud", name: "iCloud", tone: 4, calendars: calendars("icloud", ["Home", "Kids", "Subscriptions"]) },
        { key: "fastmail", name: "Fastmail", tone: 5, calendars: calendars("fastmail", ["Running", "Travel", "Book club"]) },
        // A long name with many calendars: the head shows three colors and "+N" (it once looped in
        // the layout and froze the app).
        { key: "team", name: "you@team-calendars.example.com", tone: 6,
          calendars: calendars("team", ["Design", "Product", "Support", "Sales", "Hiring", "Launches", "Holidays", "Office"]) }
    ]

    CalendarPalette { id: eventPalette }

    component MailPanel: Sidebar {
        height: test.height
        accounts: test.mail
        unified: 12
    }
    component CalendarPanel: CalendarWeekSidebar {
        width: Theme.sidebarWidth
        height: test.height
        rangeStart: test.day; focusDate: test.day; today: test.day; viewMode: "week"
        busyDays: []; firstDay: 0; scope: ""; paletteData: eventPalette
        hiddenCalendars: ["gmail:Holidays in Egypt", "icloud:Subscriptions"]
        accounts: test.calendarAccounts
    }

    Row {
        spacing: 20
        MailPanel {}
        // Gmail is open.
        MailPanel { accounts: test.mail.map(a => Object.assign({}, a, { open: a.id === 1 })) }
        CalendarPanel {}
        CalendarPanel { openGroups: ["gmail"] }
    }

    Timer {
        interval: 600
        running: true
        onTriggered: test.busy = false
    }
}
