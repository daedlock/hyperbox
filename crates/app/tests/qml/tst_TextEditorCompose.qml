import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The message text in the person's own editor (artboard
// ExternalEditorStates), with fake editors (sh scripts that write the file, the last argument):
// More › Write in <editor> opens it; while it is open the text is read only, a banner says so and
// Send waits; each save fills in the text; when it quits the text stays, nothing is sent, and the
// focus is on Send. An editor that quits with an error (Vim's :cq) puts the text back; a formatted
// text asks first, and Cancel keeps its formats; a missing program says so, with Open settings;
// Discard stops following the editor; "Write every message" opens a new message there at once.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy
    readonly property var flow: shell.compose
    readonly property var reply: flow.replyEditor
    readonly property var sheet: flow.sheet
    readonly property var editor: flow.textEditor
    readonly property var outbox: JSON.parse(Composer.outboxJson)
    property int settingsAsked: 0

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function type(text) {
        for (const c of text) {
            if (c === " ") key(Qt.Key_Space)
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
    function replyText() { return reply.editor.content().text }
    function sheetText() { return sheet.bodyEditor.content().text }
    // "Write in <editor> as plain text?": a Popup, not an Item, so no tree walk finds it.
    function ask() { return flow.popupsOf(false).plainAsk.item }

    // Settings › Advanced › Text editor, as Main's `advancedSettings` holds it.
    QtObject {
        id: prefs
        property bool textEditor: true
        property string editorCommand: "sh -c 'sleep 1; printf \"Edited text\" > \"$0\"; sleep 1'"
        property bool editorEveryMessage: false
    }
    AppShell {
        id: shell
        anchors.fill: parent
        editorSettings: prefs
        onEditorSettingsRequested: test.settingsAsked++
    }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the inbox loads", until: () => shell.threads.threadCount !== 0 && !!shell.thread && editor.check.ok === true,
              then: () => {
                  check(editor.name === "sh", "the check names the program: " + editor.name)
                  flow.reply(false)
              } },
            { what: "the reply opens", until: () => flow.replying && reply.visible, then: () => {
                  reply.editor.forceActiveFocus()
                  type("before")
                  click(named("replyMore"))
              } },
            { what: "More has Write in sh", until: () => !!named("writeInEditorItem"), then: () => {
                  check(named("writeInEditorItem").text === "Write in sh" && named("writeInEditorItem").kbd === "Ctrl Shift E",
                        "the item names the editor and its key")
                  click(named("writeInEditorItem"))
              } },
            { what: "the editor is open", until: () => reply.bodyLocked, then: () => {
                  check(reply.plainText, "an unformatted reply goes to plain text with no question")
                  check(reply.editor.readOnly, "the text takes no typing")
                  check(named("editorNotice")?.text === "Writing in sh. Each save fills in this message. Nothing is sent until you press Send.",
                        "the banner says the editor writes: " + named("editorNotice")?.text)
                  check(named("editorNotice").action === "Edit here instead", "its action")
                  check(!reply.sendButton.sendButton.enabled && reply.sendButton.sendButton.tooltip === "Quit sh first",
                        "Send waits for the editor, and says so")
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Return, Qt.ControlModifier)
                  type("x")
                  check(replyText() === "before", "Ctrl Enter and keys do nothing: " + replyText())
              } },
            { what: "the save fills in the text while the editor is open", until: () => replyText() === "Edited text", then: () => {
                  check(reply.bodyLocked, "still read only until the editor quits")
              } },
            { what: "the editor quits", until: () => !reply.bodyLocked, then: () => {
                  check(replyText() === "Edited text", "the text stays: " + replyText())
                  check(!named("editorNotice"), "the banner goes")
                  check(reply.sendButton.sendButton.activeFocus, "the focus goes to Send")
                  check(test.outbox.length === 0, "nothing is sent")
                  prefs.editorCommand = "sh -c 'printf half > \"$0\"; exit 1'"
              } },
            { what: "the new command is checked", until: () => editor.check.ok === true && editor.command.includes("exit 1"), then: () => {
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_E, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "an editor that quits with an error leaves the text as it was",
              until: () => !reply.bodyLocked && flow.toast.visible
                  && flow.toast.message === "sh quit with an error, so Hyperbox kept the message as it was", then: () => {
                  check(replyText() === "Edited text", "the text from before the editor: " + replyText())
                  prefs.editorCommand = "no-such-editor-here"
              } },
            { what: "a missing program is checked", until: () => editor.check.ok === false, then: () => {
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_E, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "it says it could not start", until: () => named("editorNotice")?.tone === "danger", then: () => {
                  check(named("editorNotice").text === "Hyperbox could not start “no-such-editor-here”: it is not on this computer. Check the editor in Settings › Advanced.",
                        "the banner names the program: " + named("editorNotice").text)
                  check(!reply.bodyLocked && !reply.editor.readOnly, "the text stays editable")
                  click(named("editorNotice").actionItem)
              } },
            { what: "Open settings asks for Settings › Advanced", until: () => test.settingsAsked === 1 && !named("editorNotice"), then: () => {
                  prefs.editorCommand = "sh -c 'sleep 30'"
              } },
            { what: "a slow editor is checked", until: () => editor.check.ok === true && editor.command.includes("30"), then: () => {
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_E, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "it is open", until: () => reply.bodyLocked, then: () => click(named("editorNotice").actionItem) },
            { what: "Edit here instead unlocks at once", until: () => !reply.bodyLocked && Object.keys(editor.sessions).length === 0, then: () => {
                  check(!reply.editor.readOnly, "the text takes typing again")
                  key(Qt.Key_E, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "open again", until: () => reply.bodyLocked, then: () => reply.discardClicked() },
            { what: "Discard stops following the editor", until: () => !flow.replying && Object.keys(editor.sessions).length === 0, then: () => {
                  prefs.editorCommand = "sh -c 'sleep 1; printf \"From the editor\" > \"$0\"'"
              } },
            { what: "the next command is checked", until: () => editor.check.ok === true && editor.command.includes("From"),
              then: () => flow.newMessage() },
            { what: "a new message opens", until: () => sheet.opened, then: () => {
                  check(!sheet.plainText, "formatted by default")
                  sheet.bodyEditor.forceActiveFocus()
                  key(Qt.Key_B, Qt.ControlModifier)
                  type("bold")
                  key(Qt.Key_B, Qt.ControlModifier)
                  click(named("composeMore"))
              } },
            { what: "More in the sheet", until: () => !!named("writeInEditorItem"), then: () => click(named("writeInEditorItem")) },
            { what: "a formatted text asks first", until: () => ask()?.opened === true, then: () => {
                  const ask = test.ask()
                  check(ask.title === "Write in sh as plain text?", "its title: " + ask.title)
                  check(!!find(ask.contentItem, i => i.text === "sh edits plain text. This message loses its bold text. Hyperbox keeps the files you attached."),
                        "it says what plain text loses")
                  click(named("editorPlainCancel"))
              } },
            { what: "Cancel keeps the formats", until: () => !ask().visible && !sheet.plainText, then: () => {
                  check(Object.keys(editor.sessions).length === 0 && !sheet.bodyLocked, "no editor opened")
                  check(sheet.bodyEditor.format.html().includes("<b>bold</b>"), "the bold text stays")
                  sheet.bodyEditor.forceActiveFocus()
                  key(Qt.Key_E, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "Ctrl Shift E asks again", until: () => ask()?.opened === true, then: () => click(named("editorPlainConfirm")) },
            { what: "Write in sh goes to plain text and opens it", until: () => sheet.plainText && sheet.bodyLocked, then: () => {
                  check(sheetText() === "bold", "the text without its formats: " + sheetText())
                  check(sheet.sendButton.sendButton.tooltip === "Quit sh first", "the sheet's Send waits too")
              } },
            { what: "the sheet gets the saved text and unlocks", until: () => !sheet.bodyLocked && sheetText() === "From the editor", then: () => {
                  check(test.outbox.length === 0, "nothing is sent")
                  sheet.discardClicked()
                  prefs.editorEveryMessage = true
              } },
            { what: "the sheet closes", until: () => !sheet.visible, then: () => flow.newMessage() },
            { what: "Write every message opens a new message in the editor at once", until: () => sheet.opened && sheet.bodyLocked, then: () => {
                  check(sheet.plainText, "in plain text")
                  sheet.discardClicked()
              } },
            { what: "Discard stops it", until: () => !sheet.visible && Object.keys(editor.sessions).length === 0, then: () => {
                  check(test.outbox.length === 0, "still nothing sent")
                  flow.toast.close()
              } },
            { what: "the toast closes", until: () => !flow.toast.visible },
        ]
    }
}
