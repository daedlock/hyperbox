import QtQuick
import Hyperbox
import Hyperbox.Ui

// Capture driver for accounts from other mail apps (artboard MoveIn), on the demo service with
// the fixture home of tst_ImportAccounts. The out file's name picks the screen: found (the
// chooser with the found card), choose, signin (account 1, an IMAP account), signin-google
// (account 2), summary; `-reduced` runs it at motion scale 0. Without the fake home the chooser
// shows no card (`none`).
//   HYPERBOX_IMPORT_HOME=crates/app/tests/fixtures/import-home hyperbox-capture file://$PWD/crates/app/tests/capture/MoveIn.qml /tmp/movein/choose.png 1280 800 dark
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string name: out.replace(/^.*\//, "")
    readonly property string screen: ["signin-google", "found", "choose", "signin", "summary", "none"].find(s => name.includes(s)) ?? "found"
    readonly property bool reduced: name.includes("-reduced")

    AddAccount {
        id: flow
        anchors.fill: parent
        firstRun: true
        openUrl: () => {}
    }

    // The scan answered (or, with no fake home, answered nothing): then the screen.
    Timer {
        interval: 50
        repeat: true
        running: true
        onTriggered: {
            if (flow.mailApps === null || !flow.settled) return
            stop()
            Theme.motionScale = test.reduced ? 0 : 1
            switch (test.screen) {
            case "choose":
                flow.chooseImports()
                break
            case "signin":
            case "signin-google":
                flow.chooseImports()
                flow.startImport()
                if (test.screen === "signin-google") flow.skipImport("")
                break
            case "summary":
                flow.importResults = [
                    { address: "ana@example.com", kind: "imap", name: "ana@example.com", calendars: [], done: true, reason: "" },
                    { address: "ana.lima@example.net", kind: "google", name: "ana.lima@example.net", calendars: [], done: true, reason: "" },
                    { address: "ana.lima@example.org", kind: "microsoft", name: "", calendars: [], done: false, reason: "" }
                ]
                flow.step = "importSummary"
                break
            }
            settle.start()
        }
    }
    // The cross-fade and the card's unfold end, then the grab.
    Timer {
        id: settle
        interval: 50
        repeat: true
        property int calm: 0
        onTriggered: {
            calm = flow.settled && (test.screen !== "found" || flow.importReveal === 1) ? calm + 1 : 0
            if (calm < 12) return
            stop()
            test.busy = false
        }
    }
}
