import QtQuick
import QtQuick.Layouts
import QtWebEngine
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
        if (item.contentsSize !== undefined) return item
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

    readonly property string sample: "Still want me to book the car for 10, or push it to 10:30 to be safe?"
    // The same line in the card's body style.
    TextMetrics {
        id: plain
        font.family: Theme.text.body.font.family
        font.pixelSize: Theme.text.body.font.pixelSize
        font.weight: Theme.text.body.font.weight
        text: test.sample
    }
    readonly property string probe: "(function(s){const box=document.querySelector('div.plaintext');if(!box)return null;"
        + "const w=document.createTreeWalker(box,NodeFilter.SHOW_TEXT);let n,at=-1;"
        + "while((n=w.nextNode())&&(at=n.textContent.indexOf(s))<0){}"
        + "if(!n)return null;const r=document.createRange();r.setStart(n,at);r.setEnd(n,at+s.length);"
        + "const st=getComputedStyle(box);"
        + "return {width:r.getBoundingClientRect().width,size:st.fontSize,line:st.lineHeight,space:st.whiteSpace,"
        + "lines:box.textContent.split('\\n').length,"
        + "geist:[...document.fonts].some(f=>f.family.replace(/\"/g,'')==='Geist'&&f.status==='loaded')}})("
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
                  web.runJavaScript(test.probe + JSON.stringify(test.sample) + ")", WebEngineScript.ApplicationWorld, r => {
                      test.check(r !== null, "the sample line is in div.plaintext")
                      if (r) {
                          const body = Theme.text.body
                          test.check(r.space === "break-spaces", "the sender's lines are kept: " + r.space)
                          test.check(r.lines >= 5, "one line per source line and gap: " + r.lines)
                          test.check(r.size === body.font.pixelSize + "px", "the page's font size is " + r.size)
                          test.check(r.line === body.lineHeight + "px", "the page's line height is " + r.line)
                          test.check(r.geist, "the page loaded Geist")
                          test.check(Math.abs(r.width - plain.advanceWidth) <= 0.02 * plain.advanceWidth,
                              "the line is " + r.width + " px wide in the page and " + plain.advanceWidth + " px in the card style")
                      }
                      test.readBack = true
                  })
              } },
            { what: "the page is read back", until: () => test.readBack },
        ]
    }
}
