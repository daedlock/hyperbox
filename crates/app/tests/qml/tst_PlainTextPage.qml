import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// docs/adr/0015: a plain-text mail (the demo's "Flight change for Friday") is a page as Geary
// makes it: one div.plaintext that keeps the sender's lines (break-spaces), in the app's Geist
// at the Theme body size and line height. Read back from the page and compared with the card's
// type style.
Item {
    id: test
    readonly property bool busy: driver.busy
    property bool readBack: false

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
    function webView(item) {
        if (item.fitScale !== undefined) return item
        for (const child of item.children) {
            const web = webView(child)
            if (web) return web
        }
        return null
    }

    ThreadListModel { id: inbox }
    ThreadReader { id: reader }
    Connections {
        target: inbox
        function onThreadCountChanged() {
            for (let i = 0; i < inbox.threadCount; i++)
                if (inbox.data(inbox.index(i, 0), 0x0100 + 2) === "Flight change for Friday") reader.open(inbox.threadId(i))
        }
    }
    ReaderPane {
        anchors.fill: parent
        toolbarVisible: false
        MessageStack {
            id: stack
            Layout.fillWidth: true
            reader: reader
            messages: reader.json.length > 0 ? JSON.parse(reader.json).messages : []
            openMessages: {
                const open = {}
                if (messages.length > 0) open[messages[messages.length - 1].id] = true
                return open
            }
        }
    }

    readonly property string sample: "Still want me to book the"
    // The same line in the card's body style.
    TextMetrics {
        id: plain
        font.family: Theme.text.body.font.family
        font.pixelSize: Theme.text.body.font.pixelSize
        font.weight: Theme.text.body.font.weight
        text: test.sample
    }
    StepDriver {
        id: driver
        interval: 200
        timeout: 12000
        steps: [
            { what: "the plain-text body is a page", until: () => test.find(stack, "HtmlBody", b => b.visible && b.ready) !== null,
              then: () => {
                  const page = test.find(stack, "HtmlBody", b => b.visible && b.ready)
                  test.check(page !== null && page.plain, "the plain-text body is a page")
                  const web = page ? test.webView(page) : null
                  if (!web) throw Error("the page has no web view")
                  const r = web.probe(test.sample)
                  test.check(r.text !== undefined, "the sample line is in the page")
                  if (r.text !== undefined) {
                      const body = Theme.text.body
                      // One line per source line, blank ones included: the text spans lines of the
                      // body's line height.
                      const ys = web.ops().filter(o => o.op === "text").map(o => o.y)
                      const span = Math.max(...ys) - Math.min(...ys)
                      const lines = Math.round(span / body.lineHeight) + 1
                      test.check(lines >= 5, "one line per source line and gap: " + lines)
                      test.check(Math.abs(span - (lines - 1) * body.lineHeight) <= 1, "the lines sit on the body's line height: " + span + " px over " + (lines - 1) + " gaps")
                      test.check(r.pixelSize === body.font.pixelSize, "the page's font size is " + r.pixelSize)
                      test.check(r.family === "Geist", "the page's font is " + r.family)
                      test.check(Math.abs(r.width - plain.advanceWidth) <= 0.02 * plain.advanceWidth,
                          "the line is " + r.width + " px wide in the page and " + plain.advanceWidth + " px in the card style")
                  }
                  test.readBack = true
              } },
            { what: "the page is read back", until: () => test.readBack },
        ]
    }
}
