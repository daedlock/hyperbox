import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui

// Capture driver for the long thread fold (HB-152, artboards LongThread, LongThreadNarrow): the
// demo's "Q4 offsite" thread (26 messages, in Gmail's Travel folder) in the whole app. The out file's name
// picks the scenario, and the driver saves its stills and motion frames next to it:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/LongThread.qml /tmp/lt/<scenario>.png 1280 800 dark
// Scenarios: states (folded, hover, focus, pressed, step, all; a frame each), step (Show 10 more),
// last and lastmouse (the step that empties the fold, by Enter and by a click on the chevron: the
// crossfade, over duration-base), showall (Show all), bottom (a fold in the reader's bottom 64 px;
// run it at 1280 × 240). Motion frames run at 1/8 speed, so each grab lands at its point of the
// curve: <scenario>-p000.png … -p100.png at 0, 10, 20, 30, 40, 50, 70 and 100 % of duration-slow
// (duration-base for the last step). The driver prints the fold's top on screen for every frame
// of the motion: it must not change.
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800
    TestEvent { id: input }

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string scenario: out.replace(/^.*\//, "").replace(/\.png$/, "")
    readonly property string folder: out.replace(/[^/]*$/, "")
    readonly property real slow: 8

    AppShell { id: shell; anchors.fill: parent }

    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        return null
    }
    function fold() { return find(shell.messageStack, i => i.objectName === "threadFold" && i.visible) }
    function showAll() { return find(shell.messageStack, i => i.objectName === "threadFoldShowAll" && i.visible) }
    function foldTop() {
        const f = fold()
        return f ? Math.round(f.mapToItem(shell.readerPane, 0, 0).y * 100) / 100 : NaN
    }
    function save(item, name) {
        pending++
        item.grabToImage(result => {
            result.saveToFile(folder + scenario + "-" + name + ".png")
            pending--
        })
    }
    property int pending: 0
    readonly property string subject: "Q4 offsite: venue and agenda"
    function row(subject) {
        for (let i = 0; i < shell.threads.threadCount; i++)
            if (shell.threads.data(shell.threads.index(i, 0), 0x0100 + 2) === subject) return i
        return -1
    }

    // The fold's top on screen in each frame of a motion.
    property var tops: []
    FrameAnimation {
        id: watch
        onTriggered: test.tops.push(test.foldTop())
    }
    function report(what) {
        const shown = tops.filter(t => !isNaN(t))
        console.log(scenario + " " + what + ": " + tops.length + " frames, fold top " + Math.min(...shown) + " … " + Math.max(...shown))
        tops = []
    }

    // Each step waits until `ready` holds, then runs `run` after `wait` ms.
    property int step: 0
    property var steps: []
    Timer {
        id: tick
        interval: 16
        repeat: true
        running: true
        property real since: 0
        onTriggered: {
            const s = test.steps[test.step]
            if (!s) {
                if (test.pending === 0) { running = false; test.busy = false }
                return
            }
            if (s.ready && !s.ready()) { since = 0; return }
            if (since === 0) since = Date.now()
            if (Date.now() - since < (s.wait ?? 0)) return
            since = 0
            test.step++
            s.run?.()
        }
    }
    // Motion frames: the click, then grabs at points of duration-slow (ease-standard moves most
    // in its first quarter, so the early points are close together).
    readonly property var points: [0, 10, 20, 30, 40, 50, 70, 100]
    function motion(press, duration = Theme.duration.slow) {
        const d = duration * slow
        const list = [{ run: () => { tops = []; watch.running = true; press(); save(test.Window.window.contentItem, "p000") } }]
        for (let i = 1; i < points.length; i++) {
            const name = "p" + String(points[i]).padStart(3, "0")
            const end = i === points.length - 1
            list.push({ wait: d * (points[i] - points[i - 1]) / 100 + (end ? 100 : 0), run: () => {
                save(test.Window.window.contentItem, name)
                if (end) { watch.running = false; report("motion") }
            } })
        }
        return list
    }
    function click(item) { input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }

    Component.onCompleted: {
        const open = [
            { ready: () => shell.threads.threadCount === 16, run: () => shell.go(shell.nav.accounts[0].id, "", "Travel") },
            { ready: () => row(test.subject) >= 0, run: () => shell.listPane.listView.currentIndex = row(test.subject) },
            // A compact window opens the reader page from the row (LongThreadNarrow).
            { wait: 300, run: () => { if (shell.compact) click(shell.listPane.listView.currentItem) } },
            { ready: () => shell.thread?.subject === test.subject && fold() !== null, wait: 400 },
        ]
        const scenarios = {
            states: [
                { run: () => save(test.Window.window.contentItem, "folded") },
                { run: () => input.mouseMove(fold(), 200, 20, -1, Qt.NoButton, Qt.NoModifier) },
                { wait: Theme.timing.delayTooltip + 300, run: () => save(test.Window.window.contentItem, "hover") },
                { run: () => { input.mouseMove(shell, 5, 795, -1, Qt.NoButton, Qt.NoModifier); fold().forceActiveFocus(Qt.TabFocusReason) } },
                { wait: 300, run: () => save(test.Window.window.contentItem, "focus") },
                { run: () => { input.mouseMove(showAll(), 10, 10, -1, Qt.NoButton, Qt.NoModifier) } },
                { wait: Theme.timing.delayTooltip + 300, run: () => save(test.Window.window.contentItem, "showallhover") },
                { run: () => input.mousePress(fold(), 200, 20, Qt.LeftButton, Qt.NoModifier, -1) },
                { wait: 100, run: () => save(test.Window.window.contentItem, "pressed") },
                { run: () => input.mouseRelease(fold(), 200, 20, Qt.LeftButton, Qt.NoModifier, -1) },
                { wait: 600, run: () => { input.mouseMove(shell, 5, 795, -1, Qt.NoButton, Qt.NoModifier); save(test.Window.window.contentItem, "step") } },
                { run: () => { fold().forceActiveFocus(Qt.TabFocusReason); input.keyClick(Qt.Key_Return, Qt.ShiftModifier, -1) } },
                { wait: 800, run: () => save(test.Window.window.contentItem, "all") },
            ],
            step: [{ run: () => Theme.motionScale = slow }].concat(motion(() => click(fold()))),
            last: [
                { run: () => click(fold()) },
                { wait: 500, run: () => click(fold()) },
                { wait: 500, run: () => { Theme.motionScale = slow; shell.forceActiveFocus(); fold().forceActiveFocus(Qt.TabFocusReason) } },
                { wait: 300 },
            ].concat(motion(() => input.keyClick(Qt.Key_Return, Qt.NoModifier, -1), Theme.duration.base)),
            // The pointer on the fold's chevron, where the first row's chevron comes.
            lastmouse: [
                { run: () => click(fold()) },
                { wait: 500, run: () => click(fold()) },
                { wait: 500, run: () => { const f = fold(); input.mouseMove(f, f.width - 32, f.height / 2, -1, Qt.NoButton, Qt.NoModifier) } },
                { wait: Theme.timing.delayTooltip + 400, run: () => { save(test.Window.window.contentItem, "hovered"); Theme.motionScale = slow } },
            ].concat(motion(() => { const f = fold(); input.mouseClick(f, f.width - 32, f.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }, Theme.duration.base)).concat([
                // After the tooltip delay: the row under the still pointer shows no tooltip.
                { wait: Theme.timing.delayTooltip + 300, run: () => save(test.Window.window.contentItem, "after") },
            ]),
            showall: [{ run: () => Theme.motionScale = slow }].concat(motion(() => click(showAll()))),
            bottom: [
                // The first message opens, so the page is taller than the reader; then the page
                // scrolls until the fold's top is 50 px above the reader's bottom.
                { run: () => click(find(shell.messageStack, i => i.messageStackCard === true && i.collapsed && i.visible)) },
                { wait: 600, run: () => {
                    const f = shell.readerPane.flickable
                    f.contentY = Math.max(f.originY, f.contentY + fold().mapToItem(f, 0, 0).y - (f.height - 50))
                    console.log("bottom: fold top " + Math.round(fold().mapToItem(f, 0, 0).y) + " of " + f.height + ", contentY " + f.contentY)
                } },
                { wait: 300, run: () => { Theme.motionScale = slow; save(test.Window.window.contentItem, "before") } },
            ].concat(motion(() => click(fold()))),
        }
        steps = open.concat(scenarios[scenario] ?? [{ run: () => console.error("unknown scenario " + scenario) }])
    }
}
