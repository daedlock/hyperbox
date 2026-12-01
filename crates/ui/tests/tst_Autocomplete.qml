import QtQuick
import QtQuick.Templates as T
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. Autocomplete in the ComposeSheet's To, with real keys and
// the pointer: typing shows people, 44 px each, with the typed text marked in the name and the
// address and the account's mark; the first is the keyboard's option (the tick); a pointer on
// another only fills it and does not move the keyboard's option; a click picks it
// (suggestionAccepted), and the focus stays in To. Two typed words are marked on their own,
// without case and accents, and a person without a name shows the address once.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function same(a, b) {
        return Qt.colorEqual(a, b)
    }
    function all(item, pred, out) {
        if (pred(item)) out.push(item)
        for (const child of item.children) all(child, pred, out)
        return out
    }
    function options() {
        return all(test.T.Overlay.overlay, i => i.address !== undefined && i.query !== undefined && i.visible, [])
            .sort((a, b) => a.y - b.y)
    }
    function key(k) {
        events.keyClick(k, Qt.NoModifier, -1)
    }
    TestEvent { id: events }

    property var log: []

    ComposeSheet {
        id: sheet
        onSuggestionAccepted: index => test.log.push(index)
        onRecipientTextChanged: suggestions = recipientText === "" ? []
            : recipientText.startsWith("om") ? [
                { label: "Omar Farouk", address: "omar@farouk.co", account: 2 },
                { label: "Omar Said", address: "omar.said@north.example", account: 1 },
                { label: "Rania Omran", address: "rania@omran.studio", account: 3 }]
            // As the Composer gives them: a hint, or no name and no hint.
            : [{ label: "José Smith", hint: "jose@smith.example", name: "José Smith", email: "jose@smith.example" },
               { label: "olga@example.net", hint: "", name: "", email: "olga@example.net" }]
    }

    Component.onCompleted: sheet.open()

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the sheet opens", until: () => sheet.opened && sheet.toInput.activeFocus,
              then: () => {
                  events.keyClickChar("o", Qt.NoModifier, -1)
                  events.keyClickChar("m", Qt.NoModifier, -1)
              } },
            { what: "the list opens", until: () => test.options().length === 3,
              then: () => {
                  const [first, second, third] = test.options()
                  check(first.height === 44 && first.person, "a person is a 44 px option")
                  check(first.current && same(first.background.color, Theme.surfaceRaisedSelected) && first.background.children[0].visible, "the first is the keyboard's option, with the tick")
                  const marks = test.all(third, i => i.modelData !== undefined && i.modelData.match === true, [])
                  check(marks.length === 2, "the typed text is marked in the name and the address; got " + marks.length)
                  check(test.all(third, i => i.tone === 3 && i.visible, []).length === 1, "the account's mark shows")
                  events.mouseMove(second, 40, 22, -1, Qt.NoButton, Qt.NoModifier)
              } },
            { what: "the pointer is on the second", until: () => test.options()[1].hovered,
              then: () => {
                  const [first, second] = test.options()
                  check(sheet.activeSuggestion === 0 && first.current, "a pointer does not move the keyboard's option")
                  check(same(second.background.color, Theme.surfaceRaisedHover) && !second.background.children[0].visible, "the pointer's option only fills")
                  const third = test.options()[2]
                  events.mouseClick(third, 40, 22, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click picks the third", until: () => test.log.length > 0,
              then: () => {
                  check(test.log.join() === "2", "suggestionAccepted(2); got " + test.log)
                  check(sheet.toInput.activeFocus, "the focus stays in To")
                  key(Qt.Key_Backspace)
                  key(Qt.Key_Backspace)
              } },
            { what: "the list closes with no text", until: () => test.options().length === 0,
              then: () => "jo sm".split("").forEach(c => events.keyClickChar(c, Qt.NoModifier, -1)) },
            { what: "two words list the people", until: () => test.options().length === 2 && sheet.recipientText === "jo sm",
              then: () => {
                  const [jose, olga] = test.options()
                  const marks = test.all(jose, i => i.modelData !== undefined && i.modelData.match === true, [])
                  check(marks.map(m => m.modelData.text).join() === "Jo,Sm,jo,sm",
                        "each word is marked on its own, without case and accents; got " + marks.map(m => m.modelData.text))
                  check(olga.person && olga.height === 44, "a person without a name is a 44 px person")
                  const lines = test.all(olga, i => i.parts !== undefined && i.visible, [])
                  check(lines.length === 1 && lines[0].text === "olga@example.net", "its address shows once; got " + lines.length)
                  sheet.close()
              } },
            { what: "the sheet closes", until: () => !sheet.visible },
        ]
    }
}
