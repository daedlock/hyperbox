// env: QSG_FIXED_ANIMATION_STEP=1
import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The long thread fold (HB-152, reading.md R11, ThreadFold
// README) with motion on: it clicks the real fold and its real "Show all" button, and presses
// Enter and Shift Enter on the fold, then checks the rows, the focus and the scroll position. In
// every frame of each motion the fold's top stays where it was (rule 5), except in the reader's
// bottom 64 px, where the reader scrolls just enough to show the first new row.
// The motion advances one display frame per rendered frame (the env line above), as on a display
// that keeps up. Without it, Qt's animation clock follows the wall clock when frames come late
// (CI's software renderer), and a 200 ms motion then shows in 3 frames. Waits are in that
// animation time too.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 1000
    height: 800
    TestEvent { id: input }
    // The animation time, in ms (FrameAnimation's times are wall time).
    property real now: 0
    NumberAnimation on now { from: 0; to: 3600000; duration: 3600000; running: test.busy }

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
        return ok
    }
    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        return null
    }
    // `count` read messages with ids from `first`, oldest first, from four people.
    function thread(first, count) {
        const people = ["Lina Haddad", "Omar Farouk", "Sara Nabil", "You"]
        return Array.from({ length: count }, (_, i) => ({
            id: first + i, from: people[i % 4], sender: { name: people[i % 4], email: "p" + (i % 4) + "@example.com" },
            images_from: "", to_line: "to you", date: 1794000000 + i * 3600, size: 0, snippet: "Message " + (i + 1),
            body: [{ kind: "text", level: 0, text: "Message " + (i + 1), fold: 0 }], html: false, plain: false,
            remote_content: false, attachments: [], unread: false, starred: false, loading: false }))
    }
    function open(id, messages) {
        reading.threadId = id
        reading.observe(id, messages)
        stack.messages = messages
        pane.flickable.contentY = 0
    }

    function fold() { return find(stack, i => i.foldIndex !== undefined && i.visible && i.count > 0 && i.opacity === 1) }
    // A thread just opened with a fold of `count`.
    function opened(count) { return fold() !== null && fold().count === count }
    function rows() { return Array.from(stack.liveCards).filter(c => c.unfoldedRow).sort((a, b) => a.messageId - b.messageId) }
    function topOf(item) { return item.mapToItem(pane.flickable, 0, 0).y }
    function scroller() { return find(pane, i => i.notch !== undefined) }
    function wheel(dy) {
        scroller().handle({ angleDelta: Qt.point(0, dy), pixelDelta: Qt.point(0, 0), phase: Qt.NoScrollPhase, modifiers: Qt.NoModifier, accepted: true })
    }
    function click(item) {
        input.mouseMove(item, item.width / 2, item.height / 2, -1, Qt.NoButton, Qt.NoModifier)
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }

    // The fold's top on screen in every frame while `watched`, and the top of the card under the
    // fold (the newest but one).
    property Item watched: null
    property Item below: null
    property var tops: []
    property var belowTops: []
    // The frames in which a step's rows were still growing.
    property int moving: 0
    function growing(item) {
        if (item.planned !== undefined && item.progress > 0 && item.progress < 1) return true
        for (const child of item.children)
            if (growing(child)) return true
        return false
    }
    // The hidden Show all of a fold of 12 or fewer: did it ever take the pointer (a tooltip)?
    property Item hiddenAll: null
    property bool stale: false
    FrameAnimation {
        running: test.watched !== null
        onTriggered: {
            test.tops.push(Math.round(test.topOf(test.watched) * 100) / 100)
            test.belowTops.push(test.topOf(test.below))
            if (test.growing(test.watched.parent)) test.moving++
            if (test.hiddenAll?.pointerOver) test.stale = true
            // The step that empties the fold: the frames where the fold's words and the first
            // row's words both show.
            const first = test.rows()[0]
            if (!test.watched.enabled && test.watched.opacity > 0 && first?.contentItem.opacity > 0) test.shared++
        }
    }
    property int shared: 0
    // The reader's scroll in every frame while `scrolling`; a second click on the fold in the
    // motion's first frame, when `again`.
    property bool scrolling: false
    property bool again: false
    property var scrolls: []
    FrameAnimation {
        running: test.scrolling
        onTriggered: {
            test.scrolls.push(pane.flickable.contentY)
            if (!test.again) return
            test.again = false
            test.click(test.find(test.fold(), i => i.objectName === "threadFold"))
        }
    }
    // Each row knows if it is in the reader, and near it, as its place says.
    function placesMatch(what) {
        const h = pane.flickable.height
        const wrong = rows().filter(r => r.inViewport !== (topOf(r) < h && topOf(r) + r.height > 0)
                                        || r.near !== (topOf(r) < 2 * h && topOf(r) + r.height > -h))
        check(rows().some(r => r.inViewport) && rows().some(r => !r.near), what + ": rows in the reader and far from it")
        check(wrong.length === 0, what + ": rows that do not know where they are: " + wrong.map(r => r.messageId))
    }
    function bottom64(f) {
        const view = pane.flickable
        view.contentY = Math.max(view.originY, view.contentY + topOf(f) - (view.height - 50))
        check(topOf(f) > view.height - 64, "the fold is in the bottom 64 px: " + topOf(f) + " of " + view.height)
        contentY = view.contentY
    }
    function watch(item) {
        tops = []
        moving = 0
        shared = 0
        below = Array.from(stack.liveCards).find(c => c.messageId === stack.messages[stack.messages.length - 2].id)
        belowTops = [topOf(below)]
        watched = item
    }
    function steady(what, expected) {
        watched = null
        check(moving >= 10, what + ": the motion runs over frames, got " + moving)
        check(tops.every(t => t === expected), what + ": the fold's top stays at " + expected + ", got " + tops.join(" "))
        check(belowTops.every((t, i) => i === 0 || t >= belowTops[i - 1]), what + ": the cards below only move down, got " + belowTops.join(" "))
        check(shared === 0, what + ": the fold's words and a row's words never show at once, got " + shared + " frames")
    }

    ReaderState { id: reading }
    ReaderPane {
        id: pane
        width: test.width
        height: test.height
        topItem: y => stack.itemAt(y)
        // As AppShell: an opened thread shows its newest message (follow()).
        anchor: stack.newestCard
        MessageStack {
            id: stack
            Layout.fillWidth: true
            history: reading
            openMessages: reading.current?.open ?? ({})
            flickable: pane.flickable
            // As AppShell: the reader holds the fold where it is.
            onUnfolded: fold => pane.hold(fold)
        }
    }

    // State between steps.
    property real foldTop: 0
    property real contentY: 0
    property var before: null

    // Two steps act while the stack makes the older cards above, 2 per frame, each with a new
    // layout: the driver waits for the layout, so it would come after the last card. Such a step
    // goes in `midBuild`, and runs in the first frame where its `until` holds.
    property var midBuild: null
    FrameAnimation {
        running: test.midBuild !== null
        onTriggered: {
            const s = test.midBuild
            if (!s.until()) return
            test.midBuild = null
            s.then()
        }
    }

    // Each step waits until its condition holds (at most 3 s), then until it held for `wait` ms.
    // Both in animation time, not in the driver's ticks.
    property real readySince: -1
    property real heldSince: -1
    function ready(ok, wait = 0) {
        if (readySince < 0) readySince = now
        if (!ok) {
            if (now - readySince > 3000) throw new Error("never became ready")
            heldSince = -1
            return false
        }
        if (heldSince < 0) heldSince = now
        if (now - heldSince < wait) return false
        readySince = -1
        heldSince = -1
        return true
    }
    StepDriver {
        id: driver
        interval: 16
        // A step times out in animation time (ready()); this only stops a test whose frames stop.
        timeout: 10000
        steps: [
            { until: () => ready(fold() !== null && rows().length === 0 && stack.newestCard !== null), then: () => {
                Theme.motionScale = 1
                const f = fold()
                check(f.count === 23, "26 messages fold 23: got " + f.count)
                check(f.partial && find(f, i => i.objectName === "threadFoldShowAll").visible, "more than 12 folded: Show 10 more and Show all")
                check(stack.openMessages[26] === true && stack.openMessages[25] === false && stack.openMessages[1] === false,
                      "the newest is open, the second newest and the first are rows")
                test.foldTop = topOf(f)
                test.contentY = pane.flickable.contentY
                watch(f)
                click(find(f, i => i.objectName === "threadFold"))
            } },
            { until: () => ready(rows().length === 10 && !stack.flickable.moving, Theme.duration.slow + 80), then: () => {
                steady("Show 10 more", foldTop)
                const f = fold()
                check(f.count === 13, "13 are still folded: got " + f.count)
                check(rows().map(r => r.messageId).join() === "15,16,17,18,19,20,21,22,23,24", "the 10 newest folded show: " + rows().map(r => r.messageId))
                check(rows().every(r => r.collapsed && !reading.current.open[r.messageId]), "rows from a fold are collapsed")
                check(find(f, i => i.objectName === "threadFold").activeFocus, "the fold keeps focus")
                check(pane.flickable.contentY === contentY, "the reader did not scroll")
                const first = rows()[0]
                check(topOf(first) === topOf(f) + f.height + 6, "the first new row is right under the fold")
                watch(f)
                click(find(f, i => i.objectName === "threadFoldShowAll"))
            } },
            { until: () => ready(rows().length === 23 && fold() === null, Theme.duration.slow + 80), then: () => {
                steady("Show all", foldTop)
                const first = rows()[0]
                check(first.messageId === 2, "every folded message shows")
                check(topOf(first) === foldTop, "the first new row takes the fold's place: " + topOf(first) + " ≠ " + foldTop)
                check(Window.activeFocusItem !== null && first.activeFocus === false && find(first, i => i.activeFocus) !== null,
                      "focus moves to the first new row")
                check(pane.flickable.contentY === contentY, "the reader did not scroll")
                check(Object.keys(reading.current.unfolded).length === 23, "the unfolded rows are remembered")

                // A short thread: the fold of 5 empties on Enter, and keyboard focus moves with it.
                open(100, thread(100, 8))
            } },
            { until: () => ready(opened(5)), then: () => {
                const f = fold()
                check(!f.partial, "12 or fewer: one step shows all")
                test.foldTop = topOf(f)
                stack.forceActiveFocus()
                find(f, i => i.objectName === "threadFold").forceActiveFocus(Qt.TabFocusReason)
                watch(f)
                input.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
            } },
            { until: () => ready(rows().length === 5, Theme.duration.slow + 80), then: () => {
                steady("Enter", foldTop)
                const first = rows()[0]
                const focused = find(first, i => i.activeFocus)
                check(topOf(first) === foldTop, "the first row takes the fold's place")
                check(focused !== null && focused.visualFocus, "keyboard focus moves to the first row, with its ring")
                check(!focused.tooltipWanted, "focus the app moved shows no tooltip")
                // 23, 13, then a click on the chevron of the last 3: Show all is hidden since 13, at its
                // old place, and the pointer stays where the row's chevron comes.
                open(500, thread(500, 26))
            } },
            { until: () => ready(opened(23)), then: () => click(find(fold(), i => i.objectName === "threadFold")) },
            { until: () => ready(fold() !== null && fold().count === 13, Theme.duration.slow + 80), then: () => click(find(fold(), i => i.objectName === "threadFold")) },
            { until: () => ready(fold() !== null && fold().count === 3, Theme.duration.slow + 80), then: () => {
                const f = fold()
                const button = find(f, i => i.objectName === "threadFold")
                test.foldTop = topOf(f)
                test.hiddenAll = find(f, i => i.objectName === "threadFoldShowAll")
                test.stale = false
                watch(f)
                input.mouseMove(button, button.width - 32, button.height / 2, -1, Qt.NoButton, Qt.NoModifier)
                input.mouseClick(button, button.width - 32, button.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
            } },
            { until: () => ready(rows().length === 23, Theme.duration.slow + 80), then: () => {
                steady("a click on the chevron", foldTop)
                check(!hiddenAll.visible && !stale, "the hidden Show all never takes the pointer, so no stale tooltip")
                test.hiddenAll = null
                // The collapsed row under the pointer takes the hover as a whole: its chevron has no tooltip.
                check(!find(rows()[0], i => i.objectName === "messageDisclosure").tooltipWanted, "no tooltip on the row in the fold's place")
                // Shift Enter on a long fold shows every message at once.
                open(200, thread(200, 26))
            } },
            { until: () => ready(opened(23)), then: () => {
                test.foldTop = topOf(fold())
                find(fold(), i => i.objectName === "threadFold").forceActiveFocus(Qt.TabFocusReason)
                watch(fold())
                input.keyClick(Qt.Key_Return, Qt.ShiftModifier, -1)
            } },
            { until: () => ready(rows().length === 23, Theme.duration.slow + 80), then: () => {
                steady("Shift Enter", foldTop)
                check(topOf(rows()[0]) === foldTop, "Shift Enter: the first row takes the fold's place")
                pane.height = 300
                placesMatch("Shift Enter")
                pane.flickable.contentY += 700
                placesMatch("Shift Enter, scrolled")
                // The fold in the reader's bottom 64 px: the reader scrolls only to show the first row.
                pane.height = 170
                open(300, thread(300, 26))
            } },
            { until: () => ready(opened(23)), then: () => {
                const f = fold()
                bottom64(f)
                click(find(f, i => i.objectName === "threadFold"))
            } },
            { until: () => ready(rows().length === 10, Theme.duration.slow + 80), then: () => {
                const view = pane.flickable
                const first = rows()[0]
                check(view.contentY > contentY, "the reader scrolled")
                check(Math.abs(topOf(first) + first.height - view.height) < 1, "just enough to show the first new row: its bottom is at "
                      + (topOf(first) + first.height) + " of " + view.height)
                // Two quick clicks in the bottom 64 px: each step scrolls, and the reader only moves on.
                open(400, thread(400, 40))
            } },
            { until: () => ready(opened(37)), then: () => {
                const f = fold()
                bottom64(f)
                test.scrolls = [contentY]
                test.scrolling = true
                test.again = true
                click(find(f, i => i.objectName === "threadFold"))
            } },
            { until: () => ready(rows().length === 20, Theme.duration.slow + 80), then: () => {
                test.scrolling = false
                check(scrolls[scrolls.length - 1] > contentY, "two quick steps: the reader scrolled")
                check(scrolls.every((y, i) => i === 0 || y >= scrolls[i - 1]), "two quick steps: the reader only scrolls down, got " + scrolls.join(" "))
                // After the motion the scroll is yours: you scroll up, a row opens, the reader stays.
                pane.flickable.contentY = contentY
                reading.setChoice("open", rows()[0].messageId, true)
            } },
            { until: () => ready(!rows()[0].collapsed, Theme.duration.slow + 80), then: () => {
                check(pane.flickable.contentY === contentY, "after the motion, the page growing does not scroll the reader: "
                      + pane.flickable.contentY + " ≠ " + contentY)
                // A card above the fold grows during a step (a body that measures late): the fold
                // stays where it is on screen.
                pane.height = 200
                open(600, thread(600, 26))
            } },
            { until: () => ready(opened(23)), then: () => {
                const f = fold()
                pane.flickable.contentY = 40
                test.foldTop = topOf(f)
                watch(f)
                click(find(f, i => i.objectName === "threadFold"))
                reading.setChoice("open", 600, true)
            } },
            { until: () => ready(rows().length === 10 && stack.openMessages[600] === true, Theme.duration.slow + 80), then: () => {
                test.watched = null
                const grown = Array.from(stack.liveCards).find(c => c.messageId === 600)
                check(!grown.collapsed && pane.flickable.contentY > 40, "the card above opened and the reader moved with it")
                check(tops.every(t => Math.abs(t - foldTop) < 0.5), "the fold's top stays at " + foldTop + " while the card above grows, got " + tops.join(" "))
                // A scroll by hand ends the hold of the fold; the page then holds its new top card.
                test.before = pane.held
                pane.flickable.flick(0, -800)
            } },
            { until: () => ready(pane.held !== before), then: () => pane.flickable.cancelFlick() },
            { until: () => ready(!pane.flickable.moving), then: () => {
                check(pane.held === stack.itemAt(pane.flickable.contentY), "after the scroll, the page holds its top card")
                // One address for several people (notifications@github.com): no face shows its photo,
                // which would be the relay's, the same for everyone.
                pane.height = 800
                open(700, thread(700, 26).map(m => Object.assign(m, { sender: { name: m.from, email: "notifications@example.com" } })))
            } },
            { until: () => ready(opened(23)), then: () => {
                const group = find(stack, i => i.foldSenders !== undefined && i.visible)
                check(group.foldSenders.length >= 3 && group.foldSenders.every(s => s.email === ""),
                      "a shared address gives no photo: " + JSON.stringify(group.foldSenders))
                // 200 unread: no fold, and the older cards are made above over frames. The person
                // stops following (new mail, a click): the card at the top of the pane stays there.
                open(800, thread(800, 200).map(m => Object.assign(m, { unread: true })))
                pane.follow()
                test.midBuild = { until: () => stack.newestCard !== null && stack.firstCard > 60, then: () => {
                    pane.stay()
                    test.below = stack.itemAt(pane.flickable.contentY)
                    test.foldTop = topOf(below)
                } }
            } },
            { until: () => ready(test.midBuild === null) },
            { until: () => ready(stack.firstCard === 0, 100), then: () => {
                check(Math.abs(topOf(below) - foldTop) < 0.5, "the card at the top stays while older cards are made above it: "
                      + foldTop + " → " + topOf(below))
                // A wheel notch while older cards are made: the page moves one notch, no more.
                open(900, thread(2000, 200).map(m => Object.assign(m, { unread: true })))
                pane.follow()
                test.midBuild = { until: () => stack.newestCard !== null && stack.firstCard > 60, then: () => {
                    test.below = stack.itemAt(pane.flickable.contentY + 1)
                    test.foldTop = topOf(below)
                    wheel(120)
                } }
            } },
            { until: () => ready(test.midBuild === null) },
            { until: () => ready(stack.firstCard === 0 && !scroller().scrolling), then: () => {
                check(Math.abs(topOf(below) - foldTop - scroller().notch()) < 1, "one notch moves the page one notch: "
                      + (topOf(below) - foldTop) + " ≠ " + scroller().notch())
                // A message in the middle goes: only its card goes, and the page stays.
                test.foldTop = topOf(below)
                const messages = stack.messages.filter(m => m.id !== 2050)
                reading.observe(900, messages)
                stack.messages = messages
            } },
            { until: () => ready(stack.items.length === 199, 100), then: () => {
                check(below !== null && Math.abs(topOf(below) - foldTop) < 0.5,
                      "a change in the thread keeps its cards and the page: " + foldTop + " → " + topOf(below))
                // A scroll that ends after the next thread opened does not stop it following.
                wheel(120)
                open(1100, thread(3000, 30))
                pane.follow()
            } },
            { until: () => ready(!scroller().scrolling, 100), then: () => {
                check(pane.following, "the next thread still follows its newest message")
                // Holding the top item is cheap: it runs at each scroll start and each touchpad event.
                // The fastest of 5 batches: on a busy machine another process can stop a batch.
                let fastest = Infinity
                for (let batch = 0; batch < 5; batch++) {
                    const start = Clock.micros()
                    for (let i = 0; i < 20; i++) pane.stay()
                    fastest = Math.min(fastest, (Clock.micros() - start) / 20 / 1000)
                }
                check(fastest < 2, "a hold takes " + fastest + " ms")
                // At the bottom of the page, a card above the held one goes: the held card stays.
                pane.height = 200
                pane.follow()
            } },
            { until: () => ready(pane.flickable.contentY > 0, 100), then: () => {
                pane.stay()
                test.below = pane.held
                test.foldTop = topOf(below)
                const messages = stack.messages.filter(m => m.id !== 3000)
                reading.observe(1100, messages)
                stack.messages = messages
            } },
            { until: () => ready(stack.items.length === 3, 100), then: () => {
                check(below !== null && below.messageId !== 3000 && Math.abs(topOf(below) - foldTop) < 0.5,
                      "a card going above the held one at the bottom of the page: " + foldTop + " → " + topOf(below))
                Theme.motionScale = 0
            } },
        ]
    }
    Component.onCompleted: open(1, thread(1, 26))
}
