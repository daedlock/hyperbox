// env: VISUAL=
// env: EDITOR=sh -c 'true'
import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Settings › Advanced › Text editor (artboard Settings2Editor),
// with real clicks and keys: off, the group has its switch only; on, the Editor row and "Write
// every message". The status line follows the field: $EDITOR for an empty field (its placeholder
// too), a program that is not here, an open quote, a working command. Test opens the editor and
// says how it ended: it works, it closed at once (no wait), or it failed with a status.
Item {
    id: test
    width: 900
    height: 800
    readonly property bool busy: driver.busy

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const c of item.children ?? []) { const hit = find(c, match); if (hit) return hit }
        return null
    }
    function named(name) { return find(test, i => i.objectName === name) }
    function click(item) {
        check(!!item, "a control to click")
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function status() { return named("editorStatusText")?.text ?? "" }
    function field() { return named("editorCommandField") }
    function testButton() { return named("editorTestButton") }
    // Types `text` over the field's text, as a person does (textEdited, then the debounce).
    function typeCommand(text) {
        field().input.forceActiveFocus()
        field().input.selectAll()
        field().input.remove(0, field().input.length)
        field().input.insert(0, text)
        field().input.textEdited()
    }

    QtObject {
        id: advanced
        property bool textEditor: false
        property string editorCommand: ""
        property bool editorEveryMessage: false
    }
    ColumnLayout {
        anchors { fill: parent; margins: 24 }
        TextEditorSettings { id: group; advanced: advanced; Layout.fillWidth: true }
        Item { Layout.fillHeight: true }
    }

    StepDriver {
        id: driver
        timeout: 5000
        steps: [
            { what: "off: one row", until: () => !!named("textEditorSwitch"), then: () => {
                  check(!field() && !named("editorEverySwitch"), "no command and no every-message switch while off")
                  click(named("textEditorSwitch"))
              } },
            { what: "on: the empty field uses $EDITOR", until: () => advanced.textEditor && status() !== "", then: () => {
                  check(status() === "Empty: Hyperbox uses $EDITOR: sh.", "the status names $EDITOR: " + status())
                  check(field().placeholderText === "sh -c 'true', from $EDITOR", "the placeholder: " + field().placeholderText)
                  check(!!named("editorEverySwitch"), "the every-message switch shows")
                  check(testButton().enabled, "Test is on for a command that runs")
                  typeCommand("nvm-not-here")
              } },
            { what: "a missing program", until: () => status().startsWith("Hyperbox could not find"), then: () => {
                  check(status() === "Hyperbox could not find nvm-not-here on this computer. Type a command such as nvim or gedit.", status())
                  check(field().invalid && !testButton().enabled, "the field shows its error, and Test waits")
                  check(advanced.editorCommand === "nvm-not-here", "the command is stored at once")
                  check(named("editorEverySwitch").text === "Write every message in your editor", named("editorEverySwitch").text)
                  typeCommand("sh 'open")
              } },
            { what: "an open quote", until: () => status() === "Hyperbox could not read this command. Check its quotes.",
              then: () => typeCommand("sh -c 'sleep 0.3; printf ok > \"$0\"'") },
            { what: "a working command", until: () => status() === "sh", then: () => {
                  check(!field().invalid && testButton().enabled, "no error, Test is on")
                  check(named("editorEverySwitch").text === "Write every message in sh", "the switch names it")
                  click(testButton())
              } },
            { what: "Test waits for the editor", until: () => testButton().loading, then: () => {} },
            { what: "it works", until: () => status() === "sh opened and closed. It works.", then: () => {
                  check(!testButton().loading, "Test is done")
                  typeCommand("sh -c 'true'")
              } },
            { what: "an editor that ends at once is checked", until: () => status() === "sh" && testButton().enabled,
              then: () => click(testButton()) },
            { what: "it closed at once", until: () => status().startsWith("sh closed at once"), then: () => {
                  check(status() === "sh closed at once, so Hyperbox cannot tell when you are done. Add its wait flag.", status())
                  typeCommand("sh -c 'exit 3'")
              } },
            { what: "a failing editor is checked", until: () => status() === "sh" && testButton().enabled, then: () => click(testButton()) },
            { what: "it failed with its status", until: () => status() === "sh closed with an error (status 3).", then: () => {
                  click(named("editorEverySwitch"))
                  check(advanced.editorEveryMessage, "the every-message switch is stored")
                  click(named("textEditorSwitch"))
              } },
            { what: "off again: one row", until: () => !advanced.textEditor && !field() },
        ]
    }
}
