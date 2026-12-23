import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. AI in the signature window, with fake Claude Code tools only
// (`fake-ai/signature*`: only these folders are searched, so a real tool is never found or
// started). With AI on and no signature, the window looks in the sent mail (a fixture), then AI
// writes the first one under a skeleton: "Suggested by AI", its design in the list as "Made by
// AI". Try another gives the other design and Undo takes it back. Ctrl J opens Ideas with no row
// active; Down, Down and Enter ask for the second; the change shows "Changed by AI" with the
// request and marks what changed. A change that runs shows the request and Stop; Esc stops it and
// puts the words back. A tool that is not signed in says so, with Try again. Save, and the window
// opens again with no suggestion: AI never writes over a signature unasked.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function findBy(item, match) {
        if (!item) return null
        for (const c of item.children) {
            if (c.visible && match(c)) return c
            const found = findBy(c, match)
            if (found) return found
        }
        return null
    }
    // The sheet, then its popovers in the window's overlay.
    function named(name) { return findBy(win.contentItem, c => c.objectName === name) ?? findBy(win.parent, c => c.objectName === name) }
    function click(item) {
        check(item !== null && item !== undefined, "a control to click")
        if (!item) return
        Scroll.reveal(item)
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function accounts() { return JSON.parse(MailService.accountsJson) }
    function model() { return JSON.parse(win.editor.modelJson) }
    function fake(name) { return String(Qt.resolvedUrl("fake-ai/" + name)).replace(/^file:\/\//, "") }
    TestEvent { id: events }

    Main { id: main }
    QtObject { id: aiOn; property bool enabled: true; property string tool: ""; property string model: "" }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var win: main.signatureWindow
    readonly property string block: "-- \nLina Haddad\nHead of Design, Acme\n+1 555 0142\nacme.example.com"
    property var first: null
    property bool sawSkeleton: false
    Connections {
        target: test.win?.paper ?? null
        function onSkeletonChanged() { if (test.win.paper.skeleton) test.sawSkeleton = true }
    }

    StepDriver {
        id: driver
        windows: [main]
        timeout: 8000
        steps: [
            { what: "the inbox loads", until: () => test.shell !== null && main.visible && test.accounts().length > 0,
              then: () => {
                  test.first = test.accounts()[0]
                  // Made once and closed, so the seams are set before its search.
                  main.editSignature(test.first.id, test.first.tone, test.first.address, "")
                  test.win.leave()
                  test.win.ai = aiOn
                  test.win.editor.searchPath = test.fake("signature")
                  test.win.editor.uploadMode = "hold"
                  test.win.editor.sentFixture = JSON.stringify([0, 1, 2].map(i => "Hi,\n\nNote " + i + ".\n\nBest,\nLina\n\n" + test.block))
              } },
            { what: "closed", until: () => !test.win.visible,
              then: () => main.editSignature(test.first.id, test.first.tone, test.first.address, "") },
            // The label comes first; the page with its marks is drawn off the GUI thread.
            { what: "Suggested by AI, its name is a part to click",
              until: () => test.win.editor.aiLabel === "suggested" && test.win.paper.settled && test.win.paper.shownMarks.some(m => m.name === "name"),
              then: () => {
                  check(test.sawSkeleton, "a skeleton while AI writes")
                  check(test.model().design === "ai" && test.model().hasAi, "an AI design: " + test.model().design)
                  check(!!test.named("signatureDesign-ai"), "Made by AI in the design list")
                  check(test.win.editor.dirty, "Save is on")
                  test.win.editor.searchPath = test.fake("signature-split")
                  test.click(test.named("signatureTryAnother"))
              } },
            { what: "Try another", until: () => test.win.editor.aiPhase === "idle" && test.model().accent === "teal",
              then: () => test.click(test.named("signatureRowUndo")) },
            { what: "Undo takes it back", until: () => test.model().accent === "indigo",
              then: () => {
                  test.win.editor.searchPath = test.fake("signature")
                  test.win.contentItem.forceActiveFocus()
                  test.key(Qt.Key_J, Qt.ControlModifier)
              } },
            { what: "Ctrl J opens Ideas", until: () => test.win.activeBar.ideasOpen,
              then: () => {
                  check(test.win.activeBar.idea === -1, "no row active")
                  test.key(Qt.Key_Down)
                  test.key(Qt.Key_Down)
                  check(test.win.activeBar.idea === 1, "the second row: " + test.win.activeBar.idea)
                  test.key(Qt.Key_Return)
              } },
            { what: "Changed by AI, the changed parts are marked",
              until: () => test.win.editor.aiLabel === "changed" && test.win.paper.settled && test.win.editor.marked.split(" ").includes("name"),
              then: () => {
                  check(test.win.editor.aiAsked === "Use a softer colour", "the request: " + test.win.editor.aiAsked)
                  check(test.win.changedAsk === "Use a softer colour", "the row names it")
                  test.win.editor.searchPath = test.fake("signature-slow")
                  test.win.activeBar.focusField()
                  test.type("Make it more minimal")
                  test.key(Qt.Key_Return)
              } },
            { what: "a change runs", until: () => test.win.editor.aiPhase === "changing",
              then: () => {
                  check(!!test.named("signatureAiStop"), "Stop shows")
                  check(!test.win.inspector.enabled, "the inspector waits")
                  check(!test.named("signatureSave").enabled, "Save waits")
                  check(test.win.activeBar.prompt === "", "the field is empty while it runs")
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc stops it", until: () => test.win.editor.aiPhase === "idle",
              then: () => {
                  check(test.win.activeBar.prompt === "Make it more minimal", "the words come back: " + test.win.activeBar.prompt)
                  check(test.win.editor.aiLabel === "changed", "the row keeps the last change")
                  test.win.editor.searchPath = test.fake("signature-out")
                  test.click(test.named("signatureAiChange"))
              } },
            { what: "not signed in", until: () => test.win.editor.aiPhase === "error",
              then: () => {
                  check(test.win.editor.aiError === "Claude Code is not signed in. Sign in to it in a terminal, then try again.", test.win.editor.aiError)
                  test.click(test.named("signatureAiRetry"))
              } },
            { what: "Try again runs it again", until: () => test.win.editor.aiPhase === "error" && !!test.named("signatureAiRetry"),
              then: () => {
                  test.win.contentItem.forceActiveFocus()
                  test.key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "Ctrl Enter saves", until: () => !test.win.visible,
              then: () => main.editSignature(test.first.id, test.first.tone, test.first.address, "") },
            { what: "it opens again", until: () => test.win.visible && test.win.paper.settled && !test.win.editor.isNew,
              then: () => test.mark = Date.now() },
            { what: "a while", until: () => Date.now() - test.mark > 600,
              then: () => {
                  check(test.win.editor.aiPhase === "idle" && test.win.editor.aiLabel === "", "AI writes nothing unasked")
                  check(!!test.named("signatureSuggest"), "Suggest with AI is one click")
                  check(test.model().design === "ai", "the AI design was saved")
                  events.mouseMove(test.win.contentItem, 5, 5, -1, Qt.NoButton, Qt.NoModifier)
                  test.win.leave()
              } },
            { what: "the sheet closes", until: () => !test.win.visible },
        ]
    }
    property double mark: 0
}
