// Driver for hyperbox-capture: renders one item offscreen, saves it as a PNG, then quits.
// Arguments: <source-url> <out.png> <width> <height> [theme]
import QtQuick
import Hyperbox.Ui

Window {
    id: root

    // A flag (`--background`, `-qmljsdebugger=…`) is the app's (hyperbox-capture.rs).
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-"))
    property bool saved: false

    width: Number(args[3])
    height: Number(args[4])
    // The offscreen cursor rests at (10, 10) on the virtual screen; keep the window away from it,
    // so no control shows hover by accident.
    x: 100
    y: 100
    visible: true
    color: "transparent"

    function fail(message) {
        console.error("hyperbox-capture: " + message)
        Qt.exit(2)
    }

    // A QML test checks what the app does, never how it moves: it runs with reduced motion
    // (scale 0), as a still capture does, and cannot turn motion on (owner, 2026-12-21). Only a
    // test marked `// motion: <why>` may: one of input that moves (a glide, a stretch, a page
    // that follows the fingers), of the motion setting itself, or that a hidden part runs no
    // animation. hyperbox-capture.rs sets this.
    readonly property bool motionLocked: false
    Connections {
        target: Theme
        enabled: root.motionLocked
        function onMotionScaleChanged() { if (Theme.motionScale !== 0) Theme.motionScale = 0 }
    }

    Component.onCompleted: {
        Theme.motionScale = 0 // a capture is a still: no transition may be half done
        Format.locale = Qt.locale("en_GB") // 24-hour times, day-month dates (TZ=UTC is set too)
        if (args.length > 5) {
            if (!Theme.themes.includes(args[5])) fail("unknown theme " + args[5])
            Theme.current = args[5]
        }
        target.source = args[1]
    }

    Loader {
        id: target
        anchors.fill: parent
        onStatusChanged: if (status === Loader.Error) root.fail("cannot load " + source)
    }

    // Overlays still fade at motion scale 0 (capped at duration.exit), so wait for them to settle.
    // A test that waits for async work (the mail engine, a web view's first start) holds the
    // capture with `busy: true`, for at most 15 s (or its own `timeout`, in ms: the README film
    // runs longer); it then fails itself if it did not finish.
    // A driver that is still busy then gets no grab: a driver that saves its own picture keeps
    // `busy` and ends with Qt.quit(), which a Main that runs in the background (the macOS menu
    // bar item) refuses, and the host's grab of its own empty window wrote over that picture.
    Timer {
        property int waited: 0
        running: target.status === Loader.Ready
        interval: 600
        onTriggered: {
            if (target.item && target.item.busy === true && waited < (target.item.timeout ?? 15000)) {
                waited += interval
                restart()
            } else if (target.item && target.item.busy === true) {
                console.warn("hyperbox-capture: the driver was still busy at its time limit: ended without a grab")
                root.finish()
            } else {
                root.grab()
            }
        }
    }

    function grab() {
        if (saved) return
        saved = true
        root.contentItem.grabToImage(result => { // includes the popup overlay
            if (!result.saveToFile(root.args[2])) root.fail("cannot write " + root.args[2])
            else root.finish()
        })
    }

    // Ends as a person would: quit() first closes every window. A Main that runs in the
    // background (the macOS menu bar item, a tray) refuses its close and keeps the app alive, as
    // it must for a person; the host then ends its process itself, on the next turn of the event
    // loop. A quit that went through never reaches that turn.
    function finish() {
        Qt.quit()
        Qt.callLater(() => Qt.exit(0))
    }
}
