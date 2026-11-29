import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs (HB-213). A hidden banner is out of its layout and takes its
// implicit width. During a server wait its text counts down each second, and with some texts the
// label's width and the banner's width fed each other in one polish pass that never ended: the app
// hung at 100% CPU. Each text must settle in one frame, on one line.
Item {
    id: root

    readonly property var reasons: ["Gmail asked Hyperbox to wait.", "Gmail is busy."]
    property int reason: 0
    property int seconds: 90
    readonly property bool busy: reason < reasons.length

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    ColumnLayout {
        width: 380
        Banner {
            id: banner
            shown: false
            Layout.fillWidth: true
            tone: "warning"
            text: root.busy ? root.reasons[root.reason] + " Next try in " + root.seconds + " s." : ""
            action: "Retry"
        }
    }

    Connections {
        target: root.Window.window
        enabled: root.busy
        function onFrameSwapped() {
            const label = banner.contentItem.children[1]
            root.check(label.lineCount === 1, `a hidden banner keeps "${banner.text}" on one line, got ${label.lineCount}`)
            if (--root.seconds === 0) {
                root.seconds = 90
                root.reason += 1
            }
            if (root.busy) root.Window.window.update()
        }
    }
    Component.onDestruction: if (busy) console.error("FAIL: stopped at " + banner.text)
}
