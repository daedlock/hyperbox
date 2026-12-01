import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Spell check in the real composer with the app's checker and the
// bundled en_US dictionary: More › Spelling lists the languages and remembers the choice, a
// misspelled word gets its line after the typing stops, a right click shows its corrections and
// one replaces it, More › Spelling › Off takes the lines away. The reply box has the checker too.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy
    readonly property var flow: shell.compose
    readonly property var sheet: flow.sheet
    readonly property var body: sheet.bodyEditor
    readonly property var spell: sheet.spellCheck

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
    function inWindow(match) { return find(test.Window.window.contentItem, match) ?? find(test.Window.window.overlay, match) }
    function named(name) { return inWindow(i => i.objectName === name) }
    function itemText(text) { return inWindow(i => i.text === text && i.triggered !== undefined) }
    function click(item) {
        check(!!item, "a control to click")
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function lines() { return spell.children.filter(c => c.fragmentShader !== undefined && c.start !== undefined && c.visible) }
    function words() {
        const out = []
        for (let i = 0; i < spell.misses.count; i++) out.push(spell.misses.get(i).word)
        return out
    }
    Settings { id: prefs; location: AppInfo.settingsFile; category: "compose" }

    AppShell { id: shell; anchors.fill: parent }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the inbox loads", until: () => shell.threads.threadCount !== 0 && !!shell.thread,
              then: () => flow.newMessage() },
            { what: "a new message opens", until: () => sheet.opened, then: () => {
                  check(sheet.spelling === Spelling && flow.replyEditor.spelling === Spelling, "the sheet and the reply box have the checker")
                  body.forceActiveFocus()
                  type("thanks for teh update ")
              } },
            { what: "the misspelled word gets its line", until: () => words().join() === "teh" && lines().length === 1, then: () => {
                  check(Spelling.language !== "" && JSON.parse(Spelling.languages).includes("en_US"), "a dictionary is loaded: " + Spelling.language + " of " + Spelling.languages)
                  click(test.named("composeMore"))
              } },
            { what: "More has Spelling", until: () => !!test.itemText("Spelling"), then: () => click(test.itemText("Spelling")) },
            { what: "Spelling lists the languages and Off", until: () => !!test.named("spellingOff") && !!test.named("spellingLanguage"), then: () => {
                  const english = test.inWindow(i => i.objectName === "spellingLanguage" && i.text === Qt.locale("en_US").nativeLanguageName)
                  check(!!english, "en_US is in the list by its name")
                  click(english)
              } },
            // Settings writes a change on a timer.
            { what: "the choice is remembered", until: () => Spelling.choice === "en_US" && Spelling.language === "en_US" && prefs.value("spelling") === "en_US", then: () => {
                  const at = body.getText(0, body.length).indexOf("teh")
                  const r = body.positionToRectangle(at + 1)
                  events.mouseClick(body, r.x + 1, r.y + r.height / 2, Qt.RightButton, Qt.NoModifier, -1)
              } },
            { what: "a right click shows its corrections", until: () => spell.menuLoader.item?.opened && !!test.itemText("the"), then: () => {
                  check(!!test.itemText("Add to dictionary") && !!test.itemText("Ignore"), "Add to dictionary and Ignore")
                  click(test.itemText("the"))
              } },
            { what: "the correction replaces the word", until: () => !spell.menuLoader.item.visible && spell.misses.count === 0, then: () => {
                  check(body.getText(0, body.length) === "thanks for the update ", "the text: " + body.getText(0, body.length))
                  type("recieved")
                  click(test.named("composeMore"))
              } },
            { what: "More › Spelling again", until: () => !!test.itemText("Spelling"), then: () => click(test.itemText("Spelling")) },
            { what: "Off", until: () => !!test.named("spellingOff"), then: () => click(test.named("spellingOff")) },
            { what: "spell check off draws no lines", until: () => Spelling.language === "" && Spelling.choice === "off" && prefs.value("spelling") === "off", then: () => {
                  check(lines().length === 0, "no lines while off")
                  sheet.discardClicked()
              } },
            { what: "the draft is discarded", until: () => !sheet.visible },
        ]
    }
}
