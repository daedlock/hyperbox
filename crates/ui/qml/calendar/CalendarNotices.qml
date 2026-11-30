import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The notices above the calendar grid: a draft to restore or resume, an account that cannot sync
// or needs consent, a Meet link that failed, a browser that did not open.
ColumnLayout {
    id: notices

    property bool recoveryNeeded: false
    property bool readFailed: false
    property bool retainedDraft: false
    // Accounts with a notice, and the notice of one: { state, message, serverUntil }.
    property var accounts: []
    property var noticeFor: key => ({})
    property bool meetFailed: false
    property bool browserFailed: false
    signal retryRecovery()
    signal resumeDraft()
    signal cancelConsent()
    signal connectAccount(var account)
    signal retryAccount(string key)
    signal meetDismissed()
    signal browserDismissed()

    spacing: 0
    Loader {
        Layout.fillWidth: true
        active: notices.recoveryNeeded
        visible: active
        sourceComponent: Banner {
            objectName: "calendarRestoreDraftFailure"
            tone: "warning"; text: notices.readFailed ? qsTr("Hyperbox could not restore your event draft.") : qsTr("Hyperbox could not update the saved event draft.")
            action: qsTr("Retry"); onActionClicked: notices.retryRecovery()
        }
    }
    RowLayout {
        visible: notices.retainedDraft
        Layout.fillWidth: true
        Layout.leftMargin: Theme.space3; Layout.rightMargin: Theme.space3
        Label { Layout.fillWidth: true; text: qsTr("Unsaved event draft"); style: Theme.text.control }
        Button { text: qsTr("Resume"); size: "sm"; onClicked: notices.resumeDraft() }
    }
    Repeater {
        model: notices.accounts
        // The banner wraps its text: its row has its height, so the layout settles in one pass.
        Item {
            id: row
            required property var modelData
            Layout.fillWidth: true; Layout.leftMargin: Theme.space3; Layout.rightMargin: Theme.space3
            implicitHeight: banner.implicitHeight
            Banner {
                id: banner
                anchors.fill: parent
                readonly property var modelData: row.modelData
                readonly property var notice: notices.noticeFor(modelData.key)
                readonly property bool waiting: notice.state === "authorizing"
                readonly property bool needsConsent: ["expired", "consentFailed", "wrongAccount"].includes(notice.state)
                icon: waiting ? "calendar" : "alert"
                tone: waiting ? "" : "warning"
                text: modelData.address + " · " + (waiting ? qsTr("Waiting for Google…")
                    : notice.state === "wrongAccount" ? qsTr("You chose %1. On the Google page, choose %2.").arg(notice.message).arg(modelData.address)
                    : notice.message ?? "")
                action: waiting ? qsTr("Cancel") : needsConsent ? qsTr("Connect") : qsTr("Retry")
                enabled: !notice.serverUntil || notice.serverUntil <= Date.now()
                onActionClicked: {
                    if (waiting) notices.cancelConsent()
                    else if (needsConsent) notices.connectAccount(modelData)
                    else notices.retryAccount(modelData.key)
                }
            }
        }
    }
    Loader {
        active: notices.meetFailed
        visible: active
        Layout.fillWidth: true
        Layout.preferredWidth: 0
        sourceComponent: Banner {
            icon: "alert"; tone: "warning"
            text: qsTr("Event saved. Google could not create the Meet link. Open the event to try again.")
            action: qsTr("Dismiss"); onActionClicked: notices.meetDismissed()
        }
    }
    Banner {
        visible: notices.browserFailed
        Layout.fillWidth: true
        tone: "warning"; text: qsTr("Could not open the default browser. Check your browser settings and try again.")
        action: qsTr("Dismiss"); onActionClicked: notices.browserDismissed()
    }
}
