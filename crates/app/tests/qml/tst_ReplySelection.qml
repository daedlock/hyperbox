import QtQuick
import QtTest
import QtWebEngine
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Quote only the selected text (as Apple Mail does), on the demo
// engine with its real mail pages and real keys. Text selected in the newest message's page (the
// plain-text page of "Flight change for Friday", then the HTML receipt) and R: the reply's quote is
// "On …, X wrote:" over that text alone, in the text, with the caret above it. With no selection,
// R opens the usual folded quote.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var compose: shell.compose
    readonly property var reply: compose.replyEditor
    readonly property var editor: reply.editor
    property string selected
    property bool cleared: false

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers = Qt.NoModifier) { events.keyClick(k, modifiers, -1) }
    function text(edit) { return edit.getText(0, edit.length).replace(/[\u2028\u2029]/g, "\n") }
    function find(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    // The newest message's page, once it shows.
    function body() {
        const card = find(shell, i => i.messageStackCard === true && i.messageId === compose.message)
        const b = card?.bodyItem ?? null
        return b && b.ready && b.page ? b : null
    }
    // Selects up to 30 characters of the page's first text (a word start to a word end).
    function select() {
        body().page.runJavaScript(`(() => {
            const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
            let node
            while ((node = walk.nextNode()) && node.textContent.trim().split(/\\s+/).length < 4) {}
            const words = node.textContent.match(/\\S+\\s+\\S+\\s+\\S+/)
            const range = document.createRange()
            range.setStart(node, words.index)
            range.setEnd(node, words.index + words[0].length)
            getSelection().removeAllRanges()
            getSelection().addRange(range)
            return String(getSelection())
        })()`, WebEngineScript.ApplicationWorld, text => test.selected = String(text ?? ""))
    }
    function clear() {
        body().page.runJavaScript("getSelection().removeAllRanges(); true", WebEngineScript.ApplicationWorld, () => test.cleared = true)
    }
    function receiptRow() {
        for (let i = 0; i < shell.threads.threadCount; i++)
            if (shell.threads.data(shell.threads.index(i, 0), 0x0102) === "Your receipt from Fly.io") return i
        return -1
    }
    function quotesSelection() {
        const t = text(editor)
        const at = t.indexOf(" wrote:\n")
        check(t.startsWith("\n\nOn ") && at > 0, "an empty line, then the attribution line, got " + JSON.stringify(t.slice(0, 80)))
        check(t.slice(at + 8).replace(/\s+/g, " ") === test.selected.trim().replace(/\s+/g, " "),
              "only the selection is quoted: " + JSON.stringify(t.slice(at + 8)) + " against " + JSON.stringify(test.selected))
        check(editor.format.quoteBars.length === 1 && !reply.quoteFolded, "in a quote block, with nothing folded")
        check(editor.cursorPosition === 0, "the caret above the quote, got " + editor.cursorPosition)
    }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the plain-text mail's page shows", until: () => shell.thread?.subject === "Flight change for Friday" && test.body() !== null,
              then: () => {
                  check(test.body().plain, "the newest message of the first thread is a plain-text page")
                  test.select()
              } },
            { what: "three words are selected", until: () => test.selected !== "",
              then: () => {
                  shell.listPane.listView.forceActiveFocus()
                  key(Qt.Key_R)
              } },
            { what: "R quotes the selection only", until: () => compose.replying && compose.replyState.quoteInText,
              then: () => {
                  test.quotesSelection()
                  check(compose.replyState.kind === "reply", "a reply")
                  reply.discardClicked()
              } },
            { what: "discarded", until: () => !compose.replying,
              then: () => {
                  compose.toast.close()
                  test.clear()
              } },
            { what: "nothing selected", until: () => test.cleared,
              then: () => {
                  shell.listPane.listView.forceActiveFocus()
                  key(Qt.Key_R)
              } },
            { what: "R with no selection folds the whole quote", until: () => compose.replying && driver.waited > 400,
              then: () => {
                  check(!compose.replyState.quoteInText && reply.quoteFolded, "the usual folded quote")
                  check(test.text(editor) === "", "nothing in the text")
                  reply.discardClicked()
              } },
            { what: "the receipt is listed", until: () => !compose.replying && test.receiptRow() >= 0,
              then: () => {
                  compose.toast.close()
                  test.selected = ""
                  shell.listPane.currentIndex = test.receiptRow()
              } },
            { what: "the HTML receipt's page shows", until: () => shell.thread?.subject === "Your receipt from Fly.io" && test.body() !== null,
              then: () => {
                  check(!test.body().plain, "the receipt is an HTML page")
                  test.select()
              } },
            { what: "its words are selected", until: () => test.selected !== "",
              then: () => {
                  shell.listPane.listView.forceActiveFocus()
                  key(Qt.Key_R)
              } },
            { what: "R quotes the HTML selection only", until: () => compose.replying && compose.replyState.quoteInText,
              then: () => {
                  test.quotesSelection()
                  reply.discardClicked()
              } },
            { what: "done", until: () => !compose.replying, then: () => compose.toast.close() },
        ]
    }
}
