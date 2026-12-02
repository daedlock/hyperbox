import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Spell check in the new message sheet of the demo mail, one state per run:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/ComposerSpelling.qml <dir>/<state>-dark-1440x900.png 1440 900
// state: lines (misspelled words underlined, one in a quote block that is not) | menu (a right
// click on "teh": its corrections, Add to dictionary, Ignore) | speed (a draft of 5,000 words:
// prints the time the GUI thread spends to ask for a check and the time until the answer).
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "")
        .match(/^(lines|menu|speed)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    readonly property string sample: "<p>Hi Lina,</p><p style=\"-qt-paragraph-type:empty;\"><br></p>"
        + "<p>Thanks for teh update. I recieved the plan and will send my notes by <b>Friday</b>, "
        + "see https://example.com/plan or mail lina@example.com.</p>"
        + "<blockquote><p>The gate can chnage on the day.</p></blockquote>"
        + "<p>Hossam</p>"
    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Settings { id: placement; location: AppInfo.settingsFile; category: "window" }
    Settings { id: compose; location: AppInfo.settingsFile; category: "compose" }
    Component.onCompleted: {
        look.setValue("mode", test.parts[2])
        look.setValue("theme", "hyperbox")
        placement.setValue("normalBounds", Qt.rect(0, 0, Number(test.parts[3]), Number(test.parts[4])))
        placement.setValue("maximized", false)
        compose.setValue("spelling", "en_US")
        look.sync()
        loader.active = true
    }
    Loader { id: loader; active: false; sourceComponent: Main { width: Number(test.parts[3]); height: Number(test.parts[4]) } }
    readonly property var main: loader.item
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const c of item.children ?? []) { const hit = find(c, match); if (hit) return hit }
        return null
    }
    function shell() { return find(main.contentItem, i => i.compose !== undefined && i.go !== undefined) }
    function sheet() { return shell().compose.sheet }
    TestEvent { id: input }
    property double mark: 0
    property int request: -1
    property double asked: 0
    property double answered: 0
    property var found: []
    Connections {
        target: Spelling
        function onChecked(request, misses) {
            if (request !== test.request) return
            test.answered = Date.now()
            test.found = JSON.parse(misses)
        }
    }
    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 20000
        steps: [
            { what: "the window is open", until: () => !!test.main && test.main.visible,
              then: () => {
                  test.main.width = Number(test.parts[3])
                  test.main.height = Number(test.parts[4])
              } },
            { what: "the mail is there", until: () => !!test.shell() && !!test.shell().thread,
              then: () => test.shell().compose.newMessage() },
            { what: "the sheet is open", until: () => test.sheet().opened, then: () => {
                  const flow = test.shell().compose
                  flow.editRecipients(false, [{ name: "Lina Haddad", email: "lina@example.com", invalid: false }], "to")
                  test.sheet().subject = "Friday plan"
                  const editor = test.sheet().bodyEditor
                  editor.forceActiveFocus()
                  if (test.state === "speed") {
                      const sentence = "Thanks for the update about the quarterly report, I recieved it yesterday and will send my notes by Friday afternoon if that works for teh team."
                      editor.load("", Array.from({ length: 200 }, (_, i) => sentence + " Paragraph " + i + ".").join("\n"))
                  } else {
                      editor.load(test.sample, "")
                  }
                  editor.cursorPosition = 0
              } },
            { what: "the words are checked", until: () => test.sheet().spellCheck.misses.count > 0, then: () => {
                  const editor = test.sheet().bodyEditor
                  if (test.state === "speed") {
                      const words = editor.getText(0, editor.length).split(/\s+/).length
                      // Every paragraph changed, so none has a result from the last check.
                      const start = Date.now()
                      for (let i = 0; i < 9; i++) editor.getText(0, editor.length)
                      test.request = Spelling.check(editor.getText(0, editor.length).replace(/Paragraph/g, "Section"), "[]")
                      const gui = (Date.now() - start) / 10
                      test.asked = Date.now()
                      console.warn("speed: " + words + " words; GUI thread " + gui.toFixed(2) + " ms to ask (the text and the call, mean of 10)")
                  } else if (test.state === "menu") {
                      const at = editor.getText(0, editor.length).indexOf("teh")
                      const r = editor.positionToRectangle(at + 1)
                      input.mouseClick(editor, r.x + 1, r.y + r.height / 2, Qt.RightButton, Qt.NoModifier, -1)
                  }
                  test.mark = Date.now()
              } },
            { what: "settled", until: () => Date.now() - test.mark > 900 && (test.state !== "menu" || test.sheet().spellCheck.menuLoader.item?.opened)
                  && (test.state !== "speed" || test.answered > 0),
              then: () => {
                  if (test.state === "speed") {
                      // The GUI thread's part of an answer: the lines' model and their places. New
                      // lines are made 25 at a time; an answer that changes nothing is one pass.
                      const spell = test.sheet().spellCheck
                      spell.apply([])
                      let start = Date.now()
                      spell.apply(test.found)
                      const first = Date.now() - start
                      start = Date.now()
                      while (spell.misses.count < test.found.length) spell.applyRows()
                      const rest = Date.now() - start
                      start = Date.now()
                      spell.apply(test.found)
                      console.warn("speed: answer after " + (test.answered - test.asked) + " ms; " + test.found.length
                          + " misspelled words: the first 25 lines in " + first + " ms, all " + (first + rest)
                          + " ms over " + Math.ceil(test.found.length / 25) + " turns of the event loop; the same answer again in "
                          + (Date.now() - start) + " ms")
                  }
                  test.main.contentItem.grabToImage(r => { r.saveToFile(test.args[2]); Qt.quit() })
              } }
        ]
    }
}
