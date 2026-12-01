import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Formatted text through the whole composer, with real keys and
// clicks: the formats are in the draft's state, survive closing and opening the draft and Undo
// after Send; More › Plain text drops them and keeps the text with its list written out, and
// stays with the saved draft; "Compose in plain text" starts a new message in plain text; the
// reply's formatting bar stays as it was left.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy
    readonly property var flow: shell.compose
    readonly property var sheet: flow.sheet
    readonly property var toast: flow.toast
    readonly property var outbox: JSON.parse(Composer.outboxJson)
    property string draftId

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function type(text) {
        for (const c of text) {
            if (c === " ") key(Qt.Key_Space)
            else if (c === "-") key(Qt.Key_Minus)
            else key(Qt.Key_A + c.toLowerCase().charCodeAt(0) - 97)
        }
    }
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const c of item.children ?? []) { const hit = find(c, match); if (hit) return hit }
        return null
    }
    function named(name) { return find(test.Window.window.contentItem, i => i.objectName === name) }
    function click(item) {
        check(!!item, "a control to click")
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function html() { return sheet.bodyEditor.format.html() }
    Settings { id: prefs; location: AppInfo.settingsFile; category: "compose" }

    AppShell { id: shell; anchors.fill: parent }

    StepDriver {
        id: driver
        timeout: 5000
        steps: [
            { what: "the inbox loads", until: () => shell.threads.threadCount !== 0 && !!shell.thread,
              then: () => flow.newMessage() },
            { what: "a new message opens", until: () => sheet.opened, then: () => {
                  check(!sheet.plainText && test.named("formatBar"), "a new message is formatted, with its bar")
                  flow.editRecipients(false, [{ name: "Lina Haddad", email: "lina@example.com", invalid: false }], "to")
                  sheet.subject = "Formats"
                  sheet.bodyEditor.forceActiveFocus()
                  key(Qt.Key_B, Qt.ControlModifier)
                  type("Hi")
                  key(Qt.Key_B, Qt.ControlModifier)
                  type(" there")
                  key(Qt.Key_Return)
                  type("- one")
                  const state = flow.sheetFields(false)
                  check(state.html === "<p><b>hi</b> there</p><ul style=\"-qt-list-indent:1;list-style-type:disc\"><li>one</li></ul>", "the draft has the formats: " + state.html)
                  check(state.text === "hi there\none" && !state.plain, "and its text: " + JSON.stringify(state.text))
                  test.draftId = flow.sheetState.draftId
                  key(Qt.Key_Escape)
              } },
            { what: "Esc keeps the draft", until: () => !sheet.visible && toast.visible && toast.action === "Open",
              then: () => toast.actionClicked() },
            { what: "Open shows it with its formats", until: () => sheet.opened, then: () => {
                  check(flow.sheetState.draftId === test.draftId, "the same draft")
                  check(html().startsWith("<p><b>hi</b> there</p><ul") && html().includes("<li>one</li>"), "the formats came back: " + html())
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "Send puts it in the Outbox", until: () => !sheet.visible && test.outbox.length === 1 && toast.visible,
              then: () => key(Qt.Key_Z) },
            { what: "Undo brings it back formatted", until: () => sheet.opened && test.outbox.length === 0, then: () => {
                  check(html().startsWith("<p><b>hi</b> there</p><ul"), "Undo keeps the formats: " + html())
                  click(test.named("composeMore"))
              } },
            { what: "More has Plain text", until: () => !!test.named("plainTextItem"),
              then: () => click(test.named("plainTextItem")) },
            { what: "Plain text drops the formats and keeps the text", until: () => sheet.plainText, then: () => {
                  const body = sheet.bodyEditor.content()
                  check(body.html === "" && body.text === "hi there\n- one", "the text with its list written out: " + JSON.stringify(body))
                  check(flow.sheetState.plain && !test.named("formatBar") && !test.named("formatToggle"), "no bar and no Formatting button")
                  sheet.bodyEditor.selectAll()
                  key(Qt.Key_B, Qt.ControlModifier)
                  check(sheet.bodyEditor.content().html === "", "keys make no formats")
                  key(Qt.Key_Escape)
              } },
            { what: "the plain draft is kept", until: () => !sheet.visible && toast.visible && toast.action === "Open",
              then: () => toast.actionClicked() },
            { what: "it opens in plain text", until: () => sheet.opened, then: () => {
                  check(sheet.plainText && sheet.bodyEditor.content().text === "hi there\n- one", "plain text stays with the draft")
                  click(test.named("composeMore"))
              } },
            { what: "More again", until: () => !!test.named("plainTextItem"), then: () => {
                  check(test.named("plainTextItem").checked, "Plain text has its check")
                  click(test.named("plainTextItem"))
              } },
            { what: "back to formatted text, with the same text", until: () => !sheet.plainText, then: () => {
                  check(sheet.bodyEditor.content().text === "hi there\n- one" && !!test.named("formatBar"), "the text stays, the bar is back")
                  sheet.discardClicked()
              } },
            { what: "the draft is discarded", until: () => !sheet.visible, then: () => {
                  prefs.setValue("plainText", true)
                  flow.newMessage()
              } },
            { what: "Compose in plain text starts plain", until: () => sheet.opened, then: () => {
                  check(sheet.plainText && flow.sheetState.plain, "the setting starts a new message in plain text")
                  prefs.setValue("plainText", false)
                  sheet.close()
              } },
            { what: "the empty message closes", until: () => !sheet.visible, then: () => flow.reply(false) },
            { what: "the reply opens with its bar hidden", until: () => flow.replying && !!test.named("formatToggle"), then: () => {
                  check(!flow.replyEditor.formatBarShown, "a reply starts without the bar")
                  // The reply sits under the message, below this window's bottom edge.
                  test.named("formatToggle").click()
                  check(flow.replyEditor.formatBarShown && !!test.named("formatBar"), "Formatting shows it")
                  flow.closeReply()
              } },
            { what: "the reply closes", until: () => !flow.replying, then: () => flow.reply(false) },
            { what: "the next reply keeps the bar", until: () => flow.replying, then: () => {
                  check(flow.replyEditor.formatBarShown, "the bar stays as it was left")
                  test.named("formatToggle").click()
                  flow.closeReply()
              } },
            { what: "the reply closes again", until: () => !flow.replying, then: () => {
                  events.mouseMove(test, 1, 1, -1, Qt.NoButton, Qt.NoModifier)
                  toast.close()
              } },
            { what: "the toast closes", until: () => !toast.visible },
        ]
    }
}
