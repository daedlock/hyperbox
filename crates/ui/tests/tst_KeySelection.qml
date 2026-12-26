import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// A selection made with the keys in a text that nobody clicked yet, as in a new message: it stays
// when the focus leaves the text, so the link popover links the selected word and adds no second one.
Item {
    id: test
    width: 760
    height: 400
    readonly property bool busy: driver.busy

    function check(value, message) { if (!value) console.warn("key selection: " + message) }
    TestEvent { id: input }
    function key(k, modifiers) { input.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function type(text) { for (const c of text) key(c === "." ? Qt.Key_Period : Qt.Key_A + c.charCodeAt(0) - 97) }

    RichTextArea { id: area; width: 520; height: 200; padding: 8; wrapMode: TextEdit.Wrap }

    StepDriver {
        id: driver
        steps: [
            { what: "a word selected from its end", then: () => {
                  area.forceActiveFocus()
                  type("site")
                  for (let i = 0; i < 4; i++) key(Qt.Key_Left, Qt.ShiftModifier)
                  key(Qt.Key_K, Qt.ControlModifier)
              } },
            { what: "the link popover opens", until: () => area.linkEditor.item?.opened, then: () => {
                  check(area.selectedText === "site", "the selection stays under the popover: \"" + area.selectedText + "\"")
                  type("a.bb")
                  key(Qt.Key_Return)
              } },
            { what: "Enter applies the link", until: () => !area.linkEditor.item.visible && area.activeFocus, then: () => {
                  check(area.format.html() === "<p><a href=\"https://a.bb\">site</a></p>", "the word is the link, once: " + area.format.html())
              } }
        ]
    }
}
