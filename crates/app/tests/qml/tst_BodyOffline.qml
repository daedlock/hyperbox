// env: HYPERBOX_DEMO_STATE=body-offline
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A message whose body is not on this computer, offline
// (HB-134, old-mail.md R3 and "Actions on a Message without a body"), with real input: a click
// opens the thread; the card shows the snippet and the offline line, never an empty card;
// Forward is disabled with its reason; a click on Reply opens the reply box with the note that
// the reply is sent without the quote, and its Forward mode is disabled.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy

    AppShell { id: shell; anchors.fill: parent }
    TestEvent { id: events }

    readonly property var list: shell.listPane.listView
    readonly property var stack: shell.messageStack
    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function find(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    function click(item) {
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function newest() { return stack.newestCard }
    function replyBar() { return find(shell.readerPane, c => c instanceof ReplyBar) }

    StepDriver {
        id: driver
        interval: 50
        timeout: 12000
        steps: [
            { what: "rows, and the account offline", until: () => list.count > 0 && stack.offline !== undefined
                  && JSON.parse(MailService.offlineJson).length > 0 && list.itemAtIndex(0),
              then: () => click(list.itemAtIndex(0)) },
            { what: "the offline line in the open card", until: () => newest()?.bodyState === "offline"
                  && find(newest(), c => c.objectName === "bodyStatusLine" && c.visible),
              then: () => {
                  const card = newest()
                  const snippet = find(card, c => c.objectName === "bodySnippet")
                  check(snippet?.visible && snippet.text.length > 1, "the snippet shows (never an empty card)")
                  const line = find(card, c => c.objectName === "bodyStatusLine")
                  check(line.Accessible.name === "This message is not on this computer yet. Connect to the internet to read it.",
                        "the offline line: " + line.Accessible.name)
                  check(!find(card, c => c.objectName === "bodyRetry" && c.visible), "offline: no Try again, it downloads by itself")
                  const forward = find(replyBar(), c => c instanceof Button && c.text === "Forward")
                  check(forward && !forward.enabled && forward.tooltip === "Connect to the internet to forward this message.",
                        "the ReplyBar's Forward is disabled with its reason")
                  click(find(card, c => c.objectName === "messageReplyButton"))
              } },
            { what: "the reply box", until: () => stack.replyEditor.visible && stack.replyEditor.height > 0,
              then: () => {
                  const note = find(stack.replyEditor, c => c.objectName === "quoteMissing")
                  check(note?.visible, "the note says the reply leaves without the quote")
                  const modes = find(stack.replyEditor, c => c instanceof Segmented)
                  const option = modes && find(modes, c => c.text === "Forward" && c.Accessible.role === Accessible.RadioButton)
                  check(option && !option.enabled, "the reply box's Forward mode is disabled")
                  if (option) click(option)
              } },
            { what: "a click on the disabled Forward mode does nothing", until: () => true,
              then: () => check(stack.replyEditor.mode === "reply", "the mode stays Reply: " + stack.replyEditor.mode) },
        ]
    }
}
