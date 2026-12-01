import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A click on a collapsed HTML message (small, large, or wide fixed-width) opens the card at once.
// A page ready within delay-skeleton fades in with no skeleton before it (a skeleton for that time
// only flashed); a later one has its skeleton in every frame until it is ready. The card takes the
// page's height once; after that the height stays. A page kept from the last open shows at once, at
// its height (owner, 2026-12-01: a header that waited for the page felt like a dead click).
Item {
    id: test
    width: 900
    height: 900
    readonly property bool busy: driver.busy

    readonly property string smallHtml: "<!doctype html><style>html{width:100vw!important;height:max-content!important}</style>"
        + "<body style='margin:0;padding:12px;font:14px/22px sans-serif'><p>Short HTML message.</p></body>"
    readonly property string largeHtml: "<!doctype html><style>html{width:100vw!important;height:max-content!important}</style>"
        + "<body style='margin:0;padding:16px;font:14px/22px sans-serif'>"
        + Array(24).fill("<p>Weekly product update paragraph with design review notes and rollout details.</p>").join("")
        + "</body>"
    readonly property string wideHtml: "<!doctype html><body style='margin:0;padding:12px'>"
        + "<table width='1100' style='width:1100px' cellpadding='0' cellspacing='0'>"
        + Array(14).fill("<tr><td style='padding:10px;font:15px/24px sans-serif'>Fixed-width newsletter row that scales to fit.</td></tr>").join("")
        + "</table></body>"

    ThreadReader {
        id: reader
        function requestBodies(thread, ids, preload) {}
        function html(message, images, look, themed) {
            if (message === 1) return test.smallHtml
            if (message === 2) return test.largeHtml
            if (message === 3) return test.wideHtml
            return test.smallHtml
        }
    }

    ReaderPane {
        id: pane
        anchors.fill: parent
        MessageStack {
            id: stack
            Layout.fillWidth: true
            reader: reader
            flickable: pane.flickable
            property var opened: ({ 4: true })
            openMessages: opened
            onExpandClicked: id => opened = Object.assign({}, opened, { [id]: true })
            onCollapseClicked: id => {
                const next = Object.assign({}, opened)
                delete next[id]
                opened = next
            }
        }
    }

    function message(id, snippet) {
        return {
            id, date: 1700000000 + id * 60, size: 4096, from: "Sender " + id,
            to_line: "to you", images_from: "", remote_content: false, snippet,
            loading: false, html: true, plain: false, body: [], attachments: [],
            sender: { name: "Sender " + id, email: "sender" + id + "@example.com" }
        }
    }

    // The card under watch: when the click came, the frames it took to start opening, the frames
    // that showed a skeleton for a page not yet late (a flash), the frames with neither a skeleton
    // nor the page once the page was late, and its height once settled.
    property var watched: null
    property double clickedAt: 0
    property int framesToOpen: -1
    property int frames: 0
    property int flashFrames: 0
    property int emptyFrames: 0
    property int naturalChangesDuringOpen: 0
    property real settledHeight: 0

    function open(id) {
        watched = stack.cardOf(id)
        frames = 0
        framesToOpen = -1
        flashFrames = 0
        emptyFrames = 0
        clickedAt = Date.now()
        naturalChangesDuringOpen = 0
        watched.expandClicked()
    }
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
    function onScreen(item) {
        for (let at = item; at; at = at.parent)
            if (!at.visible || at.opacity <= 0) return false
        return true
    }
    FrameAnimation {
        running: test.watched !== null
        onTriggered: {
            const card = test.watched
            test.frames++
            if (test.framesToOpen < 0 && card.openness > 0) test.framesToOpen = test.frames
            const page = test.body(card)
            if (!page || page.ready) return
            const skeleton = page.children.find(c => c.objectName === "bodyLoadingStatus")
            const showing = skeleton && skeleton.shown && test.onScreen(skeleton)
            const waited = Date.now() - test.clickedAt
            if (waited < Theme.timing.delaySkeleton && showing) test.flashFrames++
            // Late: the skeleton has had its delay and its fade-in.
            else if (waited > Theme.timing.delaySkeleton + Theme.duration.base + 50 && !showing) test.emptyFrames++
        }
    }
    Connections {
        target: test.watched
        function onNaturalSpaceChanged() {
            if (test.watched.openness > 0 && test.watched.openness < 1)
                test.naturalChangesDuringOpen++
        }
    }
    function check(ok, msg) { if (!ok) console.error("FAIL: " + msg) }
    // The card's motion has ended at the height of its body.
    function settled() {
        return !watched.heightCapped && Math.abs(watched.spaceBelowHeader - watched.naturalSpace) < 0.5
    }
    function checkOpen(what) {
        check(framesToOpen >= 1 && framesToOpen <= 2, what + " started to open after " + framesToOpen + " frames")
        check(flashFrames === 0, what + " flashed a skeleton for " + flashFrames + " frames before its page")
        check(emptyFrames === 0, what + " was late and showed neither a skeleton nor the page for " + emptyFrames + " frames")
    }

    Component.onCompleted: {
        Theme.motionScale = 1
        stack.messages = [
            message(1, "Small HTML message"),
            message(2, "Large HTML message"),
            message(3, "Wide newsletter"),
            message(4, "Newest reply")
        ]
    }

    StepDriver {
        id: driver
        interval: 25
        timeout: 10000
        steps: [
            { what: "cards mounted", until: () => stack.cardOf(1) !== null && stack.cardOf(2) !== null && stack.cardOf(3) !== null,
              then: () => test.open(1) },
            { what: "small HTML shows", until: () => test.body(test.watched)?.ready, then: () => test.checkOpen("small HTML") },
            { what: "small HTML settles", until: () => test.settled(), then: () => test.settledHeight = test.watched.height },
            { what: "small HTML stays", interval: 300, then: () => {
                test.check(test.watched.height === test.settledHeight, "small HTML height changed after it settled")
                test.open(2)
            }},
            { what: "large HTML shows", until: () => test.body(test.watched)?.ready, then: () => test.checkOpen("large HTML") },
            { what: "large HTML settles", until: () => test.settled(), then: () => test.settledHeight = test.watched.height },
            { what: "large HTML stays", interval: 300, then: () => {
                test.check(test.watched.height > 600, "large HTML reached full height, got " + test.watched.height)
                test.check(test.watched.height === test.settledHeight, "large HTML height changed after it settled")
                test.open(3)
            }},
            { what: "wide HTML shows", until: () => test.body(test.watched)?.ready, then: () => test.checkOpen("wide HTML") },
            { what: "wide HTML settles", until: () => test.settled(), then: () => test.settledHeight = test.watched.height },
            { what: "wide HTML stays", interval: 300, then: () => {
                test.check(test.watched.height > 300, "wide HTML reached full scaled height, got " + test.watched.height)
                test.check(test.watched.height === test.settledHeight, "wide HTML height changed after it settled")
                test.watched = null
                stack.cardOf(2).collapseClicked()
            }},
            { what: "large HTML closes", until: () => stack.cardOf(2).openness === 0, then: () => test.open(2) },
            { what: "warm large HTML opens", until: () => test.watched.openness === 1, then: () => {
                test.check(test.naturalChangesDuringOpen === 0, "warm large HTML naturalSpace changed during open: " + test.naturalChangesDuringOpen)
                const skeleton = test.body(test.watched).children.find(c => c.objectName === "bodyLoadingStatus")
                test.check(!skeleton.shown, "a kept page shows no skeleton")
            }}
        ]
    }
}
