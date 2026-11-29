import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// docs/adr/0015: every body is a page in the same frame. Plain text (the demo's "Flight change
// for Friday") and HTML mail (the weekly digest) both sit in the card's 18 px insets and fill
// the card. In a wide reader the thread column stops at 820 px (README).
Item {
    id: test
    readonly property bool busy: driver.busy

    width: 1280
    height: 800

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, type, match) {
        if (!item) return null
        if (item.toString().startsWith(type) && (!match || match(item))) return item
        for (const child of item.children) {
            const found = find(child, type, match)
            if (found) return found
        }
        return null
    }

    ThreadListModel { id: inbox }
    ThreadReader { id: plainReader }
    ThreadReader { id: htmlReader }
    Connections {
        target: inbox
        function onThreadCountChanged() {
            for (let i = 0; i < inbox.threadCount; i++) {
                const subject = inbox.data(inbox.index(i, 0), 0x0100 + 2)
                if (subject === "Flight change for Friday") plainReader.open(inbox.threadId(i))
                if (subject === "Your weekly digest") htmlReader.open(inbox.threadId(i))
            }
        }
    }
    function newest(messages) {
        const open = {}
        if (messages.length > 0) open[messages[messages.length - 1].id] = true
        return open
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        ReaderPane {
            toolbarVisible: false
            MessageStack {
                id: plainStack
                Layout.fillWidth: true
                reader: plainReader
                messages: plainReader.json.length > 0 ? JSON.parse(plainReader.json).messages : []
                openMessages: test.newest(messages)
            }
        }
        ReaderPane {
            toolbarVisible: false
            MessageStack {
                id: htmlStack
                Layout.fillWidth: true
                reader: htmlReader
                messages: htmlReader.json.length > 0 ? JSON.parse(htmlReader.json).messages : []
                openMessages: test.newest(messages)
            }
        }
    }

    // The body's left and right inset in its card.
    function insets(body, card) {
        const left = body.mapToItem(card, 0, 0).x
        return [left, card.width - left - body.width]
    }
    function checkPage(stack, plain, what) {
        const page = test.find(stack, "HtmlBody", b => b.visible && b.ready)
        test.check(page !== null && page.plain === plain, what + " shows as a page")
        const card = page ? test.find(stack, "MessageCard", c => test.find(c, "HtmlBody") === page) : null
        if (!page || !card) return
        const [left, right] = test.insets(page, card)
        test.check(Math.abs(left - 18) < 1 && Math.abs(right - 18) < 1,
            what + " sits in the card's padding: insets " + left + ", " + right)
        test.check(card.width === Theme.readerColumnMax,
            "the thread column stops at 820 px in a wide reader: " + card.width)
    }
    StepDriver {
        id: driver
        interval: 200
        timeout: 12000
        steps: [
            { what: "both pages load", until: () => {
                  const ready = s => test.find(s, "HtmlBody", b => b.visible && b.ready) !== null
                  return ready(plainStack) && ready(htmlStack)
              },
              then: () => {
                  test.checkPage(plainStack, true, "plain text")
                  test.checkPage(htmlStack, false, "HTML mail")
              } },
        ]
    }
}
