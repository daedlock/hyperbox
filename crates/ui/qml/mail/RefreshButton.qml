import QtQuick
import Hyperbox.Ui

// "Check for new mail", in the title row of a mail list and of the Board. Its icon turns while the
// refresh runs:
//     RefreshButton { refreshing: status.refreshing; onRefreshRequested: … }
IconButton {
    id: root

    property bool refreshing: false
    signal refreshRequested()

    objectName: "refreshMailButton"
    // Disabled until the icon's last turn ends, not only while the sync runs.
    enabled: !busy
    size: "sm"
    icon.name: "refresh"
    text: busy ? qsTr("Syncing…") : qsTr("Check for new mail")
    tooltip: busy ? qsTr("Syncing…") : ""

    property bool turning: false
    readonly property bool busy: refreshing || turning
    readonly property bool motionAllowed: visible && Theme.motionScale > 0
    function startTurn() {
        if (motionAllowed) turning = true
    }
    onRefreshingChanged: if (refreshing) startTurn()
    onMotionAllowedChanged: {
        if (!motionAllowed) turning = false
        else if (refreshing) startTurn()
    }
    onClicked: {
        startTurn()
        refreshRequested()
    }
    contentItem: Item {
        Icon {
            objectName: "refreshMailIcon"
            anchors.centerIn: parent
            name: root.icon.name
            size: root.iconSize
            color: root.foreground
            // A finite turn finishes even if sync ends before the next frame.
            NumberAnimation on rotation {
                running: root.visible && Theme.motionScale > 0 && root.turning
                from: 0
                to: 360
                duration: Theme.duration.spin
                onFinished: {
                    root.turning = false
                    if (root.refreshing) root.startTurn()
                }
            }
        }
    }
}
