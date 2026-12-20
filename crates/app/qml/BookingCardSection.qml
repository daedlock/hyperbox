import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// The booking section of the event popover (artboards BookAppCard, BookAppCardMove,
// BookAppCardAsk, BookAppCardCancel, BookAppCardPast): how it was booked, the place with Join,
// the person and their answers; then Reschedule (a new time picked in the card), Ask to
// reschedule and Cancel booking. After the meeting: "Did … join?" with "Mark as no-show", and
// the host's note. It spans the card's width (the card's 22 px sides are its own padding).
ColumnLayout {
    id: root
    required property var booking
    // The meeting link of the event, else the booking's place.
    property string joinUrl: ""
    // "view", "move", "ask" or "cancel".
    property string mode: "view"
    signal join(string url)
    signal finished(string text)
    signal failed(string text)
    spacing: 0

    readonly property var eventType: BookingKit.eventType(booking?.eventTypeId)
    readonly property string first: String(booking?.name ?? "").split(" ")[0]
    readonly property bool past: Date.parse(booking?.end) <= BookingKit.today.getTime()
    readonly property bool pending: booking?.status === "pending"
    readonly property string place: booking?.location?.label ?? ""
    readonly property bool video: ["meet", "jitsi"].includes(booking?.location?.kind)
    readonly property string meeting: joinUrl || (/^https:\/\//.test(booking?.place ?? "") ? booking.place : "")
    // "2 days ago", "just now".
    function ago(iso) {
        const ms = BookingKit.today.getTime() - Date.parse(iso)
        if (!(ms >= 0)) return ""
        const minutes = Math.floor(ms / 60000), hours = Math.floor(minutes / 60), days = Math.floor(hours / 24)
        return days > 0 ? BookingKit.count(days, qsTr("1 day ago"), qsTr("%1 days ago")) : hours > 0 ? BookingKit.count(hours, qsTr("1 hour ago"), qsTr("%1 hours ago"))
            : minutes > 2 ? qsTr("%1 minutes ago").arg(minutes) : qsTr("just now")
    }
    // "2:00 PM in London": the time where the invitee is.
    function theirTime() {
        const zone = booking?.timezone ?? ""
        if (!zone || zone === Booking.zone) return ""
        const time = Booking.zoneClock(Date.parse(booking.start), zone, BookingKit.hour12).replace(" ", "\u00a0")
        return time ? qsTr("%1 in %2").arg(time).arg(zone.split("/").pop().replace(/_/g, " ")) : ""
    }

    // "Booked from your link · Intro call · 2 days ago"
    RowLayout {
        Layout.fillWidth: true
        Layout.topMargin: 6
        spacing: 6
        Icon { name: "link"; size: 12; color: Theme.fgSubtle }
        Label {
            objectName: "bookingVia"
            Layout.fillWidth: true
            style: Theme.text.caption
            color: Theme.fgMuted
            elide: Text.ElideRight
            text: [root.pending ? qsTr("Asked from your link") : qsTr("Booked from your link"), root.booking?.eventType?.title ?? "",
                   root.past ? "" : root.ago(root.booking?.createdAt)].filter(s => s).join(" · ")
        }
    }
    // .event-details__venue: the place, and Join while it is ahead.
    RowLayout {
        visible: root.place !== ""
        Layout.fillWidth: true
        Layout.topMargin: 16
        Layout.bottomMargin: 12
        spacing: 8
        RowLayout {
            Layout.fillWidth: true
            spacing: 7
            Icon { visible: root.video; name: "video"; size: 16; color: Theme.fgMuted }
            Icon { visible: !root.video; name: "map-pin"; size: 16; color: Theme.fgMuted }
            Label { Layout.fillWidth: true; style: Theme.text.row; elide: Text.ElideRight; text: root.place }
        }
        Button {
            objectName: "bookingJoin"
            visible: !root.past && root.video && root.meeting !== ""
            size: "sm"
            variant: root.mode === "view" ? "primary" : "secondary"
            icon.name: "external"
            text: qsTr("Join %1").arg(root.place)
            onClicked: root.join(root.meeting)
        }
    }
    // .bc__who: a line, the person, their answers.
    Separator { Layout.fillWidth: true; Layout.topMargin: root.place !== "" ? 0 : 12 }
    RowLayout {
        Layout.fillWidth: true
        Layout.topMargin: 12
        spacing: 10
        Avatar { name: root.booking?.name ?? ""; size: 28 }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0
            Label { style: Theme.text.label; lineHeight: Theme.px(18); text: root.booking?.name ?? "" }
            Label {
                Layout.fillWidth: true
                style: Theme.text.caption
                color: Theme.fgMuted
                elide: Text.ElideRight
                text: [root.booking?.email ?? "", root.theirTime()].filter(s => s).join(" · ")
            }
        }
    }
    Repeater {
        model: Object.keys(root.booking?.answers ?? {})
        delegate: ColumnLayout {
            id: answer
            required property string modelData
            readonly property var value: root.booking.answers[modelData]
            Layout.fillWidth: true
            Layout.topMargin: 12
            spacing: 2
            Label {
                Layout.fillWidth: true
                style: Theme.text.caption
                color: Theme.fgMuted
                wrapMode: Text.WordWrap
                text: root.eventType?.config.questions.find(q => q.id === answer.modelData)?.label ?? qsTr("Answer")
            }
            BalancedLabel {
                horizontalAlignment: Text.AlignLeft
                maximumWidth: 290
                style: Theme.text.row
                lineHeight: Theme.px(20)
                text: Array.isArray(answer.value) ? answer.value.join(", ") : answer.value
            }
        }
    }
    // After the meeting: the host's note (only the host sees it).
    BookingTextArea {
        id: note
        objectName: "bookingNote"
        visible: root.past
        Layout.fillWidth: true
        Layout.topMargin: 12
        label: qsTr("Your note")
        placeholderText: qsTr("Only you see it.")
        minLines: 2
        maxLines: 5
        text: root.booking?.hostNote ?? ""
        onTextChanged: if (text !== (root.booking?.hostNote ?? "")) noteLater.restart()
    }
    Timer { id: noteLater; interval: 600; onTriggered: noteCall.run("act", { id: root.booking.id, action: "note", value: note.text }) }
    BookingCall { id: noteCall; onFailed: text => root.failed(text) }
    BookingCall {
        id: noShow
        onFailed: text => root.failed(text)
    }

    // .bc__acts: a line across the card, the actions.
    Item {
        visible: root.mode === "view" && (root.past ? root.booking?.status === "confirmed" : root.booking?.status !== "canceled")
        Layout.fillWidth: true
        Layout.topMargin: 18
        Layout.leftMargin: -22
        Layout.rightMargin: -22
        implicitHeight: actions.implicitHeight + 24
        Separator { anchors { left: parent.left; right: parent.right; top: parent.top } }
        RowLayout {
            id: actions
            anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; leftMargin: 22; rightMargin: 22 }
            spacing: 6
            Label {
                visible: root.past
                Layout.fillWidth: true
                style: Theme.text.row
                color: Theme.fgMuted
                text: qsTr("Did %1 join?").arg(root.first)
            }
            Button {
                objectName: "bookingNoShow"
                visible: root.past
                size: "sm"
                icon.name: root.booking?.noShow ? "check" : ""
                text: root.booking?.noShow ? qsTr("Marked as no-show") : qsTr("Mark as no-show")
                onClicked: noShow.run("act", { id: root.booking.id, action: "noShow", value: root.booking.noShow ? "false" : "true" })
            }
            Button {
                objectName: "bookingAccept"
                visible: !root.past && root.pending
                size: "sm"; variant: "primary"; icon.name: "check"
                text: qsTr("Accept")
                onClicked: decide.run("act", { id: root.booking.id, action: "approve", value: "" })
            }
            Button {
                objectName: "bookingDecline"
                visible: !root.past && root.pending
                size: "sm"
                text: qsTr("Decline")
                onClicked: decide.run("act", { id: root.booking.id, action: "decline", value: "" })
            }
            Button { objectName: "bookingReschedule"; visible: !root.past && !root.pending; size: "sm"; text: qsTr("Reschedule"); onClicked: root.mode = "move" }
            Button { objectName: "bookingAskReschedule"; visible: !root.past && !root.pending; size: "sm"; text: qsTr("Ask to reschedule"); onClicked: root.mode = "ask" }
            Button { objectName: "bookingCancel"; visible: !root.past; size: "sm"; variant: "danger"; text: qsTr("Cancel booking"); onClicked: root.mode = "cancel" }
            Item { visible: !root.past; Layout.fillWidth: true }
        }
    }
    BookingCall {
        id: decide
        onDone: booking => root.finished(booking.status === "confirmed" ? qsTr("Booking accepted. %1 gets an email.").arg(root.first) : qsTr("Booking declined. %1 gets an email.").arg(root.first))
        onFailed: text => root.failed(text)
    }
    // .bc__panel: a line across the card, the action's own panel.
    Item {
        visible: root.mode !== "view"
        Layout.fillWidth: true
        Layout.topMargin: 18
        Layout.leftMargin: -22
        Layout.rightMargin: -22
        implicitHeight: panelLoader.implicitHeight + 30
        Separator { anchors { left: parent.left; right: parent.right; top: parent.top } }
        Loader {
            id: panelLoader
            anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 22; rightMargin: 22; topMargin: 14 }
            active: root.mode !== "view"
            sourceComponent: BookingActionPanel {
                booking: root.booking
                mode: root.mode
                opacity: 0
                Component.onCompleted: opacity = 1
                Behavior on opacity { NumberAnimation { duration: Math.max(Theme.duration.exit, Theme.duration.base * Theme.motionScale) } }
                onClosed: root.mode = "view"
                onFinished: text => root.finished(text)
                onFailed: text => root.failed(text)
            }
        }
    }
}
