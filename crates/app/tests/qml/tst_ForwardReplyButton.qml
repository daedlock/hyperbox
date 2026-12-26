import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The Reply button in the head of a message has its active look while
// the box answers that message, and not while the box forwards it.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var compose: shell.compose
    property real newest: -1

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function find(item, match) {
        for (const child of item.children) {
            if (match(child)) return child
            const found = find(child, match)
            if (found) return found
        }
        return null
    }
    function card() { return find(shell, i => i.messageId === test.newest && i.replying !== undefined) }
    function lit() { return find(card(), i => i.objectName === "messageReplyButton").active }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 5000
        steps: [
            { what: "the demo thread opens", until: () => shell.thread?.subject === "Flight change for Friday" && shell.messages.length === 3, then: () => {
                  test.newest = shell.messages[2].id
                  compose.open("forward", test.newest)
              } },
            { what: "the box forwards the newest message", until: () => compose.replying && compose.replyState.kind === "forward" && card()?.replying, then: () => {
                  check(!lit(), "a forward does not light Reply")
                  compose.closeReply()
              } },
            { what: "the box closes", until: () => !compose.replying, then: () => {
                  compose.open("reply", test.newest)
              } },
            { what: "the box answers it", until: () => compose.replying && compose.replyState.kind === "reply" && card().replying,
              then: () => check(lit(), "a reply lights Reply") },
        ]
    }
}
