import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A headers-only snapshot becomes the real, already-local newsletter without changing its ID. From
// the moment the body comes until its page shows, a skeleton is on screen in every frame: the card
// once hid its skeleton while the page prepared, and showed an empty space for 200-500 ms.
Item {
    id: test
    readonly property bool busy: driver.busy
    property bool headersOnly: true
    property real reserved: 0
    property real measured: 0
    property string newsletter
    // Frames between the body's arrival and its page with no skeleton on screen.
    property bool watchingGap: false
    property int emptyFrames: 0
    function onScreen(item) {
        for (let at = item; at; at = at.parent)
            if (!at.visible || at.opacity <= 0) return false
        return true
    }
    function skeletonOnScreen() {
        const card = find(stack, c => c instanceof MessageCard)
        const skeletons = []
        const collect = item => {
            if (item instanceof Skeleton) skeletons.push(item)
            for (const child of item.children) collect(child)
        }
        collect(card)
        return skeletons.some(s => s.shown && onScreen(s))
    }
    FrameAnimation {
        running: test.watchingGap
        onTriggered: {
            if (test.body()?.ready) test.watchingGap = false
            else if (!test.skeletonOnScreen()) test.emptyFrames++
        }
    }
    readonly property var snapshot: reader.json ? JSON.parse(reader.json).messages : []

    ThreadListModel { id: inbox }
    ThreadReader { id: reader }
    MessageStack {
        id: stack
        width: 600
        reader: reader
        messages: test.headersOnly ? test.snapshot.map(m => Object.assign({}, m, {
            loading: true, html: false, designed: false, attachments: []
        // Graph v1.0 gives no message size: 0 is "not known".
        })) : test.snapshot.map(m => Object.assign({}, m, { size: 0 }))
        openMessages: messages.length ? ({ [messages[0].id]: true }) : ({})
        blockRemoteImages: true
    }

    function find(item, matches) {
        if (matches(item)) return item
        for (const child of item.children) {
            const match = find(child, matches)
            if (match) return match
        }
        return null
    }
    function body() { return find(stack, c => c instanceof HtmlBody) }
    function status() { return find(stack, c => c instanceof Skeleton) }
    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }

    StepDriver {
        id: driver
        interval: 10
        timeout: 6000
        steps: [
            { what: "the inbox loads", until: () => inbox.threadCount === 16, then: () => {
                for (let i = 0; i < inbox.threadCount; i++)
                    if (inbox.data(inbox.index(i, 0), 0x0100 + 2) === "Your weekly digest")
                        return reader.open(inbox.threadId(i))
            }},
            { what: "the skeleton takes its space", until: () => status() && status().width > 0, then: () => {
                const card = find(stack, c => c instanceof MessageCard)
                reserved = status().height
                check(reserved > 20, "the skeleton lines take their space before they show")
                check(card.bodyState === "downloading" && !body(), "a body on its way is not a web view yet")
                const snippet = find(card, c => c.objectName === "bodySnippet")
                check(snippet && snippet.visible && snippet.text.endsWith("…"), "the snippet shows first (old-mail.md R2)")
                check(status().pending && status().delay === 0, "the skeleton waits no delay: the card opened on the click")
            }},
            { what: "the skeleton lines show", until: () => status().shown, then: () => {
                check(driver.waited <= 100, "the skeleton lines showed after " + driver.waited + " ms")
                const card = find(stack, c => c instanceof MessageCard)
                check(status().mapToItem(card, 0, 0).x === 18, "placeholder aligns with the header inset")
                check(status().height === reserved, "showing the skeleton lines moves nothing")
                check(!find(card, c => c.objectName === "bodySlow" && c.visible), "the slow line waits delay-slow-status")
                watchingGap = true
                headersOnly = false
            }},
            { what: "the real body measures", until: () => body()?.ready && body().pageHeight > 200, then: () => {
                check(emptyFrames === 0, "no skeleton and no page on screen for " + emptyFrames + " frames")
                check(!status().shown && body().html.length > 0, "same-ID hydration replaces the loading state")
                const loading = find(body(), c => c.objectName === "bodyLoadingStatus")
                check(loading.label === "Loading message", "an unknown size is not shown as 0 B: " + loading.label)
                measured = body().pageHeight
                newsletter = body().html
                body().near = false
            }},
            { what: "the body leaves the viewport", until: () => !body().ready, then: () => {
                check(body().implicitHeight === measured, "leaving the viewport keeps the measured height")
                body().near = true
            }},
            { what: "the body comes near again", until: () => body().ready, then: () => {
                // A new HTML document for this ID can be shorter than the previous one.
                body().html = "<html><body style='margin:0'><div style='height:90px'>Updated document</div></body></html>"
            }},
            { what: "the shorter document measures", until: () => body().ready && body().pageHeight === 90, then: () => {
                check(!status().shown, "replacement document has finished")
                body().html = "<html><body style='margin:0'></body></html>"
            }},
            { what: "the empty document measures", until: () => body().ready && body().pageHeight === 1, then: () => {
                check(!status().shown, "an empty document has finished")
                body().html = newsletter + "<!--" + "x".repeat(2200000) + "-->"
            }},
            { what: "the large document falls back to text", until: () => body().usingText && body().ready, then: () => {
                const label = find(body(), c => c instanceof Label && c.text === body().fallbackText)
                check(label && label.text.length > 10 && label.textFormat === Text.PlainText,
                      "Chromium's transport limit falls back to the cached newsletter as native plain text")
                check(!status().shown && label && body().implicitHeight === body().pageHeight
                      && body().pageHeight >= label.implicitHeight, "large local mail leaves its placeholder")
                body().html = newsletter
            }},
            { what: "the newsletter shows again", until: () => body().ready && !body().usingText && body().pageHeight === measured,
              then: () => check(!status().shown, "a subsequent valid document renders normally") },
        ]
    }
}
