import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Expanding a collapsed HTML message (small, large, or wide fixed-width) waits for its measured
// height so the open animation runs once with no mid-flight layout jump and no height change after
// the animation ends.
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

    property var watched: null
    property int naturalChangesDuringOpen: 0
    property int lateHeightChanges: 0
    property bool reachedOpen: false

    function watch(id) {
        watched = stack.cardOf(id)
        naturalChangesDuringOpen = 0
        lateHeightChanges = 0
        reachedOpen = false
    }
    Connections {
        target: test.watched
        function onNaturalSpaceChanged() {
            if (test.watched.openness > 0 && test.watched.openness < 1)
                test.naturalChangesDuringOpen++
        }
        function onOpennessChanged() {
            if (test.watched.openness === 1)
                test.reachedOpen = true
        }
        function onImplicitHeightChanged() {
            if (test.reachedOpen)
                test.lateHeightChanges++
        }
    }
    function check(ok, msg) { if (!ok) console.error("FAIL: " + msg) }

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
            { what: "cards mounted", until: () => stack.cardOf(1) !== null && stack.cardOf(2) !== null && stack.cardOf(3) !== null, then: () => {
                test.watch(1)
                stack.cardOf(1).expandClicked()
            }},
            { what: "small HTML finishes opening", until: () => stack.cardOf(1).openness === 1 },
            { what: "small HTML stays still after open", interval: 220, then: () => {
                test.check(test.naturalChangesDuringOpen === 0, "small HTML naturalSpace changed during open: " + test.naturalChangesDuringOpen)
                test.check(test.lateHeightChanges === 0, "small HTML height changed after open: " + test.lateHeightChanges)
                test.watch(2)
                stack.cardOf(2).expandClicked()
            }},
            { what: "large HTML finishes opening", until: () => stack.cardOf(2).openness === 1 },
            { what: "large HTML stays still after open", interval: 220, then: () => {
                test.check(stack.cardOf(2).height > 600, "large HTML reached full height, got " + stack.cardOf(2).height)
                test.check(test.naturalChangesDuringOpen === 0, "large HTML naturalSpace changed during open: " + test.naturalChangesDuringOpen)
                test.check(test.lateHeightChanges === 0, "large HTML height changed after open: " + test.lateHeightChanges)
                test.watch(3)
                stack.cardOf(3).expandClicked()
            }},
            { what: "wide HTML finishes opening", until: () => stack.cardOf(3).openness === 1 },
            { what: "wide HTML stays still after open", interval: 260, then: () => {
                test.check(stack.cardOf(3).height > 300, "wide HTML reached full scaled height, got " + stack.cardOf(3).height)
                test.check(test.naturalChangesDuringOpen === 0, "wide HTML naturalSpace changed during open: " + test.naturalChangesDuringOpen)
                test.check(test.lateHeightChanges === 0, "wide HTML height changed after open: " + test.lateHeightChanges)
                // Collapse and reopen warm to verify kept body opens cleanly too.
                test.watched = null
                stack.cardOf(2).collapseClicked()
            }},
            { what: "large HTML closes", until: () => stack.cardOf(2).openness === 0, then: () => {
                test.watch(2)
                stack.cardOf(2).expandClicked()
            }},
            { what: "warm large HTML finishes opening", until: () => stack.cardOf(2).openness === 1 },
            { what: "warm large HTML stays still after open", interval: 220, then: () => {
                test.check(test.naturalChangesDuringOpen === 0, "warm large HTML naturalSpace changed during open: " + test.naturalChangesDuringOpen)
                test.check(test.lateHeightChanges === 0, "warm large HTML height changed after open: " + test.lateHeightChanges)
            }}
        ]
    }
}
