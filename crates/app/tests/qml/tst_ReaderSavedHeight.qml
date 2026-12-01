import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A page that was shown once has a saved height (PageHeights, also after a restart). When its card
// opens again with no page kept, the card opens at once to that height: the skeleton fills the time
// until the page is ready, and the card's height does not change when the page fades in.
Item {
    id: test
    width: 900
    height: 900
    readonly property bool busy: driver.busy

    readonly property string largeHtml: "<!doctype html><body style='margin:0;padding:16px;font:14px/22px sans-serif'>"
        + Array(24).fill("<p>Weekly product update paragraph with design review notes and rollout details.</p>").join("")
        + "</body>"

    // On the second open the page comes 400 ms later (as a cold page does through `htmlReady`), so
    // the card's open motion runs before the page is ready.
    property bool slow: false
    ThreadReader {
        id: reader
        function requestBodies(thread, ids, preload) {}
        function html(message, images, look, themed) {
            if (!test.slow) return test.largeHtml
            later.request = [message, images, look, themed]
            later.restart()
            return ""
        }
    }
    Timer {
        id: later
        property var request: []
        interval: 400
        onTriggered: reader.htmlReady(request[0], request[1], request[2], request[3], test.largeHtml)
    }
    ReaderPane {
        id: pane
        anchors.fill: parent
        MessageStack {
            id: stack
            Layout.fillWidth: true
            reader: reader
            flickable: pane.flickable
            property var opened: ({ 2: true })
            openMessages: opened
        }
    }
    function message(id) {
        return { id, date: 1700000000 + id * 60, size: 4096, from: "Sender " + id, to_line: "to you",
                 images_from: "", remote_content: false, snippet: "Message " + id, loading: false,
                 html: true, plain: false, body: [], attachments: [],
                 sender: { name: "Sender " + id, email: "sender" + id + "@example.com" } }
    }
    function check(ok, msg) { if (!ok) console.error("FAIL: " + msg) }
    function body(card) {
        const find = item => {
            if (item instanceof HtmlBody) return item
            for (const child of item.children) {
                const found = find(child)
                if (found) return found
            }
            return null
        }
        return find(card)
    }
    function card() { return stack.cardOf(1) }
    property real finalHeight: 0
    // From mid-motion on: the card's target height, whether its page was ready then, and how often
    // the target changed after.
    property real midSpace: -1
    property bool midReady: false
    property int laterChanges: 0
    property bool watching: false
    Connections {
        target: test.watching ? test.card() : null
        function onOpennessChanged() {
            const card = test.card()
            if (test.midSpace < 0 && card.openness >= 0.5) {
                test.midSpace = card.naturalSpace
                test.midReady = test.body(card)?.ready ?? false
            }
        }
        function onNaturalSpaceChanged() { if (test.midSpace >= 0) test.laterChanges++ }
    }

    Component.onCompleted: {
        Theme.motionScale = 1
        stack.messages = [message(1), message(2)]
    }
    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the card opens once", until: () => test.card() !== null, then: () => {
                stack.opened = { 1: true, 2: true }
            }},
            { what: "its page shows and its height is saved", until: () => test.body(test.card())?.ready
                  && Math.abs(test.card().spaceBelowHeader - test.card().naturalSpace) < 0.5, then: () => {
                test.finalHeight = test.card().naturalSpace
                const page = test.body(test.card())
                test.check(PageHeights.height(page.heightKey) === page.pageHeight,
                           "the height is saved: " + PageHeights.height(page.heightKey) + " of " + page.pageHeight)
                stack.opened = { 2: true }
            }},
            // Closed, and its page not kept: the next open makes the page again.
            { what: "it closes", until: () => test.card().openness === 0, then: () => stack.keptBodies = [] },
            { what: "its page goes", until: () => test.body(test.card()) === null, then: () => {
                test.slow = true
                test.watching = true
                stack.opened = { 1: true, 2: true }
            }},
            { what: "it opens at its saved height", until: () => test.midSpace >= 0, then: () => {
                test.check(!test.midReady, "the page is made again (the test needs a cold open)")
                test.check(Math.abs(test.midSpace - test.finalHeight) < 1,
                           "the card opened to " + test.midSpace + ", not its saved " + test.finalHeight)
            }},
            { what: "its page fades in with no height change", until: () => test.body(test.card())?.ready, interval: 300, then: () => {
                test.check(Math.abs(test.card().naturalSpace - test.finalHeight) < 1,
                           "the height changed when the page showed: " + test.card().naturalSpace + " of " + test.finalHeight)
                test.check(test.laterChanges === 0, "the card's height changed " + test.laterChanges + " times after mid-motion")
            }},
        ]
    }
}
