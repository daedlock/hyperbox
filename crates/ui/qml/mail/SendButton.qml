import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Send, and its other ways to send: the primary Send and, joined to its right, a chevron that
// opens the send menu above it (Ctrl Shift L: `openMenu(true)`).
//     SendButton { canSend: true; onSendClicked: … ; onSendLaterChosen: when => … }
// The menu: "Send and archive" (in a reply, `canArchive`), then Send later's times: "Later
// today" (3 hours from now, rounded up to the next full hour, while that is before 18:00: 02:29
// gives 06:00), "This evening" (18:00, until
// 17:30), "Tomorrow morning" (08:00), "Monday morning" (08:00, on Friday and Saturday: on Sunday
// it is tomorrow morning), "Pick a date and time…" (DateTimePicker), and a note that Hyperbox must
// be open at that time. `sendLaterChosen(date)` gives the time; the composer checks the
// recipients first, as for Send.
RowLayout {
    id: root

    property bool canSend: true
    property bool sending: false
    // The chevron and its menu; false: Send alone.
    property bool canSendLater: true
    property bool canArchive: false
    // The clock the times start from when the menu opens; a test sets it.
    property var clock: () => new Date()
    property date now: clock()
    // On a card (the sheet): the chevron's tooltip and the picker follow it.
    property bool onCard: false
    readonly property alias sendButton: send
    readonly property alias menuButton: more
    // The menu and the picker, once made.
    readonly property var menu: menuLoader.item
    readonly property var picker: pickerLoader.item
    readonly property bool menuOpen: menu?.visible === true
    readonly property bool pickerOpen: picker?.visible === true

    signal sendClicked()
    signal sendLaterChosen(date when)
    signal sendAndArchiveClicked()

    // The times the menu offers at `from`: [{ key, label, when }].
    function presets(from) {
        const at = (days, hour) => new Date(from.getFullYear(), from.getMonth(), from.getDate() + days, hour, 0)
        const list = []
        // Never earlier than 3 hours from now. The seconds do not count: 09:00:20 gives 12:00.
        const later = new Date(from.getTime() + 3 * 3600000)
        later.setMinutes(later.getMinutes() > 0 ? 60 : 0, 0, 0)
        if (later.getDate() === from.getDate() && later.getHours() < 18)
            list.push({ key: "laterToday", label: qsTr("Later today"), when: later })
        if (from.getHours() * 60 + from.getMinutes() < 17 * 60 + 30)
            list.push({ key: "evening", label: qsTr("This evening"), when: at(0, 18) })
        list.push({ key: "tomorrow", label: qsTr("Tomorrow morning"), when: at(1, 8) })
        const day = from.getDay()
        if (day === 5 || day === 6)
            list.push({ key: "monday", label: qsTr("Monday morning"), when: at(8 - day, 8) })
        return list
    }

    function openMenu(keyboard) {
        if (!canSendLater || !canSend) return
        // The times are those of the moment it opens.
        now = clock()
        menuLoader.active = true
        const menu = menuLoader.item
        // Above the chevron, its right edge at the chevron's, 4 px away. Bound: a menu made just
        // now has no height until its items are laid out.
        menu.parent = more
        menu.x = Qt.binding(() => more.width - menu.width)
        menu.y = Qt.binding(() => -menu.height - 4)
        menu.open()
        if (keyboard && menu.navigable().length) menu.makeCurrent(menu.navigable()[0])
    }
    function openPicker() {
        pickerLoader.active = true
        pickerLoader.item.now = clock()
        pickerLoader.item.open()
    }

    // A menu takes items, not a Repeater: one item for each time, shown when it applies.
    component Preset: MenuItem {
        required property string key
        readonly property var preset: root.presets(root.now).find(p => p.key === key) ?? null
        objectName: "sendLater:" + key
        visible: preset !== null
        height: visible ? implicitHeight : 0
        text: preset?.label ?? ""
        meta: preset ? Format.sendTime(preset.when.getTime() / 1000, true, root.now.getTime()) : ""
        onTriggered: root.sendLaterChosen(preset.when)
    }

    spacing: 1

    Button {
        id: send
        objectName: "sendButton"
        variant: "primary"
        onCard: root.onCard
        join: more.visible ? "start" : ""
        icon.name: "send"
        text: qsTr("Send")
        kbd: "Ctrl Enter"
        enabled: root.canSend
        loading: root.sending
        loadingLabel: qsTr("Sending…")
        onClicked: root.sendClicked()
    }
    Button {
        id: more
        objectName: "sendMenuButton"
        visible: root.canSendLater && !root.sending
        variant: "primary"
        onCard: root.onCard
        join: "end"
        icon.name: "chevron-down"
        tooltip: qsTr("Send later")
        kbd: "Ctrl Shift L"
        enabled: root.canSend
        Accessible.name: qsTr("Send later")
        onClicked: root.openMenu(false)
    }

    // A popup makes its items when it is made: the menu and the picker wait for their first use.
    Loader {
        id: menuLoader
        active: false
        sourceComponent: Menu {
            objectName: "sendMenu"
            // Room for "Send and archive" and its three keys.
            implicitWidth: 296
            MenuItem {
                objectName: "sendAndArchive"
                visible: root.canArchive
                height: visible ? implicitHeight : 0
                text: qsTr("Send and archive")
                icon.name: "archive"
                kbd: "Ctrl Alt Enter"
                onTriggered: root.sendAndArchiveClicked()
            }
            MenuSeparator { visible: root.canArchive; height: visible ? implicitHeight : 0 }
            MenuText { text: qsTr("Send later") }
            Preset { key: "laterToday" }
            Preset { key: "evening" }
            Preset { key: "tomorrow" }
            Preset { key: "monday" }
            MenuItem {
                objectName: "sendLater:pick"
                text: qsTr("Pick a date and time…")
                icon.name: "calendar"
                onTriggered: Qt.callLater(root.openPicker)
            }
            MenuSeparator {}
            MenuText {
                note: true
                text: qsTr("Hyperbox must be open at that time.")
            }
        }
    }
    Loader {
        id: pickerLoader
        active: false
        sourceComponent: DateTimePicker {
            objectName: "sendLaterPicker"
            anchor: more
            // Inside the composer: its right edge at the chevron's.
            alignRight: true
            onAccepted: when => root.sendLaterChosen(when)
        }
    }
}
