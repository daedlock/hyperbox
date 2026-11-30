import QtQuick
import Hyperbox.Ui

// Capture driver for the onboarding scene's motion: it grabs the scene every 100 ms, from the
// moment its mode starts, as <out>-00.png, <out>-01.png, … (the out file itself is the last
// frame). The out file's name picks the mode (idle, waiting, syncing, rest, done), the cards
// ("mail" for mail cards) and the count ("n24").
//   hyperbox-capture file://$PWD/crates/app/tests/capture/OnboardMotion.qml /tmp/motion/done-n24.png 360 360 dark
Rectangle {
    id: test
    property bool busy: true
    width: 360
    height: 360
    color: Theme.canvas

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string name: out.replace(/^.*\//, "")
    readonly property string mode: ["waiting", "syncing", "rest", "done"].find(m => name.includes(m)) ?? "idle"
    readonly property int count: Number((name.match(/n(\d+)/) ?? [0, 24])[1])
    property int taken: 0

    OnboardScene {
        id: scene
        anchors.centerIn: parent
        width: 176 * 1.5
        height: 200 * 1.5
        ground: Theme.canvas
        kind: test.name.includes("mail") ? "mail" : "event"
        mode: test.mode === "done" ? "syncing" : test.mode === "rest" ? "rest" : "idle"
    }
    Timer {
        interval: 400
        running: true
        onTriggered: {
            Theme.motionScale = 1
            scene.mode = test.mode
            frames.start()
        }
    }
    Timer {
        id: frames
        interval: 100
        repeat: true
        onTriggered: {
            const index = test.taken++
            scene.grabToImage(result => result.saveToFile(test.out.replace(/\.png$/, "-" + String(index).padStart(2, "0") + ".png")))
            if (test.taken === test.count) {
                stop()
                test.busy = false
            }
        }
    }
}
