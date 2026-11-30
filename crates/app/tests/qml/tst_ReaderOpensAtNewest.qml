import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// An opened thread shows its newest message (owner, 2026-11-12), also while the older cards above
// it are made over several frames (MessageStack's firstFrameCards) and the pages measure late. A
// scroll by hand ends it. Every body is a page, plain text too (docs/adr/0015).
Item {
    id: test
    width: 760
    height: 700
    readonly property bool busy: stepDriver.busy
    readonly property string long: Array(40).fill("A long paragraph of plain text that fills the card, line after line.").join(" ")
    // A plain-text message's page (html::text_document): the sender's lines in one div.
    readonly property string text: "<!doctype html><body style='margin:0'><div class='plaintext' style='white-space:break-spaces;font:14px sans-serif'>"
        + test.long + "</div></body>"
    readonly property string page: "<!doctype html><style>html{width:100vw!important;height:max-content!important}</style>"
        + "<body style='margin:0'><table width='100%'><tr><td align='center'><table width='600' style='max-width:600px'>"
        + Array(12).fill("<tr><td style='padding:12px;font:14px sans-serif'>@octocat commented on this pull request.</td></tr>").join("")
        + "</table></td></tr></table></body>"

    ThreadReader {
        id: driver
        function requestBodies(thread, ids, preload) {}
        function html(message, images, look, themed) { return message === 14 ? test.page : test.text }
    }
    ReaderPane {
        id: pane
        anchors.fill: parent
        anchor: stack.newestCard
        MessageStack {
            id: stack
            Layout.fillWidth: true
            reader: driver
            flickable: pane.flickable
        }
    }
    function message(i, plain) {
        return { id: i, date: 0, size: 4096, from: "Octocat", to_line: "test@example.com",
                 images_from: "", remote_content: false, snippet: "Comment " + i, loading: false, html: true, plain,
                 body: plain ? [{ kind: "text", level: 0, fold: 0, text: test.long }] : [],
                 attachments: [], sender: { name: "Octocat", email: "octocat@example.com" } }
    }
    function newestInView() {
        const f = pane.flickable
        const card = stack.newestCard
        if (!card) return "no newest card"
        const top = card.mapToItem(f.contentItem, 0, 0).y
        const bottom = Math.max(0, f.contentHeight - f.height)
        if (Math.abs(f.contentY - Math.min(top, bottom)) > 0.5)
            return `contentY ${f.contentY}, newest top ${top}, page bottom ${bottom}`
        return ""
    }
    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }

    Component.onCompleted: {
        const messages = Array.from({ length: 14 }, (_, i) => message(i + 1, i < 13))
        const open = {}
        for (const m of messages) open[m.id] = true
        stack.openMessages = open
        stack.messages = messages
        pane.follow()
    }
    StepDriver {
        id: stepDriver
        interval: 500
        // The deadline below gives the message; a step must not fail before it.
        timeout: 10000
        steps: [
            // The older cards come over frames, then the newest page measures.
            { what: "the newest page measures", until: () => stack.firstCard <= 0 && !!test.find(stack.newestCard, i => i.pageHeight !== undefined && i.ready !== undefined)?.ready,
              then: () => {
                  const html = test.find(stack.newestCard, i => i.pageHeight !== undefined && i.ready !== undefined)
                  test.check(html.pageHeight > 300, "the newest message's page measured, " + html.pageHeight)
                  test.check(pane.flickable.contentHeight > 4 * pane.height, "the thread is many screens tall")
                  test.check(test.newestInView() === "", "the newest message shows after the bodies settle: " + test.newestInView())
                  test.check(pane.following, "it still follows")
                  // A scroll by hand ends it.
                  pane.flickable.flick(0, 2000)
              } },
            { what: "a scroll by hand ends it", then: () => test.check(!pane.following, "a scroll by hand ends it") },
        ]
    }
    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        if (item.contentItem && item.contentItem !== item) return find(item.contentItem, match)
        return null
    }
    // Fails the test when nothing settled.
    Timer {
        running: test.busy
        interval: 9000
        onTriggered: stepDriver.fail("the thread never settled (the newest page loads only near the view): " + test.newestInView())
    }
}
