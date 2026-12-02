import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Settings › Compose › Default reply on the demo engine, with real
// keys and clicks. Reply all as the default: R opens Reply all and Shift R Reply; the bar under the
// thread says "Reply to all" and its click replies to all, its right button is Reply (Shift R); the
// card's hints and the reader menu swap R and Shift R. Back to Reply: R replies, the bar names the
// sender again. A message with nobody else to add gets Reply from R.
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var compose: shell.compose
    readonly property var reply: compose.replyEditor
    readonly property var actions: shell.readerActions

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    TestEvent { id: events }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function click(item) { events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const c of item.children) {
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    function replyBar() { return find(shell, i => i.forwardClicked !== undefined && i.name !== undefined) }
    function barMain() { return find(replyBar(), i => i.clicked !== undefined && i.Accessible.description === "R") }
    function button(root, label) { return find(root, i => i.clicked !== undefined && i.text === label) }
    function newestCard() { return find(shell.messageStack, c => c.messageId === shell.messages[shell.messages.length - 1].id) }
    function item(id) {
        if (!actions.menu.visible) return null
        for (let i = 0; i < actions.menu.count; i++) {
            const choice = actions.menu.itemAt(i)
            if (choice.entry?.id === id) return choice
        }
        return null
    }

    QtObject { id: fakeWindow; signal closing(var close); function close() {} }
    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent; defaultReplyAll: true }
    }
    Component.onCompleted: shell.compose.window = fakeWindow

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "a thread where Reply all adds people opens", until: () => shell.thread !== null && shell.newestCanReplyAll && replyBar()?.opacity === 1,
              then: () => {
                  check(barMain().text === "Reply to all", "the bar replies to all, got " + barMain().text)
                  const side = button(replyBar(), "Reply")
                  check(side && side.kbd === "Shift R", "the bar's right button is Reply (Shift R)")
                  const card = newestCard()
                  check(button(card, "Reply")?.kbd === "Shift R" && button(card, "Reply all")?.kbd === "R",
                        "the card's hints swap: Reply Shift R, Reply all R")
                  key(Qt.Key_R)
              } },
            { what: "R opens Reply all", until: () => compose.replying && reply.mode === "replyAll",
              then: () => {
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Escape)
              } },
            { what: "Esc closes it", until: () => !compose.replying && replyBar().opacity === 1,
              then: () => key(Qt.Key_R, Qt.ShiftModifier) },
            { what: "Shift R opens Reply", until: () => compose.replying && reply.mode === "reply",
              then: () => {
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Escape)
              } },
            { what: "Esc closes Reply", until: () => !compose.replying && replyBar().opacity === 1,
              then: () => click(barMain()) },
            { what: "the bar's click replies to all", until: () => compose.replying && reply.mode === "replyAll",
              then: () => {
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Escape)
              } },
            { what: "closed again", until: () => !compose.replying && replyBar().opacity === 1,
              then: () => click(button(replyBar(), "Reply")) },
            { what: "the bar's Reply button replies to the sender", until: () => compose.replying && reply.mode === "reply",
              then: () => {
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Escape)
              } },
            { what: "closed once more", until: () => !compose.replying && replyBar().opacity === 1,
              then: () => click(shell.readerPane.toolbar.moreButton) },
            { what: "the reader menu swaps the hints", until: () => item("replyAll") !== null,
              then: () => {
                  check(item("reply").kbd === "Shift R" && item("replyAll").kbd === "R", "Reply Shift R, Reply all R in the menu")
                  key(Qt.Key_Escape)
              } },
            { what: "the menu closes", until: () => !actions.menu.visible,
              then: () => shell.defaultReplyAll = false },
            { what: "back to Reply: the bar names the sender", until: () => barMain().text.startsWith("Reply to ") && barMain().text !== "Reply to all",
              then: () => {
                  check(button(newestCard(), "Reply")?.kbd === "R", "Reply is R again")
                  key(Qt.Key_R)
              } },
            { what: "R replies to the sender", until: () => compose.replying && reply.mode === "reply",
              then: () => {
                  shell.defaultReplyAll = true
                  // A message with nobody else to add: R falls back to Reply.
                  compose.canReplyAllTo = id => false
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Escape)
              } },
            { what: "closed for the fallback", until: () => !compose.replying && replyBar().opacity === 1,
              then: () => key(Qt.Key_R) },
            { what: "R gives Reply when Reply all adds nobody", until: () => compose.replying && reply.mode === "reply",
              then: () => {
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Escape)
              } },
            { what: "done", until: () => !compose.replying, then: () => {} }
        ]
    }
}
