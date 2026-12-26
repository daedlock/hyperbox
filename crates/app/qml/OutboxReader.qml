import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// One Outbox Message in the reader (compose.md C14, C15; artboards Outbox, SendFailed): its
// subject and account, a banner when it needs you, and the message as it will go. The toolbar has
// "Edit draft" and "Delete draft"; a Message that is sending can do neither. A scheduled Message
// (Send later) says when Hyperbox sends it, and has "Send now", "Change time" (a DateTimePicker)
// and "Edit": back to a draft, without its time.
ReaderPane {
    id: root

    // A Composer.outboxJson row: { id, account, subject, to, sendAt, state, reason, scheduled,
    // cancelOnReply }.
    property var message: null
    // { name, tone, address } of its account.
    property var account: null
    // Its account needs sign-in: it waits (C14).
    property bool waiting: false

    signal editClicked()
    signal deleteClicked()
    signal retryClicked()
    signal signInClicked()
    signal sendNowClicked()
    signal rescheduled(date when)

    readonly property bool scheduled: message?.scheduled === true
    // The toolbar's actions are made in the toolbar: the picker opens from this button.
    property Item changeTimeButton: null

    readonly property bool busy: message?.state === "sending"
    // { to, text, files } from Composer.readOutbox.
    property var body: null
    function read() {
        body = null
        if (message) Composer.readOutbox(message.id)
    }
    readonly property real messageId: message?.id ?? -1
    onMessageIdChanged: read()
    AttachmentFiles { id: fileTypes }
    // Change time: made on first use, as a popup makes its content when it is made.
    readonly property var picker: pickerLoader.item
    Loader {
        id: pickerLoader
        active: false
        sourceComponent: DateTimePicker {
            objectName: "scheduledPicker"
            anchor: root.changeTimeButton
            onAccepted: when => root.rescheduled(when)
        }
    }
    Connections {
        target: Composer
        function onOutboxRead(id, json) {
            if (id === root.messageId) root.body = json ? JSON.parse(json) : null
        }
    }

    toolbar.actions: RowLayout {
        spacing: 4
        Button {
            objectName: "scheduledSendNow"
            visible: root.scheduled
            variant: "ghost"
            size: "sm"
            icon.name: "send"
            text: qsTr("Send now")
            onClicked: root.sendNowClicked()
        }
        Button {
            objectName: "scheduledChangeTime"
            Component.onCompleted: root.changeTimeButton = this
            visible: root.scheduled
            variant: "ghost"
            size: "sm"
            icon.name: "clock"
            text: qsTr("Change time")
            onClicked: {
                pickerLoader.active = true
                root.picker.now = new Date()
                root.picker.openAt(new Date(root.message.sendAt * 1000))
            }
        }
        Button {
            enabled: !root.busy
            variant: "ghost"
            size: "sm"
            icon.name: "pencil"
            text: root.scheduled ? qsTr("Edit") : qsTr("Edit draft")
            tooltip: root.scheduled ? qsTr("Back to a draft, without the send time") : ""
            onClicked: root.editClicked()
        }
        IconButton {
            enabled: !root.busy
            size: "sm"
            icon.name: "trash"
            text: qsTr("Delete draft")
            kbd: Keymap.hint("mail.delete")
            onClicked: root.deleteClicked()
        }
    }

    ThreadHeader {
        visible: root.message !== null
        Layout.fillWidth: true
        subject: root.message?.subject || qsTr("No subject")
        tone: root.account?.tone ?? 1
        account: root.account?.name ?? ""
        address: root.account?.address ?? ""
        folders: [root.scheduled ? qsTr("Scheduled") : qsTr("Outbox")]
        onReadingKey: event => root.flickable.readingKey(event)
    }
    // Send later runs in Hyperbox: say when, and what happens if it is closed then.
    Banner {
        objectName: "scheduledBanner"
        visible: root.scheduled
        Layout.fillWidth: true
        icon: "clock"
        text: [qsTr("Hyperbox sends this message %1 when it is open. If Hyperbox is closed then, it sends the message the next time it opens.")
                .arg(root.message ? Format.sendTime(root.message.sendAt, false) : ""),
            // "Cancel if someone replies" (the send menu).
            root.message?.cancelOnReply ? qsTr("Hyperbox cancels it if someone replies first.") : ""
        ].filter(line => line !== "").join("\n")
    }
    // C15: the server refused it for good.
    Banner {
        visible: root.message?.state === "failed"
        Layout.fillWidth: true
        tone: "danger"
        icon: "alert"
        readonly property string reason: (root.message?.reason ?? "").trim().replace(/\.$/, "")
        text: reason !== "" ? qsTr("Could not send: %1. Edit the draft or try again.").arg(reason)
            : qsTr("Hyperbox could not send this message. Edit the draft or try again.")
        secondaryAction: qsTr("Retry")
        action: qsTr("Edit draft")
        primary: true
        onSecondaryActionClicked: root.retryClicked()
        onActionClicked: root.editClicked()
    }
    // C14: the Message only waits, so the banner is a warning.
    Banner {
        visible: root.waiting && root.message?.state !== "failed"
        Layout.fillWidth: true
        tone: "warning"
        icon: "alert"
        text: qsTr("Sign in to %1 to send this message. It sends by itself after you sign in.").arg(root.account?.name ?? "")
        action: qsTr("Sign in")
        primary: true
        onActionClicked: root.signInClicked()
    }
    MessageCard {
        visible: root.body !== null
        Layout.fillWidth: true
        from: qsTr("You")
        // The body has "Name <address>", or the address alone.
        fromAlias: AliasBook.find((root.body?.from ?? "").replace(/^.*<(.*)>$/, "$1"))
        email: root.body?.to.length ? qsTr("to %1").arg(root.body.to.join(", ")) : ""
        time: !root.message ? "" : root.scheduled ? Format.sendTime(root.message.sendAt, true) : Format.mailTime(root.message.sendAt)
        readOnly: true
        // The message's files as the reader shows them (artboard SendFailed).
        attachments: (root.body?.files ?? []).map(f => ({
            name: f.name, size: Format.size(f.size), kind: fileTypes.kind(f.name, ""), runsCode: fileTypes.runsCode(f.name)
        }))
        onCollapseClicked: collapsed = true
        onExpandClicked: collapsed = false
        bodyComponent: Component {
            Label {
                style: Theme.text.body
                wrapMode: Text.WordWrap
                text: root.body?.text ?? ""
            }
        }
    }
}
