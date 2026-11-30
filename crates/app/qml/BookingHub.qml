import QtCore
import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Settings › Booking while booking is on (artboards BookAppHubNew, BookAppHub, BookAppHubFull,
// BookAppHubMenu, BookAppHubPaused, BookAppHubCalError, BookAppHubUnreachable, BookAppHubOffline,
// BookAppHubLoading): the link and its state, then the settings in the Settings grid. A problem
// the host can fix is a warning banner with its one-click fix; with a banner action, Copy link is
// secondary so one primary shows.
Flickable {
    id: root
    objectName: "bookingHub"
    signal editEventType(string id)
    signal newEventType()
    signal editHours(string id)
    signal newHours()
    signal changeCalendars()
    signal editPage()
    signal openBookings()
    signal shareTimes()
    signal turnOffClicked()
    signal message(string text, string icon)

    contentWidth: width
    contentHeight: column.implicitHeight + 28 + 56
    boundsBehavior: Flickable.StopAtBounds
    clip: true
    WheelScroller { flickable: root }

    Component.onCompleted: BookingKit.loadAccounts()
    readonly property bool loading: !BookingKit.loaded
    readonly property var host: BookingKit.host ?? ({ name: "", slug: "", welcome: "", email: "", notifyEmail: true })
    readonly property var target: BookingKit.calendars.find(c => c.target) ?? null
    readonly property var targetAccount: BookingKit.account(target?.connectionId)
    // The calendar access that stopped working, and its account.
    readonly property var broken: BookingKit.brokenConnection
    readonly property var brokenAccount: BookingKit.account(broken?.id)
    // "paused", "calError", "offline", "unreachable", "auth" or "".
    readonly property string problem: BookingKit.paused ? "paused"
        : broken ? "calError"
        : BookingKit.offline ? "offline"
        : BookingKit.reach === "unreachable" || BookingKit.reach === "busy" ? "unreachable"
        : BookingKit.reach === "auth" ? "auth" : ""
    // Paused: the account that held the calendar, and the calendar that can take bookings now.
    readonly property var lastTarget: BookingKit.snapshot.lastTarget ?? null
    readonly property string removedName: BookingKit.account(lastTarget?.connectionId)?.name ?? BookingKit.connections.find(c => c.id === lastTarget?.connectionId)?.account ?? ""
    readonly property var candidate: {
        for (const connection of BookingKit.connections.filter(c => c.status === "ok")) {
            const account = BookingKit.account(connection.id)
            const calendars = (account?.calendars ?? []).filter(c => c.writable)
            const calendar = calendars.find(c => c.primary) ?? calendars[0]
            if (calendar) return { account: account, calendar: calendar }
        }
        return null
    }
    readonly property int upcoming: BookingKit.bookings("upcoming").length
    readonly property int pending: BookingKit.bookings("pending").length

    // Copy link shows "Copied" for 1.5 s.
    property string copied: ""
    Timer { id: copiedLater; interval: 1500; onTriggered: root.copied = "" }
    function copy(key, text) {
        BookingKit.copy(text)
        copied = key
        copiedLater.restart()
    }
    function edit(op, fields) { Booking.edit(JSON.stringify(Object.assign({ op: op }, fields))) }

    Settings {
        id: prefs
        location: AppInfo.settingsFile
        category: "booking"
        property bool notify: true
    }
    BookingCall {
        id: fix
        onFailed: (text, field, code) => { if (code !== "cancelled") root.message(text, "alert") }
    }
    BookingCall {
        id: singleUse
        onDone: answer => {
            BookingKit.copy(answer.url)
            root.message(qsTr("Single-use link copied. It works for one booking."), "link")
        }
        onFailed: text => root.message(text, "alert")
    }
    Connections {
        target: Booking
        function onOpenConsent(account, url) { Qt.openUrlExternally(url) }
        function onRefused(target, field, text) { if (target === "host" || target === "calendars") root.message(text, "alert") }
    }

    ColumnLayout {
        id: column
        anchors { left: parent.left; top: parent.top; leftMargin: 56; topMargin: 28 }
        width: Math.min(880, root.width - 112)
        spacing: 0
        transform: rise.shift
        EnterRise { id: rise; target: column; running: true }

        Label { style: Theme.text.title; text: qsTr("Booking"); Accessible.role: Accessible.Heading }
        BalancedLabel {
            Layout.topMargin: 4
            horizontalAlignment: Text.AlignLeft
            maximumWidth: 460
            style: Theme.text.body
            color: Theme.fgMuted
            text: BookingKit.paused || !root.target
                ? qsTr("People use your link to book a time when you are free. New bookings wait until you choose a calendar for them.")
                : qsTr("People use your link to book a time when you are free. New bookings go into %1 in %2.").arg(root.target.name).arg(root.targetAccount?.name ?? "")
        }

        // The problem the host can fix, with its fix.
        Banner {
            id: banner
            objectName: "bookingHubBanner"
            visible: !root.loading && root.problem !== ""
            Layout.fillWidth: true
            Layout.topMargin: 24
            tone: "warning"
            polite: root.problem === "offline" || root.problem === "unreachable"
            icon: ({ unreachable: "cloud-upload", offline: "wifi-off" })[root.problem] ?? "alert"
            text: root.problem === "paused" ? root.pausedText()
                : root.problem === "calError" ? qsTr("Hyperbox cannot check your %1 calendar. New bookings wait for your OK until you sign in again.").arg(root.brokenAccount?.name ?? root.broken?.account ?? "")
                : root.problem === "offline" ? qsTr("You are offline. Your links still work. Changes upload when you are online.")
                : root.problem === "auth" ? qsTr("Booking needs you to sign in again. Your links still work.")
                : qsTr("Hyperbox cannot reach the booking service. Your links still work. Changes upload when it is back.")
            action: root.problem === "paused" && root.candidate ? qsTr("Use %1 in %2").arg(root.candidate.calendar.name).arg(root.candidate.account.name)
                : root.problem === "calError" ? qsTr("Sign in again")
                : root.problem === "unreachable" ? qsTr("Try again") : ""
            primary: root.problem === "paused" || root.problem === "calError"
            secondaryAction: root.problem === "paused" && root.candidate ? qsTr("Choose another") : ""
            onActionClicked: {
                if (root.problem === "paused")
                    fix.run("useTarget", { account: Number(root.candidate.account.id), remoteId: root.candidate.calendar.remoteId, name: root.candidate.calendar.name })
                else if (root.problem === "calError")
                    fix.run("addAccess", { account: Number(root.broken.id) })
                else Booking.reload()
            }
            onSecondaryActionClicked: {
                root.contentY = Math.max(0, Math.min(root.contentHeight - root.height, targetRow.y))
                Qt.callLater(() => targetSelect.openList())
            }
        }

        // .bk-link: the state, the link, its bookings; Copy, Open, More.
        Surface {
            level: Theme.shadow.card
            radius: Theme.radiusLg
            color: Theme.surfaceCard
            id: linkCard
            objectName: "bookingLinkCard"
            Layout.fillWidth: true
            Layout.topMargin: 24
            implicitHeight: root.loading ? 100 : linkRow.implicitHeight + 36
            Loader {
                active: root.loading
                anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; leftMargin: 20; rightMargin: 20 }
                sourceComponent: Skeleton {
                    lines: [12, 42, 24]
                    barHeight: 10
                    color: Theme.surfaceCardPressed
                }
            }
            RowLayout {
                id: linkRow
                visible: !root.loading
                anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; leftMargin: 20; rightMargin: 16 }
                spacing: 16
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 4
                    RowLayout {
                        spacing: 7
                        Rectangle {
                            implicitWidth: 7; implicitHeight: 7; radius: 4
                            color: root.problem === "paused" || root.problem === "calError" ? Theme.warning
                                : root.problem === "unreachable" || root.problem === "offline" ? Theme.fgSubtle : Theme.success
                        }
                        Label {
                            objectName: "bookingLinkState"
                            style: Theme.text.labelSm
                            color: Theme.fgMuted
                            text: root.problem === "paused" ? qsTr("Paused")
                                : root.problem === "calError" ? qsTr("On · %1 needs sign-in").arg(root.brokenAccount?.name ?? "")
                                : root.problem === "unreachable" || root.problem === "offline" ? qsTr("On · changes wait to upload")
                                : qsTr("On")
                        }
                    }
                    Label {
                        Layout.fillWidth: true
                        style: Theme.text.subtitle
                        font.weight: Font.Normal
                        color: Theme.fgMuted
                        textFormat: Text.StyledText
                        elide: Text.ElideRight
                        text: BookingKit.base + "<span style='font-weight:500;color:" + Theme.fg + "'>" + BookingKit.slug + "</span>"
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 4
                        Label {
                            objectName: "bookingLinkMeta"
                            style: Theme.text.caption
                            color: Theme.fgMuted
                            text: root.upcoming + root.pending === 0
                                ? qsTr("No bookings yet. Share your link to get the first one.")
                                : (root.pending > 0
                                    ? BookingKit.count(root.upcoming + root.pending, qsTr("1 upcoming booking"), qsTr("%1 upcoming bookings")) + qsTr(", %1 needs your OK").arg(root.pending)
                                    : BookingKit.count(root.upcoming, qsTr("1 upcoming booking"), qsTr("%1 upcoming bookings"))) + (root.upcoming + root.pending > 0 ? " ·" : "")
                        }
                        TextLink {
                            objectName: "bookingSeeBookings"
                            visible: root.upcoming + root.pending > 0
                            text: qsTr("See bookings")
                            onClicked: root.openBookings()
                        }
                    }
                }
                Button {
                    objectName: "bookingCopyLink"
                    Layout.minimumWidth: 108
                    variant: banner.visible && banner.primary ? "secondary" : "primary"
                    icon.name: root.copied === "link" ? "check" : "copy"
                    text: root.copied === "link" ? qsTr("Copied") : qsTr("Copy link")
                    onClicked: root.copy("link", BookingKit.url)
                }
                IconButton { icon.name: "external"; text: qsTr("Open your page in the browser"); onClicked: Qt.openUrlExternally(BookingKit.url) }
                IconButton {
                    id: linkMore
                    objectName: "bookingLinkMore"
                    icon.name: "more"
                    text: qsTr("More for your link")
                    active: linkMenu.item?.visible ?? false
                    onClicked: {
                        linkMenu.active = true
                        linkMenu.item.popup(linkMore, linkMore.width - linkMenu.item.width, linkMore.height + 4)
                    }
                }
            }
        }
        // Made while it shows: a popup makes its content when it is made.
        Loader {
            id: linkMenu
            active: false
            sourceComponent: Menu {
                objectName: "bookingLinkMenu"
                implicitWidth: 272
                MenuItem {
                    objectName: "bookingSingleUse"
                    text: qsTr("Copy a single-use link")
                    icon.name: "link"
                    enabled: BookingKit.eventTypes.some(t => t.active)
                    onTriggered: singleUse.run("singleUse", { eventType: BookingKit.eventTypes.find(t => t.active).id })
                }
                MenuItem { text: qsTr("Share times in a message…"); icon.name: "calendar"; onTriggered: root.shareTimes() }
                MenuSeparator {}
                MenuItem { text: qsTr("Change the link name…"); icon.name: "pencil"; onTriggered: root.editPage() }
                MenuItem { text: qsTr("Edit your page…"); icon.name: "eye"; onTriggered: root.editPage() }
                MenuSeparator {}
                MenuText { note: true; text: qsTr("A single-use link works for one booking, then stops.") }
                onClosed: Qt.callLater(() => linkMenu.active = false)
            }
        }

        // The settings, in the Settings grid (28 px under the link).
        Item { implicitHeight: 28 }
        SettingRow {
            title: qsTr("Event types")
            description: qsTr("What people can book. Each one has its own link.")
            Surface {
                level: Theme.shadow.card
                radius: Theme.radiusLg
                color: Theme.surfaceCard
                Layout.fillWidth: true
                implicitHeight: typeList.implicitHeight
                ColumnLayout {
                    id: typeList
                    anchors { left: parent.left; right: parent.right; top: parent.top }
                    spacing: 0
                    Repeater {
                        model: root.loading ? 3 : BookingKit.eventTypes
                        delegate: ColumnLayout {
                            id: typeItem
                            required property var modelData
                            required property int index
                            Layout.fillWidth: true
                            spacing: 0
                            Separator { visible: typeItem.index > 0; Layout.fillWidth: true }
                            Loader {
                                Layout.fillWidth: true
                                sourceComponent: root.loading ? skeletonRow : typeRow
                                property var type: typeItem.modelData
                            }
                        }
                    }
                }
            }
            Button {
                objectName: "bookingNewEventType"
                visible: !root.loading
                variant: "ghost"; size: "sm"; icon.name: "plus"
                text: qsTr("New event type")
                onClicked: root.newEventType()
            }
        }
        Component {
            id: skeletonRow
            Item {
                implicitHeight: 60
                Skeleton { anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; leftMargin: 20; rightMargin: 20 } lines: [40, 26]; barHeight: 8; color: Theme.surfaceCardPressed }
            }
        }
        Component {
            id: typeRow
            // .bk-et: the color bar, the title with its tags and its line; Copy, the switch, a chevron.
            ListRow {
                id: row
                readonly property var et: parent.type
                objectName: "bookingEditType"
                leftPadding: 0
                rightPadding: 10
                text: et.title
                titleColor: et.active ? Theme.fg : Theme.fgMuted
                meta: (et.active ? "" : qsTr("Off · ")) + BookingKit.typeMeta(et)
                Accessible.name: qsTr("Edit %1").arg(et.title)
                onClicked: root.editEventType(et.id)
                leading: [Rectangle {
                    width: 3; height: 36; radius: 2
                    color: BookingKit.color(row.et.config.color)
                }]
                extras: [
                    Badge { visible: row.et.secret; icon: "lock"; text: qsTr("Link only") },
                    Badge { visible: row.et.config.requiresApproval; icon: "check-square"; text: qsTr("Asks first") }
                ]
                trailing: [RowLayout {
                    spacing: 6
                    IconButton {
                        objectName: "bookingCopyTypeLink"
                        size: "sm"
                        onCard: true
                        icon.name: root.copied === row.et.id ? "check" : "copy"
                        text: root.copied === row.et.id ? qsTr("Copied") : qsTr("Copy the link to %1").arg(row.et.title)
                        onClicked: root.copy(row.et.id, row.et.url)
                    }
                    Switch {
                        objectName: "bookingTypeActive"
                        Layout.leftMargin: 6
                        Layout.rightMargin: 4
                        hideLabel: true
                        text: qsTr("People can book %1").arg(row.et.title)
                        checked: row.et.active
                        onToggled: root.edit("putEventType", { eventType: Object.assign({}, row.et, { active: checked }) })
                    }
                }]
            }
        }

        SettingRow {
            title: qsTr("Hours")
            description: qsTr("When people can book you. Each event type uses one of these.")
            Surface {
                level: Theme.shadow.card
                radius: Theme.radiusLg
                color: Theme.surfaceCard
                Layout.fillWidth: true
                implicitHeight: hoursList.implicitHeight
                ColumnLayout {
                    id: hoursList
                    anchors { left: parent.left; right: parent.right; top: parent.top }
                    spacing: 0
                    Repeater {
                        model: root.loading ? 1 : BookingKit.schedules
                        delegate: ColumnLayout {
                            id: hoursItem
                            required property var modelData
                            required property int index
                            readonly property int used: BookingKit.eventTypes.filter(t => t.config.scheduleId === modelData.id).length
                            Layout.fillWidth: true
                            spacing: 0
                            Separator { visible: hoursItem.index > 0; Layout.fillWidth: true }
                            Loader {
                                active: root.loading
                                visible: active
                                Layout.fillWidth: true
                                sourceComponent: Item {
                                    implicitHeight: 60
                                    Skeleton { anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; leftMargin: 20; rightMargin: 20 } lines: [30, 52]; barHeight: 8; color: Theme.surfaceCardPressed }
                                }
                            }
                            ListRow {
                                visible: !root.loading
                                Layout.fillWidth: true
                                objectName: "bookingHoursRow"
                                text: hoursItem.modelData.name ?? ""
                                meta: BookingKit.weekSum(hoursItem.modelData.weekly ?? []) + (BookingKit.schedules.length > 1 || hoursItem.used > 1
                                    ? " · " + BookingKit.count(hoursItem.used, qsTr("1 event type"), qsTr("%1 event types")) : "")
                                onClicked: root.editHours(hoursItem.modelData.id)
                            }
                        }
                    }
                    // The dates with other hours, of every schedule.
                    ColumnLayout {
                        readonly property var off: {
                            const out = []
                            for (const s of BookingKit.schedules)
                                for (const d of Object.keys(s.overrides ?? {}))
                                    if (!(s.overrides[d] ?? []).length && !out.includes(d)) out.push(d)
                            return out.sort()
                        }
                        visible: !root.loading && off.length > 0
                        Layout.fillWidth: true
                        spacing: 0
                        Separator { Layout.fillWidth: true }
                        RowLayout {
                            Layout.fillWidth: true
                            Layout.margins: 12
                            Layout.leftMargin: 16
                            spacing: 8
                            Icon { name: "calendar"; size: 14; color: Theme.fgSubtle }
                            Label {
                                Layout.fillWidth: true
                                style: Theme.text.caption
                                color: Theme.fgMuted
                                elide: Text.ElideRight
                                readonly property var names: parent.parent.off.map(d => Format.locale.toString(new Date(d + "T12:00:00"), "MMM d"))
                                text: names.length === 1 ? qsTr("1 date with other hours: %1 is off.").arg(names[0])
                                    : qsTr("%1 dates with other hours: %2 are off.").arg(names.length).arg(names.slice(0, -1).join(", ") + qsTr(" and ") + names[names.length - 1])
                            }
                        }
                    }
                }
            }
            Button {
                objectName: "bookingNewHours"
                visible: !root.loading
                variant: "ghost"; size: "sm"; icon.name: "plus"
                text: qsTr("New hours")
                onClicked: root.newHours()
            }
        }
        SettingRow {
            visible: !root.loading
            title: qsTr("Calendars")
            description: qsTr("Busy times in these calendars are never offered.")
            Surface {
                level: Theme.shadow.card
                radius: Theme.radiusLg
                color: Theme.surfaceCard
                Layout.fillWidth: true
                implicitHeight: calendarList.implicitHeight
                ColumnLayout {
                    id: calendarList
                    anchors { left: parent.left; right: parent.right; top: parent.top }
                    spacing: 0
                    Repeater {
                        model: BookingKit.connections
                        delegate: ColumnLayout {
                            id: accountItem
                            required property var modelData
                            required property int index
                            readonly property var account: BookingKit.account(modelData.id)
                            readonly property int on: BookingKit.calendars.filter(c => c.connectionId === modelData.id && c.checkBusy).length
                            readonly property int all: account?.calendars.length ?? on
                            Layout.fillWidth: true
                            spacing: 0
                            Separator { visible: accountItem.index > 0; Layout.fillWidth: true }
                            RowLayout {
                                Layout.fillWidth: true
                                Layout.minimumHeight: 52
                                Layout.leftMargin: 16
                                Layout.rightMargin: 10
                                spacing: 10
                                AccountMark { tone: accountItem.account?.tone ?? 1 }
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 0
                                    Label { style: Theme.text.label; lineHeight: 18; text: accountItem.account?.name ?? accountItem.modelData.account }
                                    Label {
                                        Layout.fillWidth: true
                                        style: Theme.text.caption
                                        color: Theme.fgSubtle
                                        elide: Text.ElideRight
                                        text: (accountItem.all === 1 ? qsTr("%1 of 1 calendar").arg(accountItem.on) : qsTr("%1 of %2 calendars").arg(accountItem.on).arg(accountItem.all)) + " · "
                                            + (accountItem.modelData.kind === "google" ? qsTr("calendar access only") : qsTr("password, encrypted"))
                                    }
                                }
                                RowLayout {
                                    visible: accountItem.modelData.status === "error"
                                    spacing: 6
                                    Icon { name: "alert"; size: 14; color: Theme.danger }
                                    Label { style: Theme.text.caption; color: Theme.fg; text: qsTr("Sign-in expired") }
                                }
                                Button {
                                    visible: accountItem.modelData.status === "error"
                                    Layout.leftMargin: 4
                                    size: "sm"
                                    text: qsTr("Sign in again")
                                    loading: fix.busy
                                    onClicked: fix.run("addAccess", { account: Number(accountItem.modelData.id) })
                                }
                            }
                        }
                    }
                }
            }
            Button {
                objectName: "bookingChangeCalendars"
                variant: "ghost"; size: "sm"; icon.name: "pencil"
                text: qsTr("Change calendars")
                onClicked: root.changeCalendars()
            }
        }
        SettingRow {
            id: targetRow
            visible: !root.loading
            title: qsTr("Add bookings to")
            description: qsTr("New bookings become events in this calendar. Its account sends the invitation.")
            Select {
                id: targetSelect
                objectName: "bookingHubTarget"
                Layout.maximumWidth: 360
                label: qsTr("Add bookings to")
                hideLabel: true
                placeholder: qsTr("Choose a calendar")
                error: BookingKit.paused && root.removedName ? qsTr("Choose a calendar. %1 was removed.").arg(root.removedName) : ""
                options: BookingKit.calendars.filter(c => BookingKit.account(c.connectionId)?.calendars.find(x => x.remoteId === c.remoteId)?.writable ?? true).map(c => ({
                    value: c.connectionId + "/" + c.remoteId, label: c.name,
                    hint: BookingKit.account(c.connectionId)?.name ?? "", account: BookingKit.account(c.connectionId)?.tone ?? 0
                }))
                value: root.target ? root.target.connectionId + "/" + root.target.remoteId : undefined
                onActivated: v => root.edit("putCalendars", { calendars: BookingKit.calendars.map(c => Object.assign({}, c, { target: c.connectionId + "/" + c.remoteId === v, checkBusy: c.checkBusy || c.connectionId + "/" + c.remoteId === v })) })
            }
        }
        SettingRow {
            visible: !root.loading
            title: qsTr("Notifications")
            description: qsTr("When someone books, cancels or moves a booking.")
            ColumnLayout {
                spacing: 14
                Switch {
                    objectName: "bookingNotifyHere"
                    text: qsTr("On this computer")
                    checked: prefs.notify
                    onToggled: { prefs.notify = checked; Booking.setNotify(checked) }
                }
                Switch {
                    objectName: "bookingNotifyEmail"
                    text: qsTr("By email to %1").arg(root.host.email)
                    checked: root.host.notifyEmail ?? true
                    onToggled: root.edit("patchHost", { patch: { notifyEmail: checked } })
                }
            }
        }
        SettingRow {
            visible: !root.loading
            title: qsTr("Your page")
            description: qsTr("Your name, photo and welcome line, above your event types.")
            Surface {
                level: Theme.shadow.card
                radius: Theme.radiusLg
                color: Theme.surfaceCard
                Layout.fillWidth: true
                implicitHeight: 60
                ListRow {
                    anchors.fill: parent
                    objectName: "bookingEditPage"
                    text: root.host.name
                    meta: root.host.welcome || qsTr("Pick a time that works for you.")
                    onClicked: root.editPage()
                    leading: [Avatar { name: root.host.name; size: 32 }]
                }
            }
        }
        SettingRow {
            visible: !root.loading
            title: qsTr("Turn off booking")
            description: qsTr("Your link stops working, and the copied calendar access is deleted. Bookings stay in your calendar.")
            Button {
                objectName: "bookingTurnOff"
                variant: "danger"
                size: "sm"
                text: qsTr("Turn off booking")
                onClicked: root.turnOffClicked()
            }
        }
    }

    // "Booking is paused. You removed Gmail, which held the calendar for new bookings. With Team in
    // Fastmail, meetings get a video link from the booking service instead of Google Meet."
    function pausedText() {
        let text = root.removedName
            ? qsTr("Booking is paused. You removed %1, which held the calendar for new bookings.").arg(root.removedName)
            : qsTr("Booking is paused. No calendar takes new bookings.")
        if (root.candidate) {
            const wasGoogle = BookingKit.account(root.lastTarget?.connectionId)?.kind === "google" || BookingKit.connections.find(c => c.id === root.lastTarget?.connectionId)?.kind === "google" || !BookingKit.account(root.lastTarget?.connectionId)
            text += " " + (root.candidate.account.kind !== "google" && wasGoogle
                ? qsTr("With %1 in %2, meetings get a video link from the booking service instead of Google Meet.").arg(root.candidate.calendar.name).arg(root.candidate.account.name)
                : qsTr("New bookings can go into %1 in %2.").arg(root.candidate.calendar.name).arg(root.candidate.account.name))
        }
        return text
    }
}
