import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Settings › Booking while booking is off (Hyperbox Screens, page Settings: SettingsLayout, Booking
// off): one action ("Set up booking", or "Continue setup" when a setup is saved on this computer),
// and what the booking service keeps.
SettingsPage {
    id: root
    objectName: "bookingOff"
    // A setup is saved on this computer: { slug, calendars, step } (the snapshot's `setup`).
    property var saved: null
    property bool busy: false
    signal startClicked()
    signal resumeClicked()
    signal startOverClicked()

    title: qsTr("Booking")
    lede: qsTr("People use your link to book a time when you are free.")

    function resumeText() {
        const s = root.saved
        if (!s) return ""
        const link = "<span style='font-weight:500'>" + BookingKit.base + s.slug + "</span>"
        const count = (s.calendars ?? []).filter(c => c.checkBusy).length
        const next = [qsTr("your link"), qsTr("your calendars"), qsTr("your hours")][Math.max(0, Math.min(2, (s.step ?? 1) - 1))]
        const calendars = count === 1 ? qsTr("1 calendar") : qsTr("%1 calendars").arg(count)
        return s.step > 1
            ? qsTr("Saved: your link %1 and %2. Next: %3.").arg(link).arg(calendars).arg(next)
            : qsTr("Saved: your link %1. Next: %2.").arg(link).arg(next)
    }

    SettingGroup {
        title: qsTr("Your link")
        SettingCard {
            SettingRow {
                visible: !root.saved
                title: qsTr("Booking is off")
                description: qsTr("Share one link. People pick a free time, and it goes into your calendar.")
                Button {
                    objectName: "bookingSetUp"
                    variant: "primary"
                    text: qsTr("Set up booking")
                    loading: root.busy
                    loadingLabel: qsTr("Set up booking")
                    onClicked: root.startClicked()
                }
            }
            // A setup is saved on this computer.
            SettingRow {
                objectName: "bookingResume"
                visible: !!root.saved
                title: qsTr("Continue where you stopped")
                description: root.resumeText()
                Button {
                    objectName: "bookingStartOver"
                    variant: "ghost"
                    text: qsTr("Start over")
                    onClicked: root.startOverClicked()
                }
                Button {
                    objectName: "bookingContinueSetup"
                    variant: "primary"
                    text: qsTr("Continue setup")
                    onClicked: root.resumeClicked()
                }
            }
        }
    }

    SettingGroup {
        title: qsTr("What the booking service keeps")
        SettingCard {
            Repeater {
                model: [
                    { icon: "cloud-upload", title: qsTr("A copy of your calendar access"), body: qsTr("Only for the calendars you pick, so your link works while this computer is off.") },
                    { icon: "eye", title: qsTr("Busy times, not events"), body: qsTr("Your page never shows your events.") },
                    { icon: "lock", title: qsTr("Encrypted passwords"), body: qsTr("The key is in your link. Without it, the service cannot read them.") },
                    { icon: "trash", title: qsTr("Removed when you turn it off"), body: qsTr("Your link stops working, and the service deletes the copy.") }
                ]
                delegate: SettingRow {
                    id: fact
                    required property var modelData
                    title: modelData.title
                    description: modelData.body
                    leading: Icon {
                        anchors.centerIn: parent
                        name: fact.modelData.icon
                        size: 15
                        color: Theme.fgMuted
                    }
                }
            }
        }
    }
}
