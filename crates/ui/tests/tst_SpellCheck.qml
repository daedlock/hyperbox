import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Spell check in the composer's editor with a fake checker: the lines under misspelled words and
// where they sit, the word being typed, lines that follow an edit before the next check, the right
// click menu (a correction, Ignore, Add to dictionary), Shift F10 at the caret, quote blocks and
// the attribution line over one, and spell check off.
Item {
    id: test
    width: 640
    height: 420
    readonly property bool busy: driver.busy
    function check(value, message) { if (!value) console.warn("spell check: " + message) }
    TestEvent { id: input }
    function key(k, modifiers) { input.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function type(text) {
        for (const c of text) {
            if (c === " ") key(Qt.Key_Space)
            else key(Qt.Key_A + c.toLowerCase().charCodeAt(0) - 97, c === c.toLowerCase() ? Qt.NoModifier : Qt.ShiftModifier)
        }
    }
    // The drawn lines, by start position.
    function lines() {
        return spell.children.filter(c => c.fragmentShader !== undefined && c.start !== undefined)
            .sort((a, b) => a.start - b.start)
    }
    function shown() { return lines().filter(l => l.visible).map(l => area.getText(l.start, l.end)) }
    function misses() {
        const out = []
        for (let i = 0; i < spell.misses.count; i++) out.push(spell.misses.get(i).word)
        return out
    }
    function wordPoint(word) {
        const at = area.getText(0, area.length).indexOf(word)
        const from = area.positionToRectangle(at + 1)
        return { x: from.x + 1, y: from.y + from.height / 2 }
    }
    function rightClick(word) {
        const p = wordPoint(word)
        input.mouseClick(area, p.x, p.y, Qt.RightButton, Qt.NoModifier, -1)
    }
    function menu() { return spell.menuLoader.item }
    function menuItem(text) {
        const m = menu()
        for (let i = 0; i < m.count; i++) {
            const item = m.itemAt(i)
            if (item && item.text === text && item.visible) return item
        }
        return null
    }
    function choose(text) {
        const item = menuItem(text)
        check(!!item, "the menu has " + text)
        if (item) input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }

    // The app's checker, faked: a word list, answers after the event loop turns, as a worker's do.
    QtObject {
        id: engine
        property string language: "en_US"
        property var known: ["a", "thanks", "for", "the", "update", "received", "it", "today", "quoted", "note"]
        property int last: 0
        property var asked: []
        signal checked(int request, string misses)
        signal suggested(int request, string words)
        signal wordsChanged()
        function check(text, ignoredJson) {
            const request = ++last
            const ignored = JSON.parse(ignoredJson)
            const out = []
            const word = /[A-Za-z]+/g
            // As the app's: "> " lines of plain text are quotes.
            text = text.split("\n").map(line => line.startsWith(">") ? " ".repeat(line.length) : line).join("\n")
            let m
            while ((m = word.exec(text)) !== null) {
                if (!known.includes(m[0].toLowerCase()) && !ignored.includes(m[0]))
                    out.push([m.index, m.index + m[0].length, m[0]])
            }
            Qt.callLater(() => checked(request, JSON.stringify(out)))
            return request
        }
        function suggest(word) {
            const request = ++last
            asked.push(word)
            Qt.callLater(() => suggested(request, JSON.stringify(word === "teh" ? ["the", "tech", "ten"] : [])))
            return request
        }
        function addWord(word) {
            known = known.concat([word.toLowerCase()])
            Qt.callLater(wordsChanged)
        }
    }

    RichTextArea {
        id: area
        x: 20; y: 20
        width: 520
        height: 200
        padding: 8
        wrapMode: TextEdit.Wrap
        font.family: Theme.text.body.font.family
        font.pixelSize: Theme.text.body.font.pixelSize
        color: Theme.fg
        SpellCheck { id: spell; editor: area; engine: engine }
    }

    StepDriver {
        id: driver
        interval: 30
        steps: [
            { what: "a loaded text is checked", then: () => {
                  area.forceActiveFocus()
                  area.load("", "Thanks for teh update")
              } },
            { what: "a line under the misspelled word only", until: () => spell.misses.count === 1 && lines().length === 1, then: () => {
                  check(shown().join() === "teh", "one line, under teh: " + shown())
                  const line = lines()[0]
                  const from = area.positionToRectangle(11), to = area.positionToRectangle(14)
                  check(line.x === from.x && Math.abs(line.x + line.width - to.x) < 0.5, "the line spans the word: " + line.x + " " + line.width)
                  check(line.y >= from.y + from.height - 3 && line.y <= from.y + from.height, "the line sits at the word's foot: " + line.y)
                  check(Qt.colorEqual(line.color, Theme.danger), "the line is in danger")
                  area.cursorPosition = area.length
                  type(" recieved")
              } },
            { what: "the word being typed has no line", until: () => misses().includes("recieved"), then: () => {
                  check(shown().join() === "teh", "recieved has no line while the caret is in it: " + shown())
                  type(" ")
                  check(shown().join() === "teh,recieved", "the line shows when the caret leaves the word: " + shown())
                  // Typing before the misspelled words moves their lines at once, before the next check.
                  area.cursorPosition = 0
                  type("a ")
                  check(spell.misses.get(0).start === 13 && shown().join() === "teh,recieved", "the lines follow the edit: " + spell.misses.get(0).start + " " + shown())
              } },
            { what: "a right click on a word opens its corrections", then: () => {
                  rightClick("teh")
              } },
            { what: "a correction replaces the word", until: () => menu()?.opened, then: () => {
                  check(engine.asked.join() === "teh", "the checker was asked for teh")
                  check(menuItem("the") && menuItem("tech") && menuItem("Add to dictionary") && menuItem("Ignore"), "corrections, Add and Ignore")
                  choose("the")
              } },
            { what: "the corrected word has no line", until: () => !menu().visible && !misses().includes("teh"), then: () => {
                  check(area.getText(0, area.length) === "a Thanks for the update recieved ", "the word is replaced: " + area.getText(0, area.length))
                  check(area.activeFocus, "the focus is back in the text")
                  rightClick("recieved")
              } },
            { what: "a word with no corrections says so", until: () => menu().opened, then: () => {
                  check(menuItem("No suggestions"), "No suggestions")
                  choose("Ignore")
              } },
            { what: "Ignore takes the word for this message", until: () => !menu().visible, then: () => {
                  check(!misses().includes("recieved") && spell.ignored.join() === "recieved", "recieved is ignored: " + misses())
                  area.cursorPosition = area.length
                  type("recieved zorp")
              } },
            { what: "an ignored word stays without a line after the next check", until: () => misses().includes("zorp"), then: () => {
                  check(!misses().includes("recieved"), "recieved stays ignored: " + misses())
                  type(" ")
                  rightClick("zorp")
              } },
            { what: "Add to dictionary", until: () => menu().opened, then: () => choose("Add to dictionary") },
            { what: "an added word is correct", until: () => !menu().visible && !misses().includes("zorp"), then: () => {
                  check(engine.known.includes("zorp"), "the checker got the word")
                  type("blarg ")
              } },
            { what: "Shift F10 at the caret opens the menu from the keyboard", until: () => misses().includes("blarg"), then: () => {
                  area.cursorPosition = area.getText(0, area.length).indexOf("blarg") + 2
                  key(Qt.Key_F10, Qt.ShiftModifier)
              } },
            { what: "the keyboard menu is under the word", until: () => menu().opened, then: () => {
                  check(menu().currentIndex >= 0, "an item is current")
                  key(Qt.Key_Escape)
              } },
            { what: "quote blocks are not checked", until: () => !menu().visible, then: () => {
                  area.load("", "Zzq note\nquoted Qqz")
                  area.cursorPosition = area.length
                  area.format.toggleQuote()
                  area.cursorPosition = 0
              } },
            { what: "only the word outside the quote has a line", until: () => misses().join() === "Zzq", then: () => {
                  // An unfolded quote: the attribution line's names are not checked; a line that
                  // ends with a colon over no quote is.
                  area.load("<p>Zzq note</p><p>On Tue, Lina Haddad wrote:</p><blockquote><p>quoted Qqz</p></blockquote>"
                      + "<p>Note Kxk:</p><p>it</p>", "")
                  area.cursorPosition = 0
              } },
            { what: "the attribution line over a quote is not checked", until: () => misses().join() === "Zzq,Kxk", then: () => {
                  check(!misses().includes("Lina") && !misses().includes("Haddad"), "the names in the attribution: " + misses())
                  area.plainText = true
                  area.load("", "Zzq note\nOn Tue, Lina Haddad wrote:\n> quoted Qqz\nNote Kxk:\nit")
                  area.cursorPosition = 0
              } },
            { what: "nor in plain text over \"> \" lines", until: () => misses().join() === "Zzq,Kxk", then: () => {
                  area.plainText = false
                  engine.language = ""
              } },
            { what: "spell check off draws nothing", until: () => spell.misses.count === 0, then: () => {
                  check(lines().every(l => !l.visible), "no lines while off")
                  check(!spell.openAt(1, null), "no menu while off")
              } },
        ]
    }
}
