import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// "Your link is ready" (artboards BookAppDone, BookAppDoneReply): the link with Copy, three next
// steps, and the page as people now see it. From a reply, the way out is "Back to your reply".
FocusScope {
    id: root
    objectName: "bookingDone"
    // The reply that started the setup: the name of its recipient, "" for none.
    property string reply: ""
    signal done()
    signal backToReply()
    signal sendInMessage(string link)
    signal newEventType()
    signal offerTimes()

    readonly property var first: BookingKit.eventTypes[0] ?? null
    readonly property var schedule: BookingKit.schedule(first?.config.scheduleId) ?? BookingKit.schedules[0] ?? null
    property bool copied: false
    Timer { id: copiedLater; interval: 1500; onTriggered: root.copied = false }
    function copy() {
        BookingKit.copy(BookingKit.url)
        copied = true
        copiedLater.restart()
    }
    Component.onCompleted: Qt.callLater(() => (root.reply ? backButton : doneButton).forceActiveFocus())
    Keys.onEscapePressed: root.reply ? root.backToReply() : root.done()

    // "Dec 24 and Dec 31 are off."
    function offText() {
        const dates = Object.keys(schedule?.overrides ?? {}).filter(d => !(schedule.overrides[d] ?? []).length).sort()
        if (!dates.length) return ""
        const names = dates.map(d => Format.locale.toString(new Date(d + "T12:00:00"), "MMM d"))
        return " " + (names.length > 1 ? qsTr("%1 are off.").arg(names.slice(0, -1).join(", ") + qsTr(" and ") + names[names.length - 1])
            : qsTr("%1 is off.").arg(names[0]))
    }

    Flickable {
        id: flick
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: footer.top }
        contentWidth: width
        contentHeight: page.implicitHeight + page.y + 56
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        WheelScroller { flickable: flick }
        ColumnLayout {
            id: page
            // The Settings page column: centered, at most 880 px, 48 px sides (24 px when narrow).
            readonly property int side: flick.width < 640 ? 24 : 48
            x: Math.max(side, (flick.width - width) / 2)
            y: flick.width < 640 ? 28 : 40
            width: Math.min(880, flick.width - 2 * side)
            spacing: 0
            Label { style: Theme.text.title; font.pixelSize: 24; lineHeight: 32; text: qsTr("Your link is ready"); Accessible.role: Accessible.Heading }
            Stepper { Layout.topMargin: 16; Layout.bottomMargin: 28; labels: [qsTr("Your link"), qsTr("Calendars"), qsTr("Hours")]; current: 3 }
            BookingGrid {
                id: grid
                Layout.fillWidth: true
                transform: rise.shift
                EnterRise { id: rise; target: grid; running: true }
                label: qsTr("Your page")
                labelExtras: [
                    Rectangle { implicitWidth: 6; implicitHeight: 6; radius: 3; color: Theme.success },
                    Label { style: Theme.text.labelSm; lineHeight: 24; color: Theme.success; text: qsTr("On") }
                ]
                form: [
                    BalancedLabel {
                        horizontalAlignment: Text.AlignLeft
                        maximumWidth: 360
                        style: Theme.text.row
                        lineHeight: 20
                        color: Theme.fgMuted
                        text: qsTr("“%1” is on. People can book you %2.").arg(root.first?.title ?? qsTr("30 min meeting"))
                            .arg(BookingKit.weekSum(root.schedule?.weekly ?? [])) + root.offText()
                    },
                    // .bk-linkbox: the link, Open, Copy.
                    Surface {
                        level: Theme.shadow.card
                        color: Theme.surfaceCard
                        Layout.fillWidth: true
                        Layout.topMargin: 24
                        radius: Theme.radiusMd
                        implicitHeight: 44
                        RowLayout {
                            anchors { fill: parent; leftMargin: 14; rightMargin: 6 }
                            spacing: 8
                            Label {
                                Layout.fillWidth: true
                                style: Theme.text.body
                                lineHeight: 20
                                color: Theme.fgMuted
                                textFormat: Text.StyledText
                                elide: Text.ElideRight
                                text: BookingKit.base + "<span style='font-weight:500;color:" + Theme.fg + "'>" + BookingKit.slug + "</span>"
                            }
                            IconButton { size: "sm"; icon.name: "external"; text: qsTr("Open your page in the browser"); onClicked: Qt.openUrlExternally(BookingKit.url) }
                            Button {
                                objectName: "bookingDoneCopy"
                                Layout.minimumWidth: 108
                                variant: root.reply ? "secondary" : "primary"
                                icon.name: root.copied ? "check" : "copy"
                                text: root.copied ? qsTr("Copied") : qsTr("Copy link")
                                onClicked: root.copy()
                            }
                        }
                    },
                    Label { Layout.topMargin: 32; Layout.bottomMargin: 6; style: Theme.text.labelSm; color: Theme.fgSubtle; text: qsTr("Next") },
                    Repeater {
                        model: [
                            { icon: "mail", title: qsTr("Send your link in a message"), body: qsTr("Opens a new message with the link in it."), act: () => root.sendInMessage(BookingKit.url) },
                            { icon: "plus", title: qsTr("Add another event type"), body: qsTr("For example, a 15 min intro call with its own link."), act: () => root.newEventType() },
                            { icon: "calendar", title: qsTr("Offer times in a reply"), body: qsTr("In any reply, click More, then Share times."), act: () => root.offerTimes() }
                        ]
                        delegate: NextRow {}
                    }
                ]
                drawing: [BookingPageCard {
                    Layout.fillWidth: true
                    slug: BookingKit.slug
                    name: BookingKit.host?.name ?? ""
                    welcome: BookingKit.host?.welcome || qsTr("Pick a time that works for you.")
                    types: BookingKit.eventTypes.filter(t => t.active && !t.secret).map(t => ({ title: t.title, meta: BookingKit.typeMeta(t), color: t.config.color }))
                }]
            }
        }
    }

    // .bk-next__row: an icon in a 32 px square, the title and its line, a chevron.
    component NextRow: ListRow {
        id: nextRow
        required property var modelData
        objectName: "bookingDoneNext"
        Layout.fillWidth: true
        Layout.leftMargin: -10
        onCard: false
        radius: Theme.radiusMd
        minimumHeight: 56
        leftPadding: 10
        rightPadding: 10
        titleStyle: Theme.text.label
        titleLineHeight: 18
        text: modelData.title
        meta: modelData.body
        onClicked: modelData.act()
        leading: [Rectangle {
            width: 32; height: 32; radius: Theme.radiusMd
            color: Theme.surfaceSelected
            Icon { anchors.centerIn: parent; name: nextRow.modelData.icon; size: 16; color: Theme.fgMuted }
        }]
    }

    ActionFooter {
        id: footer
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        note: root.reply ? qsTr("Your reply to %1 is still open.").arg(root.reply) : qsTr("Done opens your booking settings.")
        Button {
            id: doneButton
            objectName: "bookingDoneButton"
            visible: !root.reply
            text: qsTr("Done")
            onClicked: root.done()
        }
        Button {
            id: backButton
            objectName: "bookingBackToReply"
            visible: !!root.reply
            variant: "primary"
            text: qsTr("Back to your reply")
            onClicked: root.backToReply()
        }
    }
}
