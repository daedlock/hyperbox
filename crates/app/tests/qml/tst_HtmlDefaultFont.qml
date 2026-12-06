import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// HTML mail that sets no font (the demo's "Photos from the weekend") reads in the app's
// Geist at the Theme body size, as Geary gives it the desktop's document font; mail with its own
// font ("Lease renewal": Calibri, Arial) keeps it, as Chromium resolves it: the first family
// installed or a metric twin of it (Carlito for Calibri, Liberation Sans for Arial). Read back
// from the pages.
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
    function webView(item) {
        if (item.fitScale !== undefined) return item
        for (const child of item.children) {
            const web = webView(child)
            if (web) return web
        }
        return null
    }

    ThreadListModel { id: inbox }
    ThreadReader { id: plainReader }
    ThreadReader { id: ownReader }
    Connections {
        target: inbox
        function onThreadCountChanged() {
            for (let i = 0; i < inbox.threadCount; i++) {
                const subject = inbox.data(inbox.index(i, 0), 0x0100 + 2)
                if (subject === "Photos from the weekend") plainReader.open(inbox.threadId(i))
                if (subject === "Lease renewal") ownReader.open(inbox.threadId(i))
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
        ReaderPane {
            toolbarVisible: false
            MessageStack {
                id: noFont
                Layout.fillWidth: true
                reader: plainReader
                messages: plainReader.json.length > 0 ? JSON.parse(plainReader.json).messages : []
                openMessages: test.newest(messages)
            }
        }
        ReaderPane {
            toolbarVisible: false
            MessageStack {
                id: ownFont
                Layout.fillWidth: true
                reader: ownReader
                messages: ownReader.json.length > 0 ? JSON.parse(ownReader.json).messages : []
                openMessages: test.newest(messages)
            }
        }
    }

    // The font of the first text run the page drew.
    property var results: ({})
    function read(stack, key) {
        const web = test.webView(test.find(stack, "HtmlBody", b => b.ready))
        const first = web.ops().find(o => o.op === "text" && o.text.trim().length > 0)
        const r = first ? web.probe(first.text.trim()) : null
        const next = Object.assign({}, test.results)
        next[key] = r ? { family: r.family, size: r.pixelSize + "px" } : null
        test.results = next
    }
    StepDriver {
        id: driver
        interval: 200
        timeout: 12000
        steps: [
            { what: "the HTML pages load",
              until: () => {
                  const ready = s => test.find(s, "HtmlBody", b => b.visible && b.ready) !== null
                  return ready(noFont) && ready(ownFont)
              },
              then: () => {
                  test.read(noFont, "none")
                  test.read(ownFont, "own")
              } },
            { what: "the pages are read back", until: () => test.results.none && test.results.own,
              then: () => {
                  const body = Theme.text.body
                  const none = test.results.none, own = test.results.own
                  test.check(none.family.startsWith("\"Geist\"") || none.family.startsWith("Geist"), "mail without a font uses Geist, got " + none.family)
                  test.check(none.size === body.font.pixelSize + "px", "mail without a size uses the body size, got " + none.size)
                  const mailFonts = ["Calibri", "Carlito", "Arial", "Liberation Sans", "Arimo", "Nimbus Sans"]
                  test.check(mailFonts.some(f => own.family.startsWith(f)), "mail with its own font keeps it, got " + own.family)
              } },
        ]
    }
}
