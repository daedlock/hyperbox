import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../qml"

// Capture driver for first-run setup and the mail empty states (artboard MailOnboard). The out
// file's name picks the screen: welcome, waiting (Google), waiting-ms (Microsoft), syncing, done
// (first-run setup, on the demo service: no browser or network), or inbox, account (one account's
// Inbox), starred, sent, drafts, archive, trash, spam, folder (Work's Clients), search (no
// results): the window with the app rail, run with HYPERBOX_DEMO_STATE=empty. The scene moves
// (motion scale 1) and the grab waits `at` ms ("at1500"), so a still shows the motion as the
// artboard's renders do.
//   HYPERBOX_DEMO_STATE=empty hyperbox-capture file://$PWD/crates/app/tests/capture/MailOnboard.qml /tmp/mail/inbox-at1500.png 1280 800 dark
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string name: out.replace(/^.*\//, "")
    readonly property string screen: ["waiting-ms", "welcome", "waiting", "syncing", "done", "inbox", "account", "starred", "sent",
        "drafts", "archive", "trash", "spam", "folder", "search"].find(s => name.includes(s)) ?? "welcome"
    readonly property bool setup: ["welcome", "waiting", "waiting-ms", "syncing", "done"].includes(screen)
    readonly property int at: Number((name.match(/at(\d+)/) ?? [0, 1500])[1])

    Loader {
        id: flow
        anchors.fill: parent
        active: test.setup
        sourceComponent: AddAccount { firstRun: true }
    }
    Loader {
        id: railed
        anchors.fill: parent
        active: !test.setup
        sourceComponent: RailedShell {}
    }
    readonly property var shell: railed.item ? railed.item.shell : null

    Timer {
        id: drive
        interval: 300
        running: true
        onTriggered: {
            Theme.motionScale = 1
            const f = flow.item
            if (test.screen === "waiting" || test.screen === "waiting-ms") {
                f.browserIssuer = test.screen === "waiting" ? "google" : "microsoft"
                f.googleFrom = "welcome"
                f.step = f.browserIssuer
            } else if (test.screen === "syncing" || test.screen === "done") {
                f.holdFirstSync("you@example.com", "you@example.com")
                if (test.screen === "done") f.hold = "done"
            }
            if (test.setup) hold.start()
            else navigate.start()
        }
    }
    // The empty demo syncs first; then the mailbox the name asks for.
    Timer {
        id: navigate
        interval: 100
        repeat: true
        onTriggered: {
            if (MailService.status !== "Synced just now" || test.shell.nav.accounts.length < 3) return
            stop()
            const work = test.shell.nav.accounts.find(a => a.name === "Work")
            if (test.screen === "account") test.shell.go(test.shell.nav.accounts[0].id, "inbox", "")
            else if (test.screen === "folder") test.shell.go(work.id, "", "Clients")
            else if (test.screen === "search") test.shell.listPane.search.text = "lease"
            else if (test.screen !== "inbox") test.shell.go(-1, test.screen, "")
            hold.start()
        }
    }
    Timer {
        id: hold
        interval: test.at
        onTriggered: test.busy = false
    }
}
