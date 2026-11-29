import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Settings › Booking while booking is off (artboards BookAppOff, BookAppResume): what booking
// does in three drawings, one action ("Set up booking", or "Continue setup" when a setup is saved
// on this computer), and what the booking service keeps.
ColumnLayout {
    id: root
    objectName: "bookingOff"
    // A setup is saved on this computer: { slug, calendars, step } (the snapshot's `setup`).
    property var saved: null
    property bool busy: false
    signal startClicked()
    signal resumeClicked()
    signal startOverClicked()
    spacing: 0


    // .bk-h1, .bk-lede
    Label {
        style: Theme.text.title
        text: qsTr("Booking")
        Accessible.role: Accessible.Heading
    }
    BalancedLabel {
        Layout.topMargin: 4
        horizontalAlignment: Text.AlignLeft
        maximumWidth: 460
        style: Theme.text.body
        color: Theme.fgMuted
        text: qsTr("Share one link. People pick a time when you are free, and the meeting goes into your calendar.")
    }

    // .bk-how: three columns, 16 px apart, 32 px under the lede.
    RowLayout {
        Layout.fillWidth: true
        Layout.topMargin: 32
        spacing: 16
        Repeater {
            model: [
                { n: 1, title: qsTr("Share your link"), body: qsTr("Send it in a message, or put it in your signature.") },
                { n: 2, title: qsTr("They pick a free time"), body: qsTr("They see only the times when all your calendars are free. Never your events.") },
                { n: 3, title: qsTr("It goes into both calendars"), body: qsTr("With a Meet link. Your calendar sends the invitation.") }
            ]
            delegate: ColumnLayout {
                id: how
                required property var modelData
                required property int index
                Layout.fillWidth: true
                Layout.preferredWidth: 1
                Layout.alignment: Qt.AlignTop
                spacing: 14
                // .bk-how__fig: 168 px, a card; the drawing in the middle.
                Surface {
                    level: Theme.shadow.card
                    radius: Theme.radiusLg
                    color: Theme.surfaceCard
                    Layout.fillWidth: true
                    Layout.preferredHeight: 168
                    Accessible.ignored: true
                    Loader {
                        anchors.centerIn: parent
                        sourceComponent: [shareDrawing, pickDrawing, bothDrawing][how.index]
                    }
                }
                RowLayout {
                    Layout.fillWidth: true
                    Layout.leftMargin: 2
                    Layout.rightMargin: 2
                    spacing: 10
                    Rectangle {
                        Layout.alignment: Qt.AlignTop
                        implicitWidth: 20; implicitHeight: 20; radius: 10
                        color: Theme.surfaceSelected
                        Label { anchors.centerIn: parent; style: Theme.text.initials; lineHeight: 20; color: Theme.fgMuted; text: how.modelData.n }
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Label { style: Theme.text.label; lineHeight: 20; font.pixelSize: 14; text: how.modelData.title }
                        BalancedLabel {
                            horizontalAlignment: Text.AlignLeft
                            maximumWidth: 240
                            style: Theme.text.row
                            lineHeight: 20
                            color: Theme.fgMuted
                            text: how.modelData.body
                        }
                    }
                }
            }
        }
    }

    // .bk-cta: the action and how long it takes.
    RowLayout {
        visible: !root.saved
        Layout.topMargin: 28
        spacing: 16
        Button {
            objectName: "bookingSetUp"
            variant: "primary"
            size: "lg"
            text: qsTr("Set up booking")
            loading: root.busy
            loadingLabel: qsTr("Set up booking")
            onClicked: root.startClicked()
        }
        Label {
            style: Theme.text.row
            lineHeight: 20
            color: Theme.fgMuted
            text: qsTr("About a minute. Hyperbox fills in your name, calendars and hours.")
        }
    }
    // .bk-resume: a setup is saved on this computer.
    Surface {
        level: Theme.shadow.card
        radius: Theme.radiusLg
        color: Theme.surfaceCard
        visible: !!root.saved
        objectName: "bookingResume"
        Layout.fillWidth: true
        Layout.maximumWidth: 880
        Layout.topMargin: 28
        implicitHeight: resumeRow.implicitHeight + 28
        RowLayout {
            id: resumeRow
            anchors { fill: parent; leftMargin: 16; rightMargin: 14; topMargin: 14; bottomMargin: 14 }
            spacing: 16
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                Label { style: Theme.text.label; lineHeight: 20; text: qsTr("Continue where you stopped") }
                Label {
                    Layout.fillWidth: true
                    style: Theme.text.caption
                    color: Theme.fgMuted
                    textFormat: Text.StyledText
                    wrapMode: Text.WordWrap
                    text: root.resumeText()
                }
            }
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

    // .bk-keep: 48 px under, a line, 24 px, the title and four facts in two columns.
    Separator { Layout.fillWidth: true; Layout.maximumWidth: 880; Layout.topMargin: 48 }
    Label {
        Layout.topMargin: 24
        style: Theme.text.heading
        text: qsTr("What the booking service keeps")
        Accessible.role: Accessible.Heading
    }
    GridLayout {
        Layout.fillWidth: true
        Layout.maximumWidth: 880
        Layout.topMargin: 16
        columns: 2
        // .bk-keep__list: two equal columns.
        uniformCellWidths: true
        columnSpacing: 40
        rowSpacing: 20
        Repeater {
            model: [
                { icon: "cloud-upload", title: qsTr("A copy of your calendar access"), body: qsTr("Only for the calendars you pick, so your link works while this computer is off.") },
                { icon: "eye", title: qsTr("Busy times, not events"), body: qsTr("Your page never shows your events. The service reads your calendars only to find when you are busy.") },
                { icon: "lock", title: qsTr("Passwords, encrypted"), body: root.passwordsText() },
                { icon: "trash", title: qsTr("Deleted when you turn it off"), body: qsTr("Your link stops working, and the copy is deleted. Bookings stay in your calendar.") }
            ]
            delegate: RowLayout {
                id: fact
                required property var modelData
                Layout.fillWidth: true
                Layout.preferredWidth: 1
                Layout.alignment: Qt.AlignTop
                spacing: 12
                Rectangle {
                    Layout.alignment: Qt.AlignTop
                    implicitWidth: 32; implicitHeight: 32; radius: Theme.radiusMd
                    color: Theme.surfaceSelected
                    Icon { anchors.centerIn: parent; name: fact.modelData.icon; size: 16; color: Theme.fgMuted }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2
                    Label { style: Theme.text.label; lineHeight: 20; text: fact.modelData.title }
                    BalancedLabel {
                        horizontalAlignment: Text.AlignLeft
                        maximumWidth: 360
                        style: Theme.text.caption
                        color: Theme.fgMuted
                        text: fact.modelData.body
                    }
                }
            }
        }
    }
    // The password fact names the accounts whose calendars sign in with a password.
    function passwordsText() {
        const caldav = BookingKit.accounts.filter(a => a.kind === "caldav").map(a => a.name)
        const google = qsTr("Google calendars use an access that cannot open mail.")
        if (!caldav.length) return google
        const names = caldav.length === 1 ? caldav[0] : caldav.slice(0, -1).join(", ") + qsTr(" and ") + caldav[caldav.length - 1]
        return google + " " + qsTr("%1 use your account password, which also opens mail. The service encrypts it and uses it only for calendars.").arg(names)
    }

    // The drawings (real type at 12 px, tokens only).
    Component {
        id: shareDrawing
        // .v1: a message to Lena with the link in it.
        Rectangle {
            implicitWidth: 236
            implicitHeight: v1.implicitHeight + 28
            radius: Theme.radiusMd
            color: BookingKit.well
            ColumnLayout {
                id: v1
                anchors { fill: parent; leftMargin: 16; rightMargin: 16; topMargin: 14; bottomMargin: 14 }
                spacing: 9
                Label {
                    style: Theme.text.caption
                    color: Theme.fgSubtle
                    textFormat: Text.StyledText
                    text: qsTr("To %1").arg("<span style='font-weight:500;color:" + Theme.fgMuted + "'>Lena Fischer</span>")
                }
                Rectangle { Layout.fillWidth: true; Layout.rightMargin: 16; implicitHeight: 6; radius: 3; color: Theme.lineStrong }
                Rectangle { Layout.preferredWidth: 134; implicitHeight: 6; radius: 3; color: Theme.lineStrong }
                Rectangle {
                    Layout.topMargin: 2
                    implicitWidth: linkRow.implicitWidth + 16
                    implicitHeight: 24
                    radius: Theme.radiusSm
                    color: Theme.accentSoft
                    RowLayout {
                        id: linkRow
                        anchors.centerIn: parent
                        spacing: 6
                        Icon { name: "link"; size: 12; color: Theme.accentOnSoft }
                        Label { style: Theme.text.labelSm; color: Theme.accentOnSoft; text: BookingKit.base + (BookingKit.slug || "hossam") }
                    }
                }
            }
        }
    }
    Component {
        id: pickDrawing
        // .v2: a month of free days (filled circles), the day's times, one picked.
        RowLayout {
            spacing: 20
            Grid {
                columns: 5
                spacing: 7
                Repeater {
                    // 0 none, 1 free, 2 picked: the prototype's month.
                    model: [0, 1, 1, 0, 1, 1, 0, 1, 2, 1, 1, 1, 0, 1, 1, 0, 1, 1, 1, 0]
                    delegate: Rectangle {
                        required property int modelData
                        width: 16; height: 16; radius: 8
                        color: modelData === 2 ? Theme.primary : modelData === 1 ? Theme.islandCardPressed : "transparent"
                        border.width: modelData === 2 ? 0 : 1
                        border.color: modelData === 1 ? Theme.controlOff : Theme.lineStrong
                    }
                }
            }
            ColumnLayout {
                spacing: 6
                Label { Layout.bottomMargin: 2; style: Theme.text.labelSm; color: Theme.fgMuted; text: qsTr("Thu, Nov 19") }
                Repeater {
                    model: [600, 690, 840]
                    delegate: Rectangle {
                        required property int modelData
                        required property int index
                        implicitWidth: 104; implicitHeight: 26; radius: Theme.radiusSm
                        color: index === 1 ? Theme.primary : "transparent"
                        border.width: index === 1 ? 0 : 1
                        border.color: Theme.lineStrong
                        Label {
                            anchors.centerIn: parent
                            style: Theme.text.labelSm
                            lineHeight: 26
                            color: parent.index === 1 ? Theme.fgOnPrimary : Theme.fg
                            text: BookingKit.clock(parent.modelData)
                        }
                    }
                }
            }
        }
    }
    Component {
        id: bothDrawing
        // .v3: the same meeting in your calendar and Lena's, with a Meet link.
        RowLayout {
            spacing: 14
            Repeater {
                model: [
                    { who: qsTr("Your calendar"), title: "Lena Fischer", fill: Theme.cal1Fill, bar: Theme.cal1Bar, ink: Theme.cal1Ink },
                    { who: qsTr("Lena’s calendar"), title: BookingKit.host?.name ?? "Hossam Saraya", fill: Theme.cal4Fill, bar: Theme.cal4Bar, ink: Theme.cal4Ink }
                ]
                delegate: ColumnLayout {
                    id: lane
                    required property var modelData
                    spacing: 6
                    Label { style: Theme.text.labelSm; color: Theme.fgMuted; text: lane.modelData.who }
                    Rectangle {
                        implicitWidth: 112; implicitHeight: 104; radius: Theme.radiusSm
                        color: BookingKit.well
                        clip: true
                        // Hour lines every 26 px.
                        Repeater {
                            model: 3
                            delegate: Rectangle { required property int index; y: 25 + index * 26; width: parent.width; height: 1; color: BookingKit.wellLine }
                        }
                        Rectangle {
                            x: 4; y: 30; width: parent.width - 8; height: 46; radius: 5
                            color: lane.modelData.fill
                            clip: true
                            Rectangle { width: 3; height: parent.height; color: lane.modelData.bar }
                            ColumnLayout {
                                anchors { fill: parent; leftMargin: 9; rightMargin: 7; topMargin: 5 }
                                spacing: 1
                                Label { Layout.fillWidth: true; style: Theme.text.labelSm; color: lane.modelData.ink; elide: Text.ElideRight; text: lane.modelData.title }
                                RowLayout {
                                    spacing: 4
                                    opacity: 0.9
                                    Icon { name: "video"; size: 12; color: lane.modelData.ink }
                                    Label { style: Theme.text.caption; color: lane.modelData.ink; text: qsTr("Meet") }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
