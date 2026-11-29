import QtQuick
import Hyperbox
import Hyperbox.Ui

// The sidebar More menu and the reader More menus open the same Palette and Shortcuts artboards.
Item {
    id: commands
    required property Item shell
    readonly property bool opened: palette.visible || shortcuts.visible
    function openPalette() {
        commands.shell.readerActions.preparePalette()
        shortcuts.close()
        palette.query = ""
        palette.open()
        palette.input.forceActiveFocus()
    }
    function openShortcuts() {
        palette.close()
        shortcuts.open()
    }

    Shortcut { sequence: "Ctrl+K"; enabled: commands.shell.visible && commands.shell.mailContentActive && !commands.shell.compose.sheet.visible; onActivated: commands.openPalette() }
    Shortcut { sequence: "?"; enabled: commands.shell.visible && commands.shell.mailContentActive && !commands.shell.compose.sheet.visible; onActivated: commands.openShortcuts() }
    Shortcut { sequence: "Ctrl+Q"; enabled: commands.shell.visible && commands.shell.mailContentActive; onActivated: if (commands.shell.compose.mayQuit()) commands.shell.compose.quit() }

    CommandPalette {
        id: palette
        objectName: "globalCommandPalette"
        shortcutLink: true
        // With threads checked, the actions apply to them (artboard MultiSelectPalette).
        prefix: commands.shell.selecting ? qsTr("%1 selected").arg(commands.shell.threads.checkedCount) : ""
        readonly property var globals: [
            { label: qsTr("Compose"), icon: "pencil", kbd: "C", run: () => commands.shell.compose.newMessage() },
            { label: qsTr("Search"), icon: "search", kbd: "/", run: () => commands.shell.listPane.search.input.forceActiveFocus() },
            { label: qsTr("Settings"), icon: "settings", kbd: "Ctrl ,", run: () => commands.shell.openSettings(Qt.TabFocusReason) },
            { label: qsTr("Check for new mail"), icon: "refresh", run: () => MailService.retry() },
            { label: qsTr("Keyboard shortcuts"), icon: "keyboard", kbd: "?", run: () => commands.openShortcuts() }
        ].concat(updateItems)
        // updates.md, the palette: one of "Restart to update", "Update now", "Check for updates".
        readonly property var updateItems: {
            const u = commands.shell.updates
            if (!u || u.status === "unsupported") return []
            const version = u.newVersion
            if (u.menuAction === "restart")
                return [{ label: qsTr("Restart to update"), hint: (u.status === "installed" ? qsTr("Hyperbox %1 is installed") : qsTr("Hyperbox %1 is ready")).arg(version), icon: "download", run: () => u.restart() }]
            if (u.menuAction === "update")
                return [{ label: qsTr("Update now"), hint: qsTr("Hyperbox %1 is available").arg(version), icon: "download", run: () => u.aboutRequested("updateNow") }]
            if (["idle", "failed", "checkOff", "available"].includes(u.status))
                return [{ label: qsTr("Check for updates"), hint: qsTr("Opens Settings › About"), icon: "refresh", run: () => u.aboutRequested("check") }]
            return []
        }
        // Built while the palette shows: at start and while it is closed, nothing reads the
        // folders or the booking state.
        groups: {
            if (!palette.visible) return []
            const reader = commands.shell.readerActions
            const actions = (reader?.paletteItems ?? [])
                .map(item => Object.assign({}, item, {run: () => reader.runCurrent(item.id)})).concat(globals)
                .concat(commands.shell.folderGroupItems())
            const folders = [{ label: qsTr("Unified Inbox"), icon: "inbox", run: () => commands.shell.go(-1, "inbox", "") }]
            for (const a of commands.shell.nav.accounts) {
                for (const row of a.rows) {
                    folders.push({label: row.folder || row.label, hint: a.name, account: a.tone, icon: row.icon,
                                  run: () => commands.shell.go(a.id, row.key, row.folder)})
                }
            }
            // Booking (booking.md "Entry points"): the pages open in Calendar; a reply gets links.
            const compose = commands.shell.compose
            const booking = !BookingKit.loaded ? [] : !BookingKit.turnedOn ? [{ label: qsTr("Set up booking"), icon: "link", run: () => commands.shell.bookingRequested("setup") }]
                : (compose.replying ? BookingKit.eventTypes.filter(t => t.active).map(t => ({ label: qsTr("Insert booking link: %1").arg(t.title), icon: "link",
                        run: () => compose.insertBookingLink(t) }))
                    .concat([{ label: qsTr("Share times…"), icon: "clock", run: () => compose.shareBookingTimes() }]) : [])
                .concat(BookingKit.eventTypes.map(t => ({ label: qsTr("Copy booking link: %1").arg(t.title), icon: "copy",
                        run: () => { BookingKit.copy(t.url); compose.showToast({ message: qsTr("Copied the link to %1.").arg(t.title) }) } })))
                .concat([{ label: qsTr("New event type"), icon: "plus", run: () => commands.shell.bookingRequested("new") },
                         { label: qsTr("Bookings"), icon: "people", run: () => commands.shell.bookingRequested("bookings") }])
            const text = query.trim().toLocaleLowerCase()
            const matches = item => (item.label + " " + (item.hint ?? "")).toLocaleLowerCase().includes(text)
            return [{title: qsTr("Actions"), items: actions.filter(matches)},
                    {title: qsTr("Booking"), items: booking.filter(matches)},
                    {title: qsTr("Folders"), items: folders.filter(matches)}].filter(group => group.items.length)
        }
        onActivated: item => Qt.callLater(item.run)
        onShortcutsRequested: commands.openShortcuts()
    }
    ShortcutSheet { id: shortcuts; objectName: "globalShortcutSheet" }
}
