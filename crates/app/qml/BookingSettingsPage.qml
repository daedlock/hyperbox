import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Settings › Booking (owner, 2026-11-28; the Booking app page of the Hyperbox Screens canvas): off,
// the setup, "Your link is ready", the booking settings when on, and their pages (an event type,
// hours, calendars, your page). Every "Set up booking" in the app opens here.
Rectangle {
    id: root
    objectName: "bookingSettingsPage"
    color: Theme.pageGround
    // The page asked for: "auto" (off or the settings), "setup", "done", "hub", "editor",
    // "hours", "calendars", "page".
    property string page: "auto"
    // The event type or the hours the page shows; "" for a new one.
    property string itemId: ""
    // The reply that started a setup: its recipient's name ("Back to your reply").
    property string reply: ""
    signal backToReply()
    signal closed()
    // "Send your link in a message": a new message with `text`.
    signal compose(string text)
    signal openBookings()
    signal shareTimes()
    function scrollTop() { if (loader.item && loader.item.contentY !== undefined) loader.item.contentY = 0 }

    Component.onCompleted: BookingKit.loadAccounts()
    readonly property string shown: !BookingKit.loaded ? "hub"
        : page === "auto" || (page === "setup" && !BookingKit.setup && !BookingKit.turnedOn) ? (BookingKit.turnedOn ? "hub" : "off")
        : !BookingKit.turnedOn && ["hub", "editor", "hours", "calendars", "page"].includes(page) ? "off"
        : page
    onShownChanged: Qt.callLater(() => { if (loader.item) loader.item.forceActiveFocus() })
    function open(page, id = "") {
        root.itemId = id
        root.page = page
    }
    // Esc on a page goes back to the settings; the settings and off leave Settings.
    readonly property bool busy: (turnOff.item?.visible ?? false) || ["editor", "hours", "calendars", "page", "done"].includes(shown)

    function toast(text, icon) {
        toastLoader.active = true
        const toastItem = toastLoader.item
        toastItem.tone = icon === "alert" ? "error" : ""
        toastItem.icon = icon || "check"
        toastItem.message = text
        toastItem.show()
    }

    BookingCall {
        id: startCall
        onDone: root.open("setup")
        onFailed: text => root.toast(text, "alert")
    }
    BookingCall { id: restart; onDone: root.open("setup") }

    Loader {
        id: loader
        anchors.fill: parent
        focus: true
        sourceComponent: ({ off: offPage, setup: setupPage, done: donePage, hub: hubPage, editor: editorPage,
                            hours: hoursPage, calendars: calendarsPage, page: profilePage })[root.shown] ?? hubPage
    }

    Component {
        id: offPage
        Flickable {
            contentWidth: width
            contentHeight: off.implicitHeight + 28 + 56
            boundsBehavior: Flickable.StopAtBounds
            clip: true
            WheelScroller { flickable: parent }
            BookingOff {
                id: off
                anchors { left: parent.left; top: parent.top; leftMargin: 56; topMargin: 28 }
                width: Math.min(880, parent.width - 112)
                saved: BookingKit.setup
                busy: startCall.busy
                transform: rise.shift
                EnterRise { id: rise; target: off; running: true }
                onStartClicked: startCall.run("setup", {})
                onResumeClicked: root.open("setup")
                onStartOverClicked: restart.run("saveSetup", Object.assign({}, BookingKit.setup, { step: 1 }))
            }
        }
    }
    Component {
        id: setupPage
        BookingSetup {
            onFinishLater: root.open("auto")
            onTurnedOn: root.open("done")
        }
    }
    Component {
        id: donePage
        BookingDone {
            reply: root.reply
            onDone: root.open("hub")
            onBackToReply: { root.open("hub"); root.backToReply() }
            onSendInMessage: link => root.compose(qsTr("Book a time with me: %1").arg(link))
            onNewEventType: root.open("editor", "")
            onOfferTimes: { root.open("hub"); root.closed() }
        }
    }
    Component {
        id: hubPage
        BookingHub {
            onEditEventType: id => root.open("editor", id)
            onNewEventType: root.open("editor", "")
            onEditHours: id => root.open("hours", id)
            onNewHours: root.open("hours", "")
            onChangeCalendars: root.open("calendars")
            onEditPage: root.open("page")
            onOpenBookings: root.openBookings()
            onShareTimes: root.shareTimes()
            onTurnOffClicked: {
                turnOff.active = true
                turnOff.item.open()
            }
            onMessage: (text, icon) => root.toast(text, icon)
        }
    }
    Component {
        id: editorPage
        BookingEditor {
            typeId: root.itemId
            onBack: root.open("hub")
            onMessage: (text, icon) => root.toast(text, icon)
            onEditHours: id => root.open("hours", id)
        }
    }
    Component {
        id: hoursPage
        BookingSubPage {
            id: hours
            title: hours.schedule?.name || qsTr("New hours")
            readonly property var original: BookingKit.schedule(root.itemId)
            property var schedule: JSON.parse(JSON.stringify(original ?? {
                id: Booking.newId("s"), name: qsTr("Hours %1").arg(BookingKit.schedules.length + 1), timezone: Booking.zone,
                weekly: [[], [[540, 1020]], [[540, 1020]], [[540, 1020]], [[540, 1020]], [[540, 1020]], []], overrides: {}
            }))
            dirty: JSON.stringify(schedule) !== JSON.stringify(original)
            readonly property var users: BookingKit.eventTypes.filter(t => t.config.scheduleId === root.itemId)
            onBack: root.open("hub")
            onSave: {
                Booking.edit(JSON.stringify({ op: "putSchedule", schedule: hours.schedule }))
                root.toast(qsTr("Saved. Your page shows the change now."), "check")
                root.open("hub")
            }
            // The setup's Hours step (artboard BookAppSetupHours) for one schedule.
            BookingGrid {
                Layout.fillWidth: true
                label: qsTr("Your week")
                labelExtras: [Label { style: Theme.text.labelSm; lineHeight: 24; color: Theme.fgSubtle; text: BookingKit.zoneLabel(hours.schedule.timezone) }]
                form: [BookingHoursStep {
                    Layout.fillWidth: true
                    title: qsTr("Hours")
                    lede: qsTr("When people can book you. Event types that use these hours change too.")
                    schedule: hours.schedule
                    onEdited: s => hours.schedule = s
                }, ColumnLayout {
                    // The service refuses to delete hours an event type uses, and every new
                    // event type needs hours: the last hours stay.
                    visible: !!hours.original && BookingKit.schedules.length > 1
                    Layout.fillWidth: true
                    Layout.topMargin: 12
                    spacing: 12
                    Separator { Layout.fillWidth: true }
                    Label {
                        visible: hours.users.length > 0
                        Layout.fillWidth: true
                        wrapMode: Text.WordWrap
                        style: Theme.text.caption
                        color: Theme.fgMuted
                        text: (hours.users.length === 1 ? qsTr("%1 uses these hours. Give it other hours first, then delete these.")
                            : qsTr("%1 use these hours. Give them other hours first, then delete these."))
                            .arg(hours.users.map(t => t.title).join(", "))
                    }
                    Button {
                        objectName: "bookingDeleteHours"
                        variant: "danger"; size: "sm"
                        enabled: hours.users.length === 0
                        text: qsTr("Delete hours")
                        onClicked: deleteHoursDialog.open()
                    }
                }]
                drawing: [
                    BookingWeek {
                        Layout.fillWidth: true
                        weekly: hours.schedule.weekly
                        onEdited: week => hours.schedule = Object.assign({}, hours.schedule, { weekly: week })
                    },
                    BalancedLabel {
                        Layout.topMargin: 12
                        horizontalAlignment: Text.AlignLeft
                        maximumWidth: 260
                        style: Theme.text.caption
                        color: Theme.fgMuted
                        text: qsTr("Drag the top or bottom of a block to change the hours. Click an empty day to add hours.")
                    }
                ]
            }
            Dialog {
                id: deleteHoursDialog
                title: qsTr("Delete %1?").arg(hours.original?.name ?? "")
                body: qsTr("No event type uses these hours. Bookings stay in your calendar.")
                confirmText: qsTr("Delete hours")
                danger: true
                onAccepted: {
                    const name = hours.original.name
                    Booking.edit(JSON.stringify({ op: "deleteSchedule", id: hours.original.id }))
                    root.toast(qsTr("Deleted “%1”").arg(name), "trash")
                    root.open("hub")
                }
            }
        }
    }
    Component {
        id: calendarsPage
        BookingSubPage {
            id: change
            title: qsTr("Calendars")
            // Every calendar of every account, with the service's choices on.
            readonly property var original: {
                const out = []
                for (const a of BookingKit.accounts)
                    for (const c of a.calendars) {
                        const on = BookingKit.calendars.find(x => x.connectionId === String(a.id) && x.remoteId === c.remoteId)
                        out.push({ connectionId: String(a.id), remoteId: c.remoteId, name: c.name, checkBusy: !!on?.checkBusy, target: !!on?.target })
                    }
                return out
            }
            property var choices: JSON.parse(JSON.stringify(original))
            dirty: JSON.stringify(choices) !== JSON.stringify(original)
            busy: saveCall.busy
            onBack: root.open("hub")
            onSave: saveCall.run("setCalendars", { calendars: change.choices.filter(c => c.checkBusy || c.target) })
            BookingCall {
                id: saveCall
                onDone: { root.toast(qsTr("Saved. Your page shows the change now."), "check"); root.open("hub") }
                onFailed: (text, field, code) => { if (code !== "cancelled") root.toast(text, "alert") }
            }
            // The setup's Calendars step (artboard BookAppSetupCalendars).
            BookingGrid {
                Layout.fillWidth: true
                label: qsTr("How Hyperbox finds your free times")
                form: [BookingCalendarsStep {
                    Layout.fillWidth: true
                    choices: change.choices
                    onEdited: c => change.choices = c
                }]
                drawing: [BookingFreeTimes {
                    Layout.fillWidth: true
                    choices: change.choices
                    weekly: BookingKit.schedules[0]?.weekly ?? []
                }]
            }
        }
    }
    Component {
        id: profilePage
        BookingSubPage {
            id: profile
            title: qsTr("Your page")
            readonly property var original: ({ name: BookingKit.host?.name ?? "", slug: BookingKit.host?.slug ?? "", welcome: BookingKit.host?.welcome ?? "" })
            property var fields: Object.assign({}, original)
            property string slugState: "free"
            dirty: JSON.stringify(fields) !== JSON.stringify(original)
            canSave: slugState === "free"
            onBack: root.open("hub")
            onSave: {
                Booking.edit(JSON.stringify({ op: "patchHost", patch: profile.fields }))
                root.toast(qsTr("Saved. Your page shows the change now."), "check")
                root.open("hub")
            }
            BookingCall {
                id: check
                onDone: answer => profile.slugState = answer.free ? "free" : "taken"
                onFailed: () => profile.slugState = "offline"
            }
            // The setup's Your link step (artboard BookAppSetupLink).
            BookingGrid {
                Layout.fillWidth: true
                label: qsTr("Your page")
                form: [ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 20
                    TextField {
                        Layout.fillWidth: true
                        label: qsTr("Your name")
                        hint: qsTr("Shown at the top of your page.")
                        text: profile.fields.name
                        onTextChanged: if (text !== profile.fields.name) profile.fields = Object.assign({}, profile.fields, { name: text })
                    }
                    TextField {
                        Layout.fillWidth: true
                        label: qsTr("Link")
                        prefix: BookingKit.base
                        text: profile.fields.slug
                        error: profile.slugState === "taken" ? qsTr("Someone else has %1.").arg(BookingKit.base + profile.fields.slug) : ""
                        hint: qsTr("Your old link stops working when you save.")
                        onTextChanged: {
                            const clean = String(text).toLowerCase().replace(/\s+/g, "-").replace(/[^a-z0-9-]/g, "").replace(/-{2,}/g, "-").slice(0, 40)
                            if (clean !== text) { text = clean; return }
                            if (clean === profile.fields.slug) return
                            profile.fields = Object.assign({}, profile.fields, { slug: clean })
                            if (clean === profile.original.slug) profile.slugState = "free"
                            else if (clean.length >= 3) check.run("slugCheck", { slug: clean, name: profile.fields.name })
                        }
                    }
                    TextField {
                        Layout.fillWidth: true
                        label: qsTr("Welcome line")
                        text: profile.fields.welcome
                        placeholderText: qsTr("Pick a time that works for you.")
                        onTextChanged: if (text !== profile.fields.welcome) profile.fields = Object.assign({}, profile.fields, { welcome: text })
                    }
                }]
                drawing: [BookingPageCard {
                    Layout.fillWidth: true
                    slug: profile.fields.slug
                    name: profile.fields.name
                    welcome: profile.fields.welcome || qsTr("Pick a time that works for you.")
                    types: BookingKit.eventTypes.filter(t => t.active && !t.secret).map(t => ({ title: t.title, meta: BookingKit.typeMeta(t), color: t.config.color }))
                }]
            }
        }
    }

    // J5: what turning off does, and what stays.
    BookingCall {
        id: turnOffCall
        onDone: { turnOff.item.busy = false; turnOff.item.close(); root.open("auto"); root.toast(qsTr("Booking is off. Your link no longer works."), "check") }
        onFailed: text => { turnOff.item.busy = false; turnOff.item.close(); root.toast(text, "alert") }
    }
    // J5 and the toasts are made when they first show: a popup makes its content when it is
    // made.
    Loader {
        id: turnOff
        active: false
        sourceComponent: Dialog {
            objectName: "bookingTurnOffDialog"
            readonly property int count: BookingKit.bookings("upcoming").length + BookingKit.bookings("pending").length
            readonly property int pending: BookingKit.bookings("pending").length
            title: qsTr("Turn off booking?")
            body: qsTr("Your link stops working, and the booking service deletes its copy of your calendar access.")
            details: [
                ...(count > 0 ? [BookingKit.count(count, qsTr("Your booking stays in your calendar, but people can no longer change it from their emails."), qsTr("Your %1 bookings stay in your calendar, but people can no longer change them from their emails."))
                    + (pending === 1 ? " " + qsTr("The booking that needs your OK is declined.")
                       : pending > 1 ? " " + qsTr("The %1 bookings that need your OK are declined.").arg(pending) : "")] : []),
                qsTr("Your event types stay on this computer for next time.")
            ]
            confirmText: qsTr("Turn off")
            danger: true
            closeOnConfirm: false
            busyText: qsTr("Turning off…")
            onAccepted: {
                busy = true
                turnOffCall.run("turnOff", {})
            }
            onClosed: Qt.callLater(() => turnOff.active = false)
        }
    }

    Loader { id: toastLoader; active: false; sourceComponent: Toast {} }
}
