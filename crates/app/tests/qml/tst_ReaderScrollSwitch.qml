// env: HYPERBOX_DEMO_COPIES=4
import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A scroll in one thread ends in that thread. Use the platform wheel path over a long mail,
// then switch to another copy. The last momentum packet can reach the new page before ScrollEnd.
Item {
    id: test
    readonly property bool busy: driver.busy
    AppShell { id: shell; width: 1280; height: 480 }
    readonly property var reader: shell.readerPane.flickable
    readonly property var scroller: reader.children.find(c => c.touchpadFactor !== undefined)
    property int first: -1
    property int second: -1
    property real start: 0

    function check(ok, detail) {
        if (!ok) throw Error(detail)
    }
    function digests() {
        const rows = []
        for (let i = 0; i < shell.threads.threadCount; i++)
            if (shell.threads.data(shell.threads.index(i, 0), 258) === "Your weekly digest") rows.push(i)
        return rows
    }
    function shown(row) {
        return shell.threadShown === shell.threads.threadId(row) && reader.contentHeight > reader.height + 300
    }
    function send(dy, phase) {
        const point = reader.mapToItem(null, reader.width / 2, 160)
        WheelInput.send(point.x, point.y, dy, 2 * dy, phase, true)
    }

    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { what: "two long threads", until: () => digests().length >= 2, then: () => {
                const rows = digests()
                first = rows[0]
                second = rows[1]
                shell.listPane.currentIndex = second
            } },
            { what: "the second thread opens", until: () => shown(second), then: () => {
                start = reader.contentY
                shell.listPane.currentIndex = first
            } },
            { what: "the first thread opens", until: () => shown(first), then: () => {
                send(0, Qt.ScrollBegin)
                send(-12, Qt.ScrollUpdate)
                send(-14, Qt.ScrollUpdate)
                send(-16, Qt.ScrollMomentum)
                send(-12, Qt.ScrollMomentum)
                check(reader.contentY > start && scroller.samples.length === 4, "the first thread scrolled")
                shell.listPane.currentIndex = second
                check(scroller.samples.length === 0, "the previous thread left scroll samples")
                send(0, Qt.ScrollEnd)
            } },
            { what: "the old lift leaves the second thread in place", until: () => shown(second), then: () => {
                check(reader.contentY === start && !scroller.scrolling, "the old lift moved the new thread")
                send(0, Qt.ScrollBegin)
                send(-12, Qt.ScrollUpdate)
                send(-14, Qt.ScrollUpdate)
                shell.listPane.currentIndex = first
            } },
            { what: "the first thread is back", until: () => shown(first), then: () => {
                send(-8, Qt.ScrollMomentum)
                send(0, Qt.ScrollEnd)
                check(reader.contentY === start && !scroller.scrolling, "late momentum moved the new thread")
                send(0, Qt.ScrollBegin)
                send(-10, Qt.ScrollUpdate)
                send(-8, Qt.ScrollMomentum)
                send(0, Qt.ScrollEnd)
                check(reader.contentY === start + 18 * scroller.touchpadFactor, "a new swipe takes all its input")
            } },
            { what: "the next switch interrupts a swipe with no lift", then: () => {
                send(0, Qt.ScrollBegin)
                send(-12, Qt.ScrollUpdate)
                shell.listPane.currentIndex = second
            } },
            { what: "a new swipe works without the old lift", until: () => shown(second), then: () => {
                send(0, Qt.ScrollBegin)
                send(-10, Qt.ScrollUpdate)
                send(-8, Qt.ScrollMomentum)
                send(0, Qt.ScrollEnd)
                check(reader.contentY === start + 18 * scroller.touchpadFactor, "a missing lift blocked a new swipe")
            } },
            { what: "a swipe at the end of the second thread", then: () => {
                reader.contentY = scroller.maxY()
                send(0, Qt.ScrollBegin)
                send(-12, Qt.ScrollUpdate)
                check(reader.contentY === scroller.maxY() && scroller.samples.length === 0, "the swipe did not move the reader")
                shell.listPane.currentIndex = first
            } },
            { what: "momentum from the end of the old thread", until: () => shown(first), then: () => {
                check(reader.contentY === start, "the first thread reopened at the start")
                send(-22, Qt.ScrollMomentum)
                send(0, Qt.ScrollEnd)
                check(reader.contentY === start, `momentum from the old thread moved the reader by ${reader.contentY - start} px`)
                send(0, Qt.ScrollBegin)
                shell.listPane.currentIndex = second
            } },
            { what: "a switch before the first delta", until: () => shown(second), then: () => {
                send(-8, Qt.ScrollMomentum)
                send(0, Qt.ScrollEnd)
                check(reader.contentY === start, "a swipe with only a begin moved the new thread")
                send(0, Qt.ScrollBegin)
                send(0, Qt.ScrollEnd)
                shell.listPane.currentIndex = first
                check(!scroller.interrupted, "a finished swipe was still active at the switch")
            } }
        ]
    }
}
