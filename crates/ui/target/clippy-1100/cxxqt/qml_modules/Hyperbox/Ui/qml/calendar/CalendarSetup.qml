import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// No calendar to show yet: connect Google Calendar, or say why there is none.
Flickable {
    id: setup

    property bool syncing: false
    property bool online: true
    // Google accounts that are not connected: { key, address, tone }.
    property var connectAccounts: []
    property bool authorizing: false
    signal connectRequested(var account)

    clip: true
    contentWidth: width
    contentHeight: Math.max(height, setupContent.implicitHeight + 48)
    boundsBehavior: Flickable.StopAtBounds
    ColumnLayout {
        id: setupContent
        anchors.centerIn: parent
        width: Math.min(parent.width - 32, 420)
        spacing: Theme.space2
        EmptyState {
            Layout.fillWidth: true
            topPadding: 0; bottomPadding: 12
            icon: "calendar"
            title: setup.syncing ? qsTr("Getting events…")
                 : !setup.online ? qsTr("Calendar is offline")
                 : setup.connectAccounts.length > 0 ? qsTr("Connect Google Calendar")
                 : qsTr("No calendars available")
            body: !setup.online ? qsTr("Open Hyperbox online to connect or refresh your calendars.")
                : setup.connectAccounts.length > 0 ? qsTr("Allow Hyperbox to see your Google calendar.") : ""
        }
        Repeater {
            model: setup.online ? setup.connectAccounts : []
            RowLayout {
                id: row
                required property var modelData
                Layout.fillWidth: true; spacing: Theme.space2
                AccountMark { tone: row.modelData.tone }
                Label { Layout.fillWidth: true; text: row.modelData.address; elide: Text.ElideMiddle }
                Button {
                    objectName: "connectGoogleCalendar"
                    size: "sm"; text: qsTr("Connect")
                    Accessible.name: qsTr("Connect Google Calendar for %1").arg(row.modelData.address)
                    enabled: !setup.authorizing
                    onClicked: setup.connectRequested(row.modelData)
                }
            }
        }
    }
    WheelScroller { flickable: setup; enabled: setup.contentHeight > setup.height }
}
