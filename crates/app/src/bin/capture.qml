// Driver for hyperbox-capture: renders one item offscreen, saves it as a PNG, then quits.
// Arguments: <source-url> <out.png> <width> <height> [theme]
import QtQuick
import Hyperbox.Ui

Window {
    id: root

    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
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
    // capture with `busy: true`, for at most 15 s; it then fails itself if it did not finish.
    Timer {
        property int waited: 0
        running: target.status === Loader.Ready
        interval: 600
        onTriggered: {
            if (target.item && target.item.busy === true && waited < 15000) {
                waited += interval
                restart()
            } else {
                root.grab()
            }
        }
    }

    // The host ends its process with exit(), not quit(): quit() first closes every window as a
    // person would, and a Main that runs in the background (the macOS menu bar item, a tray)
    // refuses its close and cancels the quit, so a test that hosts Main never ended on macOS.
    // The app's own quit flow (ComposeFlow.quit) is not changed by this.
    function grab() {
        if (saved) return
        saved = true
        root.contentItem.grabToImage(result => { // includes the popup overlay
            if (!result.saveToFile(root.args[2])) root.fail("cannot write " + root.args[2])
            else Qt.exit(0)
        })
    }
}
