import QtQuick
import Hyperbox
import Hyperbox.Ui

// What the window gives the command palette (CommandCenter): the actions of the whole app, which
// every page shows after its own, and the Settings sections (first while Settings shows, with the
// app's actions otherwise). A section answers to its summary too: "theme" finds Appearance.
Item {
    id: commands
    required property var host
    required property QtObject appearance
    required property QtObject updates
    property Item mailShell: null
    property Item calendarPage: null
    property Item settings: null
    readonly property var sources: [settingsPage, app]
    SettingsSections { id: sections }

    readonly property bool onMail: !host.settingsOpen && !host.calendarOpen
    readonly property bool onCalendar: !host.settingsOpen && host.calendarOpen

    // The toast where the person looks: Calendar has its own, the mail shell's shows elsewhere.
    function copied(title) {
        if (onCalendar && calendarPage) calendarPage.bookingCopied(title)
        else mailShell?.compose.showToast({ message: qsTr("Copied the link to %1").arg(title) })
    }
    // updates.md, the palette: one of "Restart to update", "Update now", "Check for updates".
    function updateItems() {
        const u = commands.updates
        if (u.status === "unsupported") return []
        const version = u.newVersion
        if (u.menuAction === "restart")
            return [{ id: "update", label: qsTr("Restart to update"), hint: (u.status === "installed" ? qsTr("Hyperbox %1 is installed") : qsTr("Hyperbox %1 is ready")).arg(version), icon: "download", run: () => u.restart() }]
        if (u.menuAction === "update")
            return [{ id: "update", label: qsTr("Update now"), hint: qsTr("Hyperbox %1 is available").arg(version), icon: "download", run: () => u.aboutRequested("updateNow") }]
        if (["idle", "failed", "checkOff", "available"].includes(u.status))
            return [{ id: "update", label: qsTr("Check for updates"), hint: qsTr("Opens Settings › About"), icon: "refresh", run: () => u.aboutRequested("check") }]
        return []
    }
    // Booking (booking.md "Entry points"): the bookings list opens in Calendar, the rest in
    // Settings › Booking.
    function bookingItems() {
        if (!BookingKit.loaded) return []
        const open = view => commands.host.openBookingAt(view)
        if (!BookingKit.turnedOn) return [{ id: "setupBooking", label: qsTr("Set up booking"), icon: "link", run: () => open("setup") }]
        return BookingKit.eventTypes.map(t => ({ id: "copyBooking:" + t.id, label: qsTr("Copy booking link: %1").arg(t.title), icon: "copy",
                                                run: () => { BookingKit.copy(t.url); commands.copied(t.title) } }))
            .concat([{ id: "newEventType", label: qsTr("New event type"), icon: "plus", run: () => open("new") },
                     { id: "bookings", label: qsTr("Bookings"), icon: "people", run: () => open("bookings") }])
    }

    CommandSource {
        id: settingsPage
        active: commands.host.settingsOpen && !!commands.settings
        rank: 1
        groups: () => {
            const pages = commands.settings.pages
            return [{ title: qsTr("Settings"), items: pages.sections.map(name => commands.sectionItem(name, name === pages.section)) }]
        }
    }
    function sectionItem(name, current) {
        return { id: "section:" + name, label: name, icon: "settings", keywords: sections.summaries[name] ?? "",
                 current, run: () => commands.host.openSettingsSection(name) }
    }
    CommandSource {
        id: app
        rank: 2
        groups: () => {
            const w = commands.host
            const workspace = [{ id: "compose", label: qsTr("Compose"), icon: "pencil", kbd: commands.onMail ? Keymap.hint("mail.compose") : "", run: () => w.composeFromLaunch() }]
            if (commands.calendarPage?.defaultCalendar)
                workspace.push({ id: "newEvent", label: qsTr("New event"), icon: "plus", run: () => w.openCalendarAt("", "", true) })
            workspace.push(
                { id: "goMail", label: qsTr("Go to Mail"), icon: "mail", kbd: Keymap.hint("app.goMail"), current: commands.onMail, run: () => w.showWorkspace(false) },
                { id: "goCalendar", label: qsTr("Go to Calendar"), icon: "calendar", kbd: Keymap.hint("app.goCalendar"), current: commands.onCalendar, run: () => w.showWorkspace(true) },
                { id: "settings", label: qsTr("Settings"), icon: "settings", kbd: Keymap.hint("app.settings"), current: w.settingsOpen, run: () => w.showSettings(Qt.TabFocusReason) },
                { id: "checkMail", label: qsTr("Check for new mail"), icon: "refresh", run: () => MailService.retry() })
            const theme = [["system", qsTr("Mode: System")], ["dark", qsTr("Mode: Dark")], ["light", qsTr("Mode: Light")]]
                .map(([value, label]) => ({ id: "mode:" + value, label, icon: "droplet", current: commands.appearance.mode === value,
                                            run: () => commands.appearance.mode = value }))
            const groups = [{ title: qsTr("Workspace"), items: workspace.concat(commands.updateItems()) },
                            { title: qsTr("Appearance"), items: theme },
                            { title: qsTr("Booking"), items: commands.bookingItems() }]
            if (!w.settingsOpen)
                groups.push({ title: qsTr("Settings"), items: sections.names.map(name => commands.sectionItem(name, false)) })
            return groups
        }
    }
}
