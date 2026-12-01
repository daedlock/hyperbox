import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// One Outbox Message in the reader (compose.md C14, C15; artboards Outbox, SendFailed): its
// subject and account, a banner when it needs you, and the message as it will go. The toolbar has
// "Edit draft" and "Delete draft"; a Message that is sending can do neither.
ReaderPane {
    id: root

    // A Composer.outboxJson row: { id, account, subject, to, sendAt, state, reason }.
    property var message: null
    // { name, tone, address } of its account.
    property var account: null
    // Its account needs sign-in: it waits (C14).
    property bool waiting: false

    signal editClicked()
    signal deleteClicked()
    signal retryClicked()
    signal signInClicked()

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
    Connections {
        target: Composer
        function onOutboxRead(id, json) {
            if (id === root.messageId) root.body = json ? JSON.parse(json) : null
        }
    }

    toolbar.actions: RowLayout {
        spacing: 4
        Button {
            enabled: !root.busy
            variant: "ghost"
            size: "sm"
            icon.name: "pencil"
            text: qsTr("Edit draft")
            onClicked: root.editClicked()
        }
        IconButton {
            enabled: !root.busy
            size: "sm"
            icon.name: "trash"
            text: qsTr("Delete draft")
            kbd: "#"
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
        folders: [qsTr("Outbox")]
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
        email: root.body?.to.length ? qsTr("to %1").arg(root.body.to.join(", ")) : ""
        time: root.message ? Format.mailTime(root.message.sendAt) : ""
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
