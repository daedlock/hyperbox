// Driver for hyperbox-bench: runs the Inbox screen on the real display, plays one scenario after
// the other, and records the time between frames. Prints "BENCH <json>" and quits.
// Arguments: [rows] [scenario,scenario…] (all scenarios by default; idle always runs, for the refresh)
// [soak options as JSON] (tools/soak.py: the soak's length, its cycle and the Accounts it adds)
import QtQuick
import Hyperbox
import Hyperbox.Ui

Window {
    id: root

    readonly property var args: Qt.application.arguments
    readonly property int rows: args.length > 1 ? Number(args[1]) : 10000
    readonly property var only: args.length > 2 ? ["idle"].concat(args[2].split(",")) : null
    readonly property var view: shell.listPane.listView
    readonly property var soakOptions: args.length > 3 ? JSON.parse(args[3]) : null

    // Milliseconds between frames while a scenario records: GUI ticks (FrameAnimation) and
    // presented frames (frameSwapped, sent from the render thread).
    property var ticks: []
    property var swaps: []
    property real lastTick: -1
    property real lastSwap: -1
    property bool recording: false
    // The `background` scenario hides the window: no frame is forced then.
    property bool backgrounded: false
    property var results: []

    width: 1600
    height: 1000
    visible: true
    color: Theme.canvas
    title: "hyperbox-bench"

    // As in Main.qml: a theme change cross-fades over the stage.
    ThemeStage {
        id: stage
        anchors.fill: parent
        AppShell {
            id: shell
            anchors.fill: parent
        }
    }

    // Keeps a frame coming every refresh, so idle time between scenario steps is measured too. Not
    // in the soak or the background: a rest there is a real rest, with no frame unless the app
    // draws one.
    FrameAnimation {
        running: !soak.running && !root.backgrounded
        onTriggered: {
            const now = Clock.micros()
            if (root.recording && root.lastTick >= 0)
                root.ticks.push((now - root.lastTick) / 1000)
            root.lastTick = now
        }
    }
    onFrameSwapped: {
        const now = Clock.micros()
        if (recording && lastSwap >= 0)
            swaps.push((now - lastSwap) / 1000)
        lastSwap = now
        if (recording && pending && pending()) {
            latencies.push((now - since) / 1000)
            pending = null
        }
        if (recording && resizeTracking) {
            if (!resizeDocument) resizeDocument = readerDocument(shell)
            if (resizeDocument) resizeFrames.push([resizeDocument.width, resizeDocument.layoutWidth, root.width, shell.readerPane.width])
        }
    }

    // The calendar, for its gesture scenarios. As in Main.qml, the page is made in the background
    // while mail shows and is kept hidden; the first open only shows it.
    Loader {
        id: calendar
        anchors.fill: parent
        asynchronous: true
        visible: false
        sourceComponent: CalendarWeekPage {}
    }
    function showCalendar(mode) {
        calendar.asynchronous = false // finishes a page still being made
        stage.visible = false
        calendar.visible = true
        calendar.item.changeView(mode)
    }
    function hideCalendar() {
        calendar.visible = false
        stage.visible = true
    }
    // Two-finger swipes through the platform path (WheelInput), as Wayland sends them: a begin,
    // one update per frame at `fingerSpeed` finger px/s for `swipeMs`, an end. Each swipe goes the
    // other way, so the calendar stays near its first range.
    property real fingerSpeed: 600
    property int swipeMs: 260
    property int swipeSide: -1
    function calendarSwipe(horizontal) {
        const p = calendar.item.mapToItem(null, calendar.width * 0.6, calendar.height * 0.6)
        fingers.at = p
        fingers.horizontal = horizontal
        fingers.left = swipeMs
        fingers.rest = 0
        swipeSide = -swipeSide
        WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, Clock.micros() / 1000)
        fingers.start()
    }
    FrameAnimation {
        id: fingers
        property point at
        property bool horizontal: true
        property real left: 0
        property real rest: 0
        onTriggered: {
            const t = Clock.micros() / 1000
            rest += root.swipeSide * root.fingerSpeed * frameTime
            const d = Math.trunc(rest)
            rest -= d
            if (d) WheelInput.sendAt(at.x, at.y, horizontal ? d : 0, horizontal ? 0 : d, horizontal ? 12 * d : 0, horizontal ? 0 : 12 * d, Qt.ScrollUpdate, true, 0, t)
            left -= frameTime * 1000
            if (left <= 0) {
                stop()
                WheelInput.sendAt(at.x, at.y, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, t)
            }
        }
    }
    // A Shift+wheel notch: one range.
    function notch() {
        const p = calendar.item.mapToItem(null, calendar.width * 0.6, calendar.height * 0.6)
        swipeSide = -swipeSide
        WheelInput.sendAt(p.x, p.y, 0, 0, 0, swipeSide * 120, Qt.NoScrollPhase, false, Qt.ShiftModifier, Clock.micros() / 1000)
    }

    // A tooltip that opens and closes on cue, for the overlay transition.
    Tooltip {
        id: tip
        parent: shell.listPane
        delay: 0
        text: qsTr("Archive")
        kbd: "E"
    }

    NumberAnimation {
        id: scrollDown
        target: root.view
        property: "contentY"
        from: 0
        to: 15000
        duration: 5000 // 3000 px/s
    }
    function toggleFirstMessage() {
        const first = shell.messages[0]
        if (!first) return
        if (shell.openMessages[first.id]) shell.collapseMessage(first.id)
        else shell.openMessage(first.id)
    }
    // The reader's scrolling page: ReaderPane.flickable.
    function readerPage(item) {
        if (item.flickable !== undefined && item.toolbar !== undefined) return item.flickable
        for (const child of item.children) {
            const found = readerPage(child)
            if (found) return found
        }
        return null
    }
    // Down and up the open thread at about 1000 px/s, after the first page has loaded. The page is
    // found when the scenario starts: a binding to readerPage() walks the whole item tree again on
    // every change of any `children` (each list row made), and stalled the other scenarios.
    property Item readerFlickable: null
    SequentialAnimation {
        id: scrollReader
        loops: Animation.Infinite
        PauseAnimation { duration: 1000 }
        NumberAnimation { target: root.readerFlickable; property: "contentY"; to: 600; duration: 600 }
        NumberAnimation { target: root.readerFlickable; property: "contentY"; to: 0; duration: 600 }
    }
    // The page (MailDocument) on show in the reader, found once when the scenario starts: the page
    // of a visible body (HtmlBody), not one on the stack's shelf, which keeps its width.
    function readerDocument(item) {
        if (!item.visible) return null
        if (item.page !== undefined && item.pool !== undefined) return item.page
        for (const child of item.children) {
            const found = readerDocument(child)
            if (found) return found
        }
        return null
    }
    // The window 700 px narrower and back over 2 s, with an HTML mail open: the page lays out
    // again at each width. `resizeFrames` holds the page's width and the width of the layout it
    // showed, per presented frame; the lag (frames between the two) prints at the end.
    property Item resizeDocument: null
    property var resizeFrames: []
    property bool resizeTracking: false
    function trackResize(on) {
        if (on) {
            resizeDocument = null
            resizeFrames = []
        } else {
            reportResize()
        }
        resizeTracking = on
    }
    SequentialAnimation {
        id: resizeWindow
        NumberAnimation { target: root; property: "width"; to: 900; duration: 1000 }
        NumberAnimation { target: root; property: "width"; to: 1600; duration: 1000 }
    }
    function reportResize() {
        // The lag of a frame: how many frames back the item had the width its layout shows, or
        // passed through it between two presented frames (the item's width is read once per
        // frame; a layout can be for a width in between). A width never passed is left out.
        const frames = resizeFrames
        const lags = []
        let behind = 0
        let unsampled = 0
        const passed = (f, applied) => frames[f][0] === applied
            || (f > 0 && (frames[f - 1][0] - applied) * (frames[f][0] - applied) < 0)
        for (let f = 0; f < frames.length; f++) {
            const [width, applied] = frames[f]
            if (width !== applied) behind++
            let back = 0
            while (f - back >= 0 && !passed(f - back, applied)) back++
            if (f - back < 0) unsampled++
            else lags.push(back)
        }
        const sorted = lags.slice().sort((a, b) => a - b)
        const q = p => sorted.length ? sorted[Math.min(sorted.length - 1, Math.floor(p * sorted.length))] : 0
        const range = i => [Math.min(...frames.map(f => f[i])), Math.max(...frames.map(f => f[i]))]
        console.log("BENCH-RESIZE " + JSON.stringify({ frames: frames.length, behind, unsampled, lagP50: q(.5), lagP99: q(.99), lagMax: sorted[sorted.length - 1] ?? 0,
                                                       layouts: resizeDocument ? resizeDocument.layouts : -1,
                                                       pageWidth: range(0), windowWidth: range(2), paneWidth: range(3),
                                                       samples: frames.filter((_, i) => i % 25 === 0).map(f => [f[2], f[0], f[1]]) }))
        console.log("BENCH-RESIZE-FRAMES " + JSON.stringify(frames))
    }
    SequentialAnimation {
        id: resizeList
        loops: Animation.Infinite
        NumberAnimation { target: shell.listPane; property: "paneWidth"; to: Theme.listWidthMax; duration: 750 }
        NumberAnimation { target: shell.listPane; property: "paneWidth"; to: Theme.listWidthMin; duration: 750 }
    }

    // name, recorded ms, and what it does: once at the start, and every `every` ms. An
    // `explicit` scenario runs only when its name is asked for (it is long, or measures memory
    // only).
    readonly property var scenarios: allScenarios.filter(s => only ? only.includes(s.name) : !s.explicit)
    readonly property var allScenarios: [
        { name: "idle", ms: 2000 },
        { name: "scroll", ms: 5000, start: () => scrollDown.start(), stop: () => scrollDown.stop() },
        { name: "scroll-comfortable", ms: 5000,
          start: () => { shell.density = "comfortable"; view.positionViewAtBeginning(); scrollDown.start() },
          stop: () => { scrollDown.stop(); shell.density = "compact" } },
        { name: "density", ms: 3000, every: 500,
          start: () => view.positionViewAtIndex(400, ListView.Beginning),
          tick: () => shell.density = shell.density === "compact" ? "comfortable" : "compact",
          stop: () => shell.density = "compact" },
        { name: "flick", ms: 4500, every: 1500, tick: () => view.flick(0, -view.maximumFlickVelocity) },
        { name: "jump", ms: 3000, every: 100,
          tick: () => view.positionViewAtIndex(Math.floor(Math.random() * view.count), ListView.Beginning) },
        { name: "open-thread", ms: 4000, every: 250,
          start: () => view.positionViewAtBeginning(),
          tick: () => shell.listPane.currentIndex = (shell.listPane.currentIndex + 1) % 8 },
        // The reader: a collapsed message expands and collapses (MessageCard motion), and
        // the reader scrolls over an HTML mail (a web view per open card, docs/adr/0007).
        { name: "expand-message", ms: 4000, every: 500,
          start: () => shell.listPane.currentIndex = 0,
          tick: () => root.toggleFirstMessage() },
        // With `--rows 16`, rows 4 and 6 are the Ledgerly receipt and the Taskline digest (HTML).
        { name: "open-html", ms: 4000, every: 1000,
          tick: () => shell.listPane.currentIndex = shell.listPane.currentIndex === 4 ? 6 : 4 },
        { name: "scroll-html", ms: 4000,
          start: () => { shell.listPane.currentIndex = 6; root.readerFlickable = root.readerPage(shell); scrollReader.start() },
          stop: () => scrollReader.stop() },
        { name: "resize", ms: 2500,
          start: () => { shell.listPane.currentIndex = 6; root.trackResize(true); resizeWindow.start() },
          stop: () => { resizeWindow.stop(); root.width = 1600; root.trackResize(false) } },
        // The same reflow with no window resize: the list pane's width moves, and the reader pane
        // with it.
        { name: "resize-pane", ms: 3000,
          start: () => { shell.listPane.currentIndex = 6; root.trackResize(true); resizeList.start() },
          stop: () => { resizeList.stop(); shell.listPane.paneWidth = Theme.listWidth; root.trackResize(false) } },
        { name: "resize-list", ms: 3000, start: () => resizeList.start(),
          stop: () => { resizeList.stop(); shell.listPane.paneWidth = Theme.listWidth } },
        { name: "tooltip", ms: 3000, every: 300, tick: () => tip.visible = !tip.visible,
          stop: () => tip.visible = false },
        // The first load, again and again: no rows (skeleton after delay-skeleton), then
        // the rows, which replace the skeleton with a crossfade.
        { name: "skeleton", ms: 4200, every: 700,
          start: () => {
              view.positionViewAtBeginning()
              shell.listPane.loading = true
              shell.listPane.model = null
          },
          tick: () => shell.listPane.model = shell.listPane.model ? null : shell.threads,
          stop: () => {
              shell.listPane.model = shell.threads
              shell.listPane.loading = false
          } },
        { name: "theme", ms: 3000, every: 500,
          tick: () => stage.change(() => Theme.current = Theme.current === "dark" ? "light" : "dark"),
          stop: () => stage.change(() => Theme.current = "dark") },
        // Every thread in turn, as J does; `latency`: ms from the selection to the first frame
        // that shows the thread in the reader.
        { name: "open-all", ms: 6000, every: 120,
          start: () => { view.positionViewAtBeginning(); shell.listPane.currentIndex = 0 },
          tick: () => root.select((shell.listPane.currentIndex + 1) % view.count) },
        // Two minutes of reading: the next thread every 1.5 s, then two minutes at rest. Memory
        // checks sample the processes during both (a heap or a page pool that grows shows here,
        // not in a 6 s scenario; what the rest gives back shows whether the growth was cache).
        { name: "read", ms: 120000, every: 1500,
          start: () => { view.positionViewAtBeginning(); shell.listPane.currentIndex = 0 },
          tick: () => root.select((shell.listPane.currentIndex + 1) % view.count) },
        { name: "rest", ms: 120000 },
        // The thread with the most messages, all open, scrolled top to bottom at 2000 px/s.
        { name: "reader-scroll", ms: 4000,
          start: () => { root.select(root.longest()); readerScroll.restart() },
          stop: () => readerScroll.stop() },
        // The compact window (its own scenario, so the layout switch stays apart from the gestures).
        { name: "compact-open", ms: 1500,
          start: () => { shell.frameWidth = 600; shell.listPane.currentIndex = 0; shell.showPage(2) } },
        // Two-finger swipe back on the compact thread page (MailSwipe, the stack stills): a flick
        // that goes back, the push to the thread again, a short slow swipe that springs back.
        { name: "swipe-back", ms: 6000, every: 700,
          start: () => shell.showPage(2),
          tick: () => {
              root.cycle++
              if (shell.page !== 2) shell.showPage(2)
              else if (root.cycle % 3 === 1) root.swipe(4, 40, 0)
              else root.swipe(4, 8, 200)
          },
          stop: () => root.swipeSteps = [] },
        // The same pages as swipe-back with no gesture: back (Esc's path) and the push again.
        { name: "page-back", ms: 6000, every: 700,
          start: () => shell.showPage(2),
          tick: () => { if (shell.page !== 2) shell.showPage(2); else shell.navigateBack() } },
        { name: "compact-close", ms: 1500, start: () => shell.frameWidth = Qt.binding(() => shell.width) },
        // Two-finger swipes through the history on a wide window (MailSwipe, the BackChevron):
        // back and forward in turn, each one a flick that commits.
        { name: "history-swipe", ms: 6000, every: 700,
          start: () => { shell.listPane.currentIndex = 0; shell.listPane.currentIndex = 1 },
          tick: () => root.swipe(++root.cycle % 2 ? 4 : -4, 40, 0),
          stop: () => root.swipeSteps = [] },
        // E on the open thread; `latency`: ms from E to the first frame where the thread has left
        // the list and the reader shows another thread.
        { name: "archive", ms: 4000, every: 400,
          start: () => shell.listPane.currentIndex = 0,
          tick: () => root.archive() },
        // The calendar's gestures (opening it is a scenario of its own, so its cost stays apart).
        { name: "calendar-open", ms: 1500, start: () => root.showCalendar("week") },
        { name: "calendar-swipe", ms: 6000, every: 700, tick: () => root.calendarSwipe(true) },
        { name: "calendar-wheel", ms: 4000, every: 250, tick: () => root.notch() },
        { name: "calendar-month", ms: 1500, start: () => calendar.item.changeView("month") },
        { name: "calendar-month-swipe", ms: 6000, every: 700, tick: () => root.calendarSwipe(false), stop: () => root.hideCalendar() },
        // Hours of mixed use on Accounts that sync from a local IMAP server (tools/soak.py): read,
        // search, change mailbox and account, then rest; again until the end. No frame times are
        // kept (a frame list of hours); memory is what the soak measures.
        { name: "soak", ms: (soakOptions?.minutes ?? 120) * 60000, every: 1000, quiet: true, explicit: true,
          start: () => soak.begin(), tick: () => soak.tick(), stop: () => soak.end() },
        // The window hidden for 45 s, as in the tray or on another workspace: the app gives back
        // the caches of what does not show after 30 s (crates/app/src/memory.rs). No frames.
        { name: "background", ms: 45000, quiet: true, explicit: true,
          start: () => { root.backgrounded = true; root.visible = false },
          stop: () => { root.visible = true; root.backgrounded = false } },
    ]

    // The soak's cycle, a phase after the other: `read` opens the next thread every `readEvery`
    // s, `search` types a word of `words` and opens its results, `switch` goes through the
    // mailboxes of every account and the Unified Inbox, `rest` does nothing. Prints
    // "SOAK-PHASE <name> <cycle> <rows in the list> <sync status>" at the start of each phase.
    QtObject {
        id: soak
        property bool running: false
        readonly property var cycle: soakOptions?.cycle ?? { read: 120, search: 30, switch: 30, rest: 180 }
        readonly property var phases: ["read", "search", "switch", "rest"].filter(p => cycle[p] > 0)
        readonly property int readEvery: soakOptions?.readEvery ?? 3
        readonly property var words: soakOptions?.words ?? ["invoice", "meeting", "report"]
        readonly property var boxes: ["inbox", "archive", "sent", "trash", "spam"]
        property int count: 0     // cycles started
        property int second: 0    // in the cycle
        property string phase: ""
        property int step: 0      // in the phase
        function begin() {
            running = true
            count = 0
            second = 0
            phase = ""
        }
        function end() {
            running = false
            shell.listPane.search.text = ""
        }
        function phaseAt(s) {
            let t = 0
            for (const p of phases) {
                t += cycle[p]
                if (s < t) return p
            }
            return null
        }
        function tick() {
            let p = phaseAt(second)
            if (p === null) {
                second = 0
                p = phaseAt(0)
            }
            if (p !== phase || second === 0) {
                if (second === 0) count++
                phase = p
                step = 0
                console.log("SOAK-PHASE " + p + " " + count + " " + shell.threads.threadCount + " " + MailService.status)
                enter(p)
            }
            act(p)
            step++
            second++
        }
        function enter(p) {
            if (p === "read") shell.go(-1, "inbox", "")
            if (p === "rest") shell.listPane.search.text = ""
        }
        function act(p) {
            const n = view.count
            if (p === "read" && step % readEvery === 0 && n > 0)
                root.select((Math.max(0, shell.listPane.currentIndex) + 1) % n)
            else if (p === "search" && step % 10 === 0) {
                shell.listPane.search.text = words[(count + step / 10) % words.length]
                shell.applySearch()
            } else if (p === "search" && step % 10 === 4 && n > 0)
                root.select(0)
            else if (p === "search" && step % 10 === 7 && n > 1)
                root.select(1)
            else if (p === "switch" && step % 3 === 0) {
                // The Unified Inbox, then each account's mailboxes in turn.
                const accounts = shell.nav.accounts
                const k = step / 3
                const account = k % (accounts.length + 1)
                shell.go(account === accounts.length ? -1 : accounts[account].id, boxes[k % boxes.length], "")
            } else if (p === "switch" && step % 3 === 2 && n > 0)
                root.select(0)
        }
    }

    // The Accounts of the soak, added as the setup screen adds them; their first sync runs
    // while the soak starts.
    Connections {
        target: soakOptions?.accounts ? AccountSetup : null
        function onSaved(json) { console.log("SOAK-ACCOUNT " + json) }
    }
    function addSoakAccounts() {
        for (const a of soakOptions?.accounts ?? [])
            AccountSetup.save(JSON.stringify({ address: a.address, name: a.name, settings: a.settings, profile: "generic",
                                               certificate: { fingerprint: a.fingerprint } }), a.password, "")
    }

    // A two-finger touchpad swipe over the reader through Qt's platform input (WheelInput), one
    // event per 8 ms tick: ScrollBegin, `count` updates of `dx` finger px, ScrollEnd `pause` ms
    // after the last.
    property int cycle: 0
    property var swipeSteps: []
    Timer {
        id: swiper
        interval: 8
        repeat: true
        onTriggered: {
            const step = root.swipeSteps.shift()
            if (step) step()
            else stop()
        }
    }
    function swipe(dx, count, pause) {
        const p = shell.readerPane.mapToItem(null, shell.readerPane.width / 2, shell.readerPane.height / 2)
        const now = () => Clock.micros() / 1000
        const send = (pdx, phase) => WheelInput.sendAt(p.x, p.y, pdx, 0, 12 * pdx, 0, phase, true, 0, now())
        const steps = [() => send(0, Qt.ScrollBegin)]
        for (let i = 0; i < count; i++) steps.push(() => send(dx, Qt.ScrollUpdate))
        for (let i = 0; i < pause / 8; i++) steps.push(() => {})
        steps.push(() => send(0, Qt.ScrollEnd))
        swipeSteps = steps
        swiper.restart()
    }

    // --- Real-mail scenarios (a copy of real mail: HYPERBOX_DATA_DIR) ---
    property var latencies: []
    property real since: -1
    property var pending: null // () => bool: the change the next frame should show
    function select(i) {
        since = Clock.micros()
        pending = () => shell.thread !== null && shell.currentThread === shell.threads.threadId(i)
        shell.listPane.currentIndex = i
    }
    function archive() {
        const gone = shell.currentThread
        if (gone < 0) return
        since = Clock.micros()
        pending = () => shell.currentThread !== gone && shell.threads.rowOf(gone) < 0
                        && (shell.thread === null || shell.threadShown === shell.currentThread)
        shell.archive()
    }
    function longest() {
        let best = 0
        for (let i = 0; i < view.count; i++)
            if (shell.threads.data(shell.threads.index(i, 0), 0x0100 + 6) > shell.threads.data(shell.threads.index(best, 0), 0x0100 + 6))
                best = i
        return best
    }
    NumberAnimation {
        id: readerScroll
        target: shell.readerPane.flickable
        property: "contentY"
        from: 0
        to: Math.max(0, shell.readerPane.flickable.contentHeight - shell.readerPane.flickable.height)
        duration: Math.max(500, to / 2)
    }
    property int step: -1

    Timer {
        id: settle // between scenarios: nothing is recorded while the last one winds down
        interval: 500
        onTriggered: root.next()
    }
    Timer {
        id: ticker
        repeat: true
        onTriggered: root.scenarios[root.step].tick()
    }
    Timer {
        id: finish
        onTriggered: root.endScenario()
    }

    function next() {
        step += 1
        if (step >= scenarios.length) {
            console.log("BENCH " + JSON.stringify({ rows: rows, width: width, height: height, results: results }))
            Qt.quit()
            return
        }
        const s = scenarios[step]
        ticks = []
        swaps = []
        latencies = []
        pending = null
        lastTick = lastSwap = -1
        recording = !s.quiet
        console.log("BENCH-START " + s.name) // marks the Qt frame timing log lines of this scenario
        if (s.start) s.start()
        if (s.tick) {
            ticker.interval = s.every
            ticker.start()
        }
        finish.interval = s.ms
        finish.start()
    }

    function endScenario() {
        const s = scenarios[step]
        recording = false
        console.log("BENCH-END " + s.name)
        ticker.stop()
        if (s.stop) s.stop()
        results.push({ name: s.name, ticks: ticks, swaps: swaps, latency: latencies })
        settle.start()
    }

    Component.onCompleted: {
        Theme.current = "dark"
        shell.density = "compact" // over a value an earlier run stored
        addSoakAccounts()
    }
    // The demo syncs `rows` threads through the engine (hyperbox-bench sets HYPERBOX_DEMO_COPIES):
    // start when the first sync is done and the list has its first pages; at least 1.5 s, so the
    // window maps and the GPU warms up.
    Timer {
        property int waited: 0
        running: true
        repeat: true
        interval: 250
        onTriggered: {
            waited += interval
            // Real mail (no demo clock) is offline: it never shows "Synced just now", and it has its
            // rows from the first page.
            const ready = MailService.nowMs > 0
                ? MailService.status === "Synced just now" && shell.threads.threadCount >= 200
                : shell.threads.threadCount >= 1
            if (waited >= 1500 && (ready || waited > 120000)) {
                stop()
                console.log("BENCH-SYNCED " + waited + " ms, " + shell.threads.threadCount + " rows loaded")
                root.next()
            }
        }
    }
}
