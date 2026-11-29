import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../qml"

// Capture driver for the brand in the mail window (Hyperbox Brand hand-off): the empty box of the
// "Inbox clear" states, and an empty folder that keeps its icon tile. The out file's name picks the
// state; every account syncs empty.
//   HYPERBOX_DEMO_STATE=empty hyperbox-capture file://$PWD/crates/app/tests/capture/BrandMarks.qml /tmp/brand/<state>-dark.png 1280 800 dark
// States: inbox-clear (the Unified Inbox), account-clear (one account's Inbox), folder-empty (Starred).
Item {
    id: test
    property bool busy: true

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string scenario: out.replace(/^.*\//, "").replace(/\.png$/, "").replace(/-(dark|light)$/, "")
    readonly property var shell: railed.shell

    RailedShell { id: railed; anchors.fill: parent }

    function emptyState() {
        const loader = shell.listPane.listView.children.find(c => c.item && c.item.title !== undefined)
        return loader ? loader.item : null
    }

    Timer {
        interval: 100
        repeat: true
        running: true
        onTriggered: {
            if (MailService.status !== "Synced just now" || test.emptyState() === null) return
            const account = test.shell.nav.accounts[0].id
            if (test.scenario === "account-clear" && (test.shell.scope !== account || test.shell.mailbox !== "inbox"))
                return test.shell.go(account, "inbox", "")
            if (test.scenario === "folder-empty" && test.shell.mailbox !== "starred")
                return test.shell.go(account, "starred", "")
            if (!["inbox-clear", "account-clear", "folder-empty"].includes(test.scenario))
                console.error("BrandMarks: unknown state " + test.scenario)
            console.info("BrandMarks: " + test.scenario + ": " + test.emptyState().title)
            stop()
            test.busy = false
        }
    }
}
