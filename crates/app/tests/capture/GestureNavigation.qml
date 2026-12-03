import QtQuick
import Hyperbox
import Hyperbox.Ui

// Captures of the two-finger swipe, held mid-way (no end sent). The out file's name picks the scene:
//   hb.py capture crates/app/tests/capture/GestureNavigation.qml <dir>/<scene>-<theme>.png 1280 800 <theme>
// Scenes: chevron (wide, back, short of gesture-commit), armed (wide, back, past it), forward-none
// (wide, forward with no history), stack (compact 600 px: the thread page half way back to the list).
Item {
    id: test
    property bool busy: true
    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string scene: out.replace(/^.*\//, "").replace(/\.png$/, "").replace(/-(dark|light)$/, "")

    AppShell { id: shell; anchors.fill: parent }

    // Opens the thread in row `index` as a click does (the history records it).
    function click(index) {
        const row = shell.listPane.listView.itemAtIndex(index)
        const p = row.mapToItem(null, row.width / 2, row.height / 2)
        WheelInput.click(p.x, p.y, Qt.LeftButton)
    }
    property real clock: 1000
    function swipe(part, dx) {
        const p = shell.readerPane.mapToItem(null, shell.readerPane.width / 2, shell.readerPane.height / 2)
        WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, clock)
        const count = Math.ceil(shell.width * part / 10)
        for (let i = 0; i < count; i++) {
            clock += 10
            WheelInput.sendAt(p.x, p.y, dx, 0, 12 * dx, 0, Qt.ScrollUpdate, true, 0, clock)
        }
    }

    Timer {
        running: shell.thread !== null
        interval: 400
        onTriggered: {
            Theme.motionScale = 0
            test.click(0)
            test.click(1)
            open.start()
        }
    }
    Timer {
        id: open
        interval: 600
        onTriggered: {
            Theme.motionScale = 1
            if (test.scene === "stack") {
                shell.showPage(2)
                hold.interval = 900
            }
            hold.start()
        }
    }
    Timer {
        id: hold
        interval: 300
        onTriggered: {
            Theme.motionScale = 1
            if (test.scene === "chevron") test.swipe(0.2, 4)
            else if (test.scene === "armed") test.swipe(0.5, 4)
            else if (test.scene === "forward-none") test.swipe(0.6, -4)
            else test.swipe(0.45, 4)
            shot.start()
        }
    }
    // The chevron's color and scale settle over duration-fast first.
    Timer { id: shot; interval: 400; onTriggered: test.busy = false }
}
