import QtCore
import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Settings › Compose › Snippets with real clicks and keys: the
// list shows the snippets of the settings file; Add a snippet opens its editor; Save with no name says why and stays; a name, a formatted text and a
// subject save it to the settings file, where the composer reads it; the pencil edits it and the
// trash deletes it.
Item {
    id: test
    width: 900
    height: 800
    readonly property bool busy: driver.busy
    readonly property var group: loader.item
    readonly property var editor: group?.editor ?? null
    function stored() { return JSON.parse(String(composeFile.value("snippets", "[]"))) }

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers = Qt.NoModifier) { events.keyClick(k, modifiers, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function click(item) {
        check(!!item, "a control to click")
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function find(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    function named(name) { return find(group, c => c.objectName === name && c.visible) }
    function rows() {
        const out = []
        const walk = item => { for (const c of item.children) { if (c.objectName === "snippetRow" && c.visible) out.push(c); walk(c) } }
        walk(group)
        return out
    }
    function save() { return find(editor.contentItem ?? editor, c => c.visible && c.text === "Save" && c.clicked !== undefined) }

    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Rectangle { anchors.fill: parent; color: Theme.surface }
    Loader {
        id: loader
        active: false
        width: 640
        x: 40; y: 20
        sourceComponent: SnippetSettings {}
    }
    Component.onCompleted: {
        composeFile.setValue("snippets", JSON.stringify([{ name: "Old", subject: "", html: "<p>Old text</p>", text: "Old text" }]))
        loader.active = true
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the stored snippet shows", until: () => group !== null && test.rows().length === 1,
              then: () => {
                  check(test.rows()[0].title === "Old" && test.rows()[0].description === "Old text", "its name and text")
                  test.click(test.find(test.rows()[0], c => c.objectName === "removeSnippet"))
              } },
            { what: "the trash deletes it; the list shows Add a snippet", until: () => test.rows().length === 0 && test.stored().length === 0,
              then: () => test.click(test.named("addSnippet")) },
            { what: "the editor opens on Name", until: () => editor.opened && editor.nameField.input.activeFocus,
              then: () => test.click(test.save()) },
            { what: "Save with no name says why", until: () => editor.nameField.error !== "",
              then: () => {
                  check(editor.visible && test.stored().length === 0, "it stays open and saves nothing")
                  type("Thanks")
                  editor.body.forceActiveFocus()
                  type("Hi {first_name}, ")
                  key(Qt.Key_B, Qt.ControlModifier)
                  type("thanks")
                  editor.subjectField.input.forceActiveFocus()
                  type("Thank you")
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "Ctrl Enter saves it to the settings file", until: () => !editor.visible && test.stored().length === 1,
              then: () => {
                  const s = test.stored()[0]
                  check(s.name === "Thanks" && s.subject === "Thank you" && s.text === "Hi {first_name}, thanks", "name, subject, text: " + JSON.stringify(s))
                  check(s.html.includes("<b>thanks</b>") || s.html.includes("font-weight"), "the text keeps its bold, got " + s.html)
                  check(test.rows().length === 1 && test.rows()[0].title === "Thanks" && test.rows()[0].description === "Thank you", "a row with its name and subject")
                  test.click(test.find(test.rows()[0], c => c.objectName === "editSnippet"))
              } },
            { what: "the pencil opens it with its fields", until: () => editor.opened,
              then: () => {
                  check(editor.nameField.text === "Thanks" && editor.subjectField.text === "Thank you", "its name and subject")
                  check(editor.body.getText(0, editor.body.length) === "Hi {first_name}, thanks", "its text")
                  editor.nameField.text = "Thanks a lot"
                  editor.subjectField.text = ""
                  test.click(test.save())
              } },
            { what: "the change is saved", until: () => !editor.visible && test.stored()[0]?.name === "Thanks a lot",
              then: () => {
                  check(test.stored().length === 1, "still one snippet")
                  check(test.rows()[0].description === "Hi {first_name}, thanks", "with no subject, the row shows its text")
                  test.click(test.find(test.rows()[0], c => c.objectName === "removeSnippet"))
              } },
            { what: "the trash deletes it", until: () => test.stored().length === 0 && test.rows().length === 0 },
        ]
    }
}
