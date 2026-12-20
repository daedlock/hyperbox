import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// One booking beside the bookings list (artboard BookAppBookings): the person, the facts, the
// answers, the actions (with the same panels as the event card), the host's note and what
// happened to it.
ColumnLayout {
    id: root
    objectName: "bookingDetail"
    property var booking: null
    // An action to start with ("cancel", "reschedule", "ask").
    property string startAction: ""
    property string mode: "view"
    signal message(string text, string icon)
    spacing: 0
    visible: !!booking
    // Each new copy from the service gives the same booking a new object: only another booking
    // closes the panel and shows its note (a refresh closed Reschedule and replaced a note being
    // typed).
    readonly property string bookingId: booking?.id ?? ""
    onBookingIdChanged: { mode = ({ cancel: "cancel", reschedule: "move", ask: "ask" })[startAction] ?? "view"; note.text = booking?.hostNote ?? "" }

    readonly property var eventType: BookingKit.eventType(booking?.eventTypeId)
    readonly property string first: String(booking?.name ?? "").split(" ")[0]
    readonly property bool pending: booking?.status === "pending"
    readonly property bool ahead: !!booking && Date.parse(booking.end) > BookingKit.today.getTime() && booking.status !== "canceled" && booking.status !== "declined"
    function theirTime() {
        const zone = booking?.timezone ?? ""
        if (!zone) return ""
        const time = Booking.zoneClock(Date.parse(booking.start), zone, BookingKit.hour12)
        return time ? qsTr("%1 in %2").arg(time).arg(zone.split("/").pop().replace(/_/g, " ")) : ""
    }
    function when(iso) {
        return Format.locale.toString(new Date(iso), "ddd, MMM d") + qsTr(" at ") + BookingKit.time(iso)
    }

    RowLayout {
        spacing: 14
        Avatar { name: root.booking?.name ?? ""; size: 40 }
        ColumnLayout {
            spacing: 0
            Label { style: Theme.text.title; text: root.booking?.name ?? "" }
            Label { style: Theme.text.row; color: Theme.fgMuted; text: root.booking?.email ?? "" }
        }
    }
    BalancedLabel {
        visible: root.pending
        Layout.topMargin: 12
        horizontalAlignment: Text.AlignLeft
        maximumWidth: 560
        style: Theme.text.row
        lineHeight: Theme.px(20)
        color: Theme.fgMuted
        text: qsTr("%1 asks for your OK before a booking is final. %2 gets an email when you accept or decline.").arg(root.booking?.eventType?.title ?? "").arg(root.first)
    }
    // .bkl__facts: 120 px names, gap 10px 16px.
    GridLayout {
        Layout.fillWidth: true
        Layout.topMargin: 24
        columns: 2
        columnSpacing: 16
        rowSpacing: 10
        Repeater {
            model: [
                [qsTr("When"), root.booking ? BookingKit.when(root.booking.start, root.booking.end) : ""],
                [qsTr("Their time"), root.theirTime()],
                [qsTr("Event type"), [root.booking?.eventType?.title ?? "", BookingKit.lengths([Math.round((Date.parse(root.booking?.end) - Date.parse(root.booking?.start)) / 60000)])].filter(s => s).join(" · ")],
                [qsTr("Place"), root.booking?.location?.label ?? ""],
                [qsTr("Guests"), (root.booking?.guests ?? []).join(", ")]
            ].filter(f => f[1])
            delegate: RowLayout {
                required property var modelData
                Layout.columnSpan: 2
                Layout.fillWidth: true
                spacing: 16
                Label { Layout.preferredWidth: 120; style: Theme.text.row; lineHeight: Theme.px(20); color: Theme.fgSubtle; text: parent.modelData[0] }
                Label { Layout.fillWidth: true; style: Theme.text.row; lineHeight: Theme.px(20); font.features: { "tnum": 1 }; wrapMode: Text.WordWrap; text: parent.modelData[1] }
            }
        }
    }
    ColumnLayout {
        visible: Object.keys(root.booking?.answers ?? {}).length > 0
        Layout.fillWidth: true
        Layout.topMargin: 28
        spacing: 6
        Label { style: Theme.text.labelSm; color: Theme.fgSubtle; text: qsTr("Answers") }
        Repeater {
            model: Object.keys(root.booking?.answers ?? {})
            delegate: ColumnLayout {
                id: answer
                required property string modelData
                Layout.fillWidth: true
                spacing: 2
                Label { style: Theme.text.caption; color: Theme.fgMuted; text: root.eventType?.config.questions.find(q => q.id === answer.modelData)?.label ?? qsTr("Answer") }
                Label {
                    Layout.fillWidth: true
                    style: Theme.text.row
                    lineHeight: Theme.px(20)
                    wrapMode: Text.WordWrap
                    readonly property var value: root.booking.answers[answer.modelData]
                    text: Array.isArray(value) ? value.join(", ") : value
                }
            }
        }
    }
    // .bkl__acts
    RowLayout {
        visible: root.mode === "view" && root.ahead
        Layout.topMargin: 24
        spacing: 8
        Button { visible: root.pending; size: "sm"; variant: "primary"; icon.name: "check"; text: qsTr("Accept"); onClicked: decide.run("act", { id: root.booking.id, action: "approve", value: "" }) }
        Button { visible: root.pending; size: "sm"; text: qsTr("Decline"); onClicked: decide.run("act", { id: root.booking.id, action: "decline", value: "" }) }
        Button { objectName: "bookingDetailReschedule"; visible: !root.pending; size: "sm"; text: qsTr("Reschedule"); onClicked: root.mode = "move" }
        Button { objectName: "bookingDetailAsk"; visible: !root.pending; size: "sm"; text: qsTr("Ask to reschedule"); onClicked: root.mode = "ask" }
        Button { objectName: "bookingDetailCancel"; visible: !root.pending; size: "sm"; variant: "danger"; text: qsTr("Cancel booking"); onClicked: root.mode = "cancel" }
    }
    BookingCall {
        id: decide
        onDone: booking => root.message(booking.status === "confirmed" ? qsTr("Booking accepted. %1 gets an email").arg(root.first) : qsTr("Booking declined. %1 gets an email").arg(root.first), "check")
        onFailed: text => root.message(text, "alert")
    }
    Loader {
        Layout.fillWidth: true
        Layout.maximumWidth: 360
        Layout.topMargin: 24
        active: root.mode !== "view" && !!root.booking
        visible: active
        sourceComponent: BookingActionPanel {
            booking: root.booking
            mode: root.mode
            onClosed: root.mode = "view"
            onFinished: text => { root.mode = "view"; root.message(text, "check") }
            onFailed: text => root.message(text, "alert")
        }
    }
    // .bkl__sec: the note's label is a section head, as Answers and History.
    ColumnLayout {
        Layout.fillWidth: true
        Layout.topMargin: 28
        spacing: 6
        Label { style: Theme.text.labelSm; color: Theme.fgSubtle; text: note.label }
        BookingTextArea {
            id: note
            objectName: "bookingDetailNote"
            Layout.fillWidth: true
            label: qsTr("Your note")
            hideLabel: true
            placeholderText: qsTr("Only you see it.")
            minLines: 2
            onTextChanged: if (root.booking && text !== (root.booking.hostNote ?? "")) noteLater.restart()
        }
    }
    Timer { id: noteLater; interval: 600; onTriggered: noteCall.run("act", { id: root.booking.id, action: "note", value: note.text }) }
    BookingCall { id: noteCall; onFailed: text => root.message(text, "alert") }
    ColumnLayout {
        Layout.fillWidth: true
        Layout.topMargin: 28
        spacing: 8
        Label { style: Theme.text.labelSm; color: Theme.fgSubtle; text: qsTr("History") }
        Repeater {
            model: root.booking ? [
                (root.pending ? qsTr("Asked on %1") : qsTr("Booked on %1")).arg(root.when(root.booking.createdAt)),
                root.booking.rescheduledFrom ? qsTr("Moved by %1 from %2").arg(root.first).arg(Format.locale.toString(new Date(root.booking.rescheduledFrom), "ddd, MMM d")) : "",
                root.booking.status === "canceled" ? (root.booking.canceledBy === "host" ? qsTr("Canceled by you") : qsTr("Canceled by %1").arg(root.first))
                    + (root.booking.cancelReason ? ": " + root.booking.cancelReason : "") : "",
                root.booking.noShow ? qsTr("Marked as no-show") : ""
            ].filter(s => s) : []
            delegate: Label {
                required property string modelData
                style: Theme.text.caption
                color: Theme.fgMuted
                text: modelData
            }
        }
    }
}
