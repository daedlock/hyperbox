import QtQuick
import Hyperbox
import Hyperbox.Ui

// Capture driver for the thread row swipe actions (Hyperbox UI RowSwipe): the Inbox, with row 2
// moved aside by a touchpad swipe through Qt's platform input (WheelInput). The out file's name
// picks the state (a "-suffix" is ignored, for one file per theme):
//   hyperbox-capture file://$PWD/crates/app/tests/capture/RowSwipe.qml /tmp/rs/<state>.png 1280 520 dark
// States: open (Delete and Archive), threshold (fingers down past gesture-commit: Archive fills),
// right (Mark read or unread open), rightthreshold.
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 520

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string state: out.replace(/^.*\//, "").replace(/\.png$/, "").split("-")[0]

    AppShell { id: shell; anchors.fill: parent }

    property real clock: 1000
    function swipe(dx, n, lift) {
        const r = shell.listPane.listView.itemAtIndex(2)
        const p = r.mapToItem(null, r.width / 2, r.height / 2)
        WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, clock)
        for (let k = 0; k < n; k++) {
            clock += 16
            WheelInput.sendAt(p.x, p.y, dx, 0, 12 * dx, 0, Qt.ScrollUpdate, true, 0, clock)
        }
        if (lift) WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, clock)
    }
    Timer {
        interval: 50
        repeat: true
        running: true
        onTriggered: {
            if (shell.listPane.listView.count < 4) return
            stop()
            Theme.motionScale = 0
            const far = Math.ceil(Theme.gesture.commit * shell.listPane.listView.width / 25) + 1
            if (test.state === "open") test.swipe(-10, 4, true)
            else if (test.state === "threshold") test.swipe(-10, far, false)
            else if (test.state === "right") test.swipe(10, 3, true)
            else test.swipe(10, far, false)
            done.start()
        }
    }
    // The icon's threshold growth is an Animator: let it land.
    Timer { id: done; interval: 300; onTriggered: test.busy = false }
}
