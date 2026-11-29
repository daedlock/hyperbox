import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// The "Booking" group at the foot of the Calendar panel (artboards BookAppCalendar,
// BookAppCalendarOff): "Copy booking link" and "Bookings" with the upcoming count while booking
// is on; else "Set up booking", which opens Settings › Booking. Bookings live in the Calendar
// app, next to the week; what is set once lives in Settings. The rows are the panel's own
// (SidebarItem).
ColumnLayout {
    id: panel
    objectName: "bookingPanel"
    // The bookings list shows in place of the week.
    property bool current: false
    // On the panel island: the island's fills.
    property bool onIsland: false
    signal setupRequested()
    signal bookingsRequested()
    spacing: 1

    property bool copied: false
    Timer { id: copiedLater; interval: 1500; onTriggered: panel.copied = false }

    // .pn__label: padding 16px 10px 6px, 500 12px/16px fg-subtle.
    Label {
        Layout.topMargin: 16
        Layout.leftMargin: 10
        Layout.bottomMargin: 5
        visible: BookingKit.loaded
        text: qsTr("Booking")
        style: Theme.text.labelSm
        color: Theme.fgSubtle
        Accessible.role: Accessible.Heading
    }
    SidebarItem {
        objectName: "bookingCopyLinkRow"
        Layout.fillWidth: true
        visible: BookingKit.turnedOn
        onIsland: panel.onIsland
        icon.name: panel.copied ? "check" : "link"
        text: panel.copied ? qsTr("Link copied") : qsTr("Copy booking link")
        tip: qsTr("Copy %1").arg(BookingKit.link)
        onClicked: {
            BookingKit.copy(BookingKit.url)
            panel.copied = true
            copiedLater.restart()
        }
    }
    SidebarItem {
        objectName: "bookingListRow"
        Layout.fillWidth: true
        visible: BookingKit.turnedOn
        onIsland: panel.onIsland
        icon.name: "people"
        text: qsTr("Bookings")
        current: panel.current
        count: BookingKit.upcomingCount
        onClicked: panel.bookingsRequested()
    }
    SidebarItem {
        objectName: "bookingSetupRow"
        Layout.fillWidth: true
        visible: BookingKit.loaded && !BookingKit.turnedOn
        onIsland: panel.onIsland
        icon.name: "link"
        text: qsTr("Set up booking")
        trailingIcon: "chevron-right"
        onClicked: panel.setupRequested()
    }
}
