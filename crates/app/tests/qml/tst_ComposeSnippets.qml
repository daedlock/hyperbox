import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Snippets in the composer, on the demo engine, with real keys.
// ";" at the start of a word opens the list under the caret, filtered by what follows; Enter puts
// the snippet in place of ";" and the filter, with {first_name}, {name}, {email} and {date} filled
// from the message, and its subject when the message has none. An unknown variable stays as it is
// written, and the checks before a send name it. Ctrl ; opens the list with no ";"; ";" inside a
// word opens nothing; Esc closes the list and keeps the text, and the composer stays. The reply
// box has the same list.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var compose: shell.compose
    readonly property var sheet: compose.sheet
    readonly property var body: sheet.bodyEditor
    readonly property var picker: sheet.snippetPicker
    readonly property var reply: compose.replyEditor

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers = Qt.NoModifier) { events.keyClick(k, modifiers, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function text(edit) { return edit.getText(0, edit.length).replace(/[\u2028\u2029]/g, "\n") }
    readonly property string today: new Date().toLocaleDateString(Qt.locale(), Locale.LongFormat)

    QtObject { id: fakeWindow; signal closing(var close); function close() {} }
    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Component.onCompleted: {
        composeFile.setValue("snippets", JSON.stringify([
            { name: "Thanks", subject: "Thanks, {first_name}", text: "Hi {first_name}",
              html: "<p>Hi {first_name} ({email}), thanks for {company}. {date}</p>" },
            { name: "Intro", subject: "", text: "Meet {name}", html: "<p>Meet <b>{name}</b></p>" },
        ]))
        shell.compose.window = fakeWindow
    }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 5000
        steps: [
            { what: "the inbox shows", until: () => shell.thread !== null, then: () => key(Qt.Key_C) },
            { what: "C opens a new message", until: () => sheet.opened && sheet.toInput.activeFocus,
              then: () => {
                  check(compose.snippets.length === 2, "the composer read the snippets")
                  type("Lina Haddad <lina@example.com>,")
              } },
            { what: "Lina is in To", until: () => compose.sheetState.recipients.length === 1,
              then: () => {
                  body.forceActiveFocus()
                  type("Hello x;")
                  check(!picker.opened, "\";\" inside a word opens nothing")
                  type(" ;th")
              } },
            { what: "\";\" at a word start opens the list, filtered", until: () => picker.opened,
              then: () => {
                  check(picker.query === "th" && picker.matches.length === 1 && compose.snippets[picker.matches[0]].name === "Thanks",
                        "Thanks matches \"th\", got " + picker.query + " / " + picker.matches)
                  key(Qt.Key_Return)
              } },
            { what: "Enter puts it in with its variables", until: () => !picker.visible && text(body).includes("Hi Lina"),
              then: () => {
                  check(text(body) === "Hello x; Hi Lina (lina@example.com), thanks for {company}. " + test.today,
                        "the filled snippet in place of \";th\", got " + JSON.stringify(text(body)))
                  check(sheet.subject === "Thanks, Lina", "the subject of an empty message, got " + sheet.subject)
                  check(body.activeFocus, "the focus stays in the text")
                  key(Qt.Key_Semicolon, Qt.ControlModifier)
              } },
            { what: "Ctrl ; opens the list with no \";\"", until: () => picker.opened,
              then: () => {
                  check(picker.matches.length === 2, "every snippet")
                  type("int")
                  check(picker.matches.length === 1, "filtered by what is typed after it")
                  key(Qt.Key_Tab)
              } },
            { what: "Tab puts it in", until: () => !picker.visible && text(body).endsWith("Meet Lina Haddad"),
              then: () => {
                  check(!text(body).includes("int"), "the filter goes")
                  check(body.format.html().includes("<b>Lina Haddad</b>"), "the snippet keeps its formats, got " + body.format.html())
                  check(sheet.subject === "Thanks, Lina", "a subject the message has stays")
                  type(" ;zz")
              } },
            { what: "a filter with no match says so", until: () => picker.opened,
              then: () => {
                  check(picker.matches.length === 0, "nothing matches")
                  key(Qt.Key_Escape)
              } },
            { what: "Esc closes the list and keeps the text", until: () => !picker.visible,
              then: () => {
                  check(sheet.opened && text(body).endsWith(";zz"), "the sheet stays with the typed text")
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "the checks before a send name the placeholder", until: () => compose.sendCheck.opened,
              then: () => {
                  const details = compose.sendCheck.details
                  check(details.includes("A placeholder is still in the text: {company}"), "the placeholder, got " + JSON.stringify(details))
                  compose.sendCheck.reject()
              } },
            { what: "Go back", until: () => !compose.sendCheck.visible,
              then: () => sheet.discardClicked() },
            { what: "discarded", until: () => !sheet.visible,
              then: () => {
                  compose.toast.close()
                  shell.listPane.listView.forceActiveFocus()
                  key(Qt.Key_R)
              } },
            { what: "a reply", until: () => compose.replying && reply.editor.activeFocus,
              then: () => key(Qt.Key_Semicolon, Qt.ControlModifier) },
            { what: "Ctrl ; opens the reply box's list", until: () => reply.snippetPicker.opened,
              then: () => key(Qt.Key_Escape) },
            { what: "Esc closes only the list", until: () => !reply.snippetPicker.visible,
              then: () => {
                  check(compose.replying, "the reply stays open")
                  reply.discardClicked()
              } },
            { what: "done", until: () => !compose.replying,
              then: () => {
                  compose.toast.close()
                  composeFile.setValue("snippets", "[]")
              } },
        ]
    }
}
