// env: HYPERBOX_DEMO_STATE=send-slow
// env: QSG_USE_SIMPLE_ANIMATION_DRIVER=1
import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A reply's pill rises into your card at the end of the thread
// (the demo server takes each send 3 s after its claim). The card has its final height from its
// first frame and the page never moves by itself; the rise lands after the launch, with the pill
// gone and the card showing Sending; then the Sent moment.
// The card comes with a fade, and no rise, when the reader is scrolled up, when another toast
// holds the slot, and when a newer reply owns the pill. Ten window resizes during a rise end it at
// once: the card shows its record, and no shell is left.
Item {
    id: test
    readonly property bool busy: driver.busy
    // The host's time limit: these steps run longer than its default on a loaded machine.
    readonly property int timeout: 80000
    readonly property var compose: shell.compose
    readonly property var reply: compose.replyEditor
    readonly property var toast: compose.toast
    readonly property var sends: compose.sends
    readonly property var cards: compose.stage?.cards ?? null
    readonly property var stack: shell.messageStack
    readonly property var flick: shell.readerPane.flickable
    readonly property var rows: JSON.parse(Composer.outboxJson)

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Item {
        width: 1280
        height: 560
        AppShell { id: shell; anchors.fill: parent }
    }

    // The newest send that leaves now, and its card.
    function newest() { return sends.records.filter(r => r.mode === "now").slice(-1)[0] ?? null }
    function cardOf(r) { return r ? stack.outgoingCard(r.outbox) : null }
    function endOfPage() { return Math.max(flick.originY, flick.originY + flick.contentHeight - flick.height) }
    // Every SendShell that shows in the window.
    function shells(item) {
        let found = []
        for (const c of item.children) {
            if (c instanceof SendShell && c.visible) found.push(c)
            found = found.concat(shells(c))
        }
        return found
    }

    // What the card part landed, as "step@key".
    property var log: []
    Connections {
        target: test.cards
        function onLanded(key, step) {
            test.log = test.log.concat([step + "@" + key])
        }
    }
    function landed(step, r) { return log.includes(step + "@" + r.key) }

    // The card's height in each frame from its insert: it never changes, and the page never moves
    // except through the rise's glide.
    property Item watched: null
    property real watchedHeight: 0
    property int heightChanges: 0
    Connections {
        target: test.stack
        function onOutgoingCardAdded(outbox, card) {
            test.watched = card
            test.watchedHeight = card.implicitHeight
        }
    }
    Connections {
        target: test.Window.window
        function onFrameSwapped() {
            if (test.watched && test.watched.implicitHeight !== test.watchedHeight) test.heightChanges++
        }
    }

    // A reply with `text`, sent with Ctrl Enter.
    function sendReply(text) {
        reply.editor.insert(0, text)
        key(Qt.Key_Return, Qt.ControlModifier)
    }
    property var first: null
    property var second: null
    property var third: null
    property var older: null
    property var newer: null
    property var resized: null
    property int widthStep: 0
    readonly property var widths: [1180, 1260, 1100, 1280, 1140, 1240, 1060, 1280, 1200, 1280]

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the demo thread opens", until: () => shell.thread?.subject === "Flight change for Friday" && compose.message >= 0,
              then: () => {
                  composeFile.setValue("undoSend", 5)
                  test.key(Qt.Key_R)
              } },
            { what: "a reply", until: () => compose.replying && reply.editor.activeFocus, then: () => test.sendReply("Thursday works for me.") },
            { what: "its pill counts down", until: () => test.newest()?.shown === "pending" && toast.opened, then: () => {
                  test.first = test.newest()
                  test.check(test.cards !== null, "the stage has its card part")
                  // Send now: the engine claims it, and the countdown ends.
                  Composer.retry(test.first.outbox)
              } },
            { what: "the pill launches and rises into the card", until: () => test.landed("rise", test.first), timeout: 6000, then: () => {
                  const r = test.first, card = test.cardOf(r)
                  test.check(test.landed("launch", r) && !test.landed("arrive", r), "the launch, then the rise: " + test.log.join(", "))
                  test.check(test.heightChanges === 0, "the card kept its first height, changes: " + test.heightChanges)
                  test.check(card && card.opacity === 1 && card.card.y === 0 && JSON.stringify(card.pinned) === "{}", "the card shows its record")
                  test.check(card.status === "sending" && card.edge === "sending", "the card shows Sending and its light, got " + card.status + ", " + card.edge)
                  test.check(!toast.visible, "the pill took the card's place")
                  test.check(test.shells(test.Window.window.contentItem).length === 0, "no shell shows")
                  test.check(Math.abs(test.flick.contentY - test.endOfPage()) < 1, "the reader is at its end")
              } },
            // The card shows its time a turn after the step lands (SendTracker.statusOf).
            { what: "the Sent moment, then the time shows",
              until: () => test.landed("sentCard", test.first) && test.cardOf(test.first)?.status === "time", timeout: 8000 },

            // The reader scrolled up: the card arrives with a fade.
            { what: "another reply", then: () => test.key(Qt.Key_R) },
            { what: "it counts down while the reader is scrolled up", until: () => compose.replying && reply.editor.activeFocus,
              then: () => test.sendReply("Scrolled away.") },
            { what: "its pill", until: () => test.newest()?.key !== test.first.key && test.newest()?.shown === "pending" && toast.opened, then: () => {
                  test.second = test.newest()
                  test.flick.contentY = test.flick.originY
              } },
            { what: "the reader is up", then: () => Composer.retry(test.second.outbox) },
            { what: "the card arrives with a fade", until: () => test.landed("arrive", test.second) || test.landed("rise", test.second), timeout: 6000,
              then: () => test.check(test.landed("arrive", test.second), "no rise into a card out of view: " + test.log.join(", ")) },

            // Another toast holds the slot: the card arrives with a fade.
            { what: "the reader at its end again", until: () => test.landed("sentCard", test.second), timeout: 8000, then: () => {
                  test.flick.contentY = test.endOfPage()
                  test.key(Qt.Key_R)
              } },
            { what: "a third reply", until: () => compose.replying && reply.editor.activeFocus, then: () => test.sendReply("With a toast over it.") },
            { what: "its pill, then another toast in the slot", until: () => test.newest()?.key !== test.second.key && test.newest()?.shown === "pending" && toast.opened,
              then: () => {
                  test.third = test.newest()
                  compose.showToast({ message: "Archived", icon: "check" })
              } },
            { what: "the toast shows", until: () => toast.opened && toast.message === "Archived", then: () => Composer.retry(test.third.outbox) },
            { what: "the card arrives under the other toast", until: () => test.landed("arrive", test.third) || test.landed("rise", test.third), timeout: 6000,
              then: () => test.check(test.landed("arrive", test.third), "no rise from a pill that does not show: " + test.log.join(", ")) },

            // A newer reply owns the pill: the older one arrives with a fade.
            { what: "two more replies", until: () => test.landed("sentCard", test.third), timeout: 8000, then: () => {
                  toast.close()
                  test.flick.contentY = test.endOfPage()
                  // The newer one still counts down after the older one's Sent moment: Send now
                  // launches it from its pill.
                  composeFile.setValue("undoSend", 20)
                  test.key(Qt.Key_R)
              } },
            { what: "the older reply", until: () => compose.replying && reply.editor.activeFocus, then: () => test.sendReply("The older one.") },
            { what: "it counts down", until: () => test.newest()?.key !== test.third.key && test.newest()?.shown === "pending", then: () => {
                  test.older = test.newest()
                  test.key(Qt.Key_R)
              } },
            { what: "the newer reply", until: () => compose.replying && reply.editor.activeFocus, then: () => test.sendReply("The newer one.") },
            { what: "the newer one owns the pill", until: () => test.newest()?.key !== test.older.key && test.newest()?.shown === "pending" && toast.opened,
              then: () => {
                  test.newer = test.newest()
                  Composer.retry(test.older.outbox)
              } },
            { what: "the older card arrives; the pill stays the newer one's", until: () => test.landed("arrive", test.older) || test.landed("rise", test.older), timeout: 6000,
              then: () => {
                  test.check(test.landed("arrive", test.older), "the older reply does not rise from the newer one's pill: " + test.log.join(", "))
                  test.check(toast.visible && test.newest()?.key === test.newer.key, "the newer pill still counts down")
              } },

            // Resizes during a rise.
            { what: "the newer reply launches", until: () => test.landed("sentCard", test.older), timeout: 8000, then: () => {
                  test.flick.contentY = test.endOfPage()
                  test.resized = test.newer
                  Composer.retry(test.newer.outbox)
              } },
            { what: "its rise runs", until: () => test.cards.busy && test.landed("launch", test.resized), layout: false, timeout: 6000,
              then: () => resizer.start() },
            { what: "ten resizes end the rise at once", until: () => !resizer.running && test.landed("rise", test.resized), layout: false, timeout: 6000,
              then: () => {
                  const card = test.cardOf(test.resized)
                  test.check(card && card.opacity === 1 && card.card.y === 0 && card.card.width > 0, "the card shows")
                  test.check(test.shells(test.Window.window.contentItem).length === 0, "no shell is left")
                  test.check(!toast.visible || toast.message === "Archived", "the pill went")
              } },
            { what: "the window is back", then: () => test.Window.window.width = 1280 },
            { what: "it leaves", until: () => test.landed("sentCard", test.resized), timeout: 8000 },
        ]
    }
    Timer {
        id: resizer
        interval: 30
        repeat: true
        onTriggered: {
            test.Window.window.width = test.widths[test.widthStep++]
            if (test.widthStep === test.widths.length) stop()
        }
    }
}
