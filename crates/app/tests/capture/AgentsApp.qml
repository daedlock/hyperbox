import QtCore
import QtQuick
import QtQuick.Templates as T
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Captures of Settings › AI (Hyperbox Screens, board SettingsAgents) on the real window in the
// demo. Run it with a new scratch TMPDIR each time (the capture keeps its home there): it makes the board’s agents (Claude
// Code, Codex and Cursor) through Agents, as Settings does.
//   TMPDIR=<scratch> hyperbox-capture file://$PWD/crates/app/tests/capture/AgentsApp.qml <dir>/agent-dark-islands-1890x992.png 1890 992 dark
// Views: off, empty, list, listhover, paused, agent, agentpreset, agentfocus, agentbulk, agentone,
// agentpaused, agentremove, agenthyperbox (Change signatures and the Hyperbox group, scrolled to
// them), new, newother, command, commandcopied, commandother, connected.
// Motion (the AgentMotion boards), recorded as frames in <dir>/<name>/fNNN-<ms>.png, 8 times
// slower (<ms> is the time at normal speed): motionall (All on Delete), motionreadoff (Fastmail's
// Search and read off), motionpreset (Read only chosen), motionconnected (the agent connects).
// A capture cannot hold an agent's live connection or its past activity: the views that show
// them ("Connected", Recent activity) give the pages that data. Before it saves, the capture
// prints what LayoutAudit finds wrong ("layout: …" lines).
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property string out: args[2]
    readonly property var parts: String(out).split("/").pop().replace(/\.png$/, "").match(/^(\w+)-(dark|light)-(classic|islands)-(\d+)x(\d+)$/)
    readonly property string view: parts[1]
    readonly property string theme: parts[2]
    readonly property string layout: parts[3]
    readonly property int windowWidth: Number(parts[4])
    readonly property int windowHeight: Number(parts[5])

    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Component.onCompleted: {
        look.setValue("mode", test.theme)
        look.setValue("theme", "hyperbox")
        look.setValue("layout", test.layout)
        look.setValue("motion", "full")
        look.sync()
        mainLoader.active = true
    }
    Loader {
        id: mainLoader
        active: false
        sourceComponent: Main { width: test.windowWidth; height: test.windowHeight }
    }
    readonly property var main: mainLoader.item
    Item { id: probe; parent: test.main ? test.main.contentItem : null; readonly property var overlay: T.Overlay.overlay }
    LayoutAudit { id: audit }
    TestEvent { id: events }

    function find(item, test) {
        if (!item || !item.visible) return null
        if (test(item)) return item
        for (const child of item.children) {
            const found = find(child, test)
            if (found) return found
        }
        return null
    }
    function named(item, name) { return find(item, i => i.objectName === name) }
    function shell() { return find(main.contentItem, i => i.compose !== undefined && i.openGlobalMore !== undefined) }
    function pages() { return find(main.contentItem, i => i.sectionPages !== undefined && i.openAgent !== undefined) }

    // The board's agents: Claude Code connected and used just now (2 hours ago when paused),
    // Codex used 3 days ago, Cursor never.
    function live(agents) {
        const paused = test.view.endsWith("paused")
        const used = { "Claude Code": Date.now() - (paused ? 2 * 3600000 : 0), "Codex": Date.now() - 3 * 86400000, "Cursor": 0 }
        return agents.map(a => Object.assign({}, a, { connected: a.name === "Claude Code" && !paused, used: used[a.name] ?? a.used }))
    }
    // The board's access: Read only for Codex and Cursor; Claude Code's own mix.
    function seed() {
        const cols = JSON.parse(Agents.columnsJson)
        const all = ["read", "flags", "move", "trash", "draft", "send"]
        const mixed = [all.concat(["see", "add", "change", "answer"]), ["read", "flags", "move", "draft", "see"], ["read", "draft"]]
        const readOnly = () => ["read", "see"]
        const table = rows => {
            const accounts = {}
            cols.forEach((c, i) => accounts[String(c.id)] = rows(c, i))
            return JSON.stringify({ accounts: accounts, later: [] })
        }
        Agents.setAllowed(!test.view.endsWith("paused") && test.view !== "off")
        if (test.view === "off" || test.view === "empty") return
        test.queue = [() => Agents.connectAgent("Codex", "codex", table(readOnly)),
                      () => Agents.connectAgent("Cursor", "other", table(readOnly))]
        Agents.connectAgent("Claude Code", "claude", table((c, i) => mixed[i] ?? ["read"]))
    }
    readonly property var activity: [
        { id: 901, icon: "archive", text: qsTr("Archived 12 threads"), accounts: "Gmail", at: Date.now() - 2 * 60000, undoable: true, undone: false, open: null },
        { id: 902, icon: "send", text: qsTr("Sent “Re: Lunch on Friday” to lina@example.com"), accounts: "Gmail · you approved it", at: Date.now() - 3600000, undoable: false, undone: false, open: null },
        { id: 903, icon: "pencil", text: qsTr("Wrote the draft “Q4 numbers”"), accounts: "Fastmail", at: Date.now() - 3600000, undoable: false, undone: false, open: "drf_0b5e8c1e-6a0e-4d55-9a49-1c1b1c1b1c11" },
        { id: 904, icon: "search", text: qsTr("Read 8 threads"), accounts: "Gmail and Fastmail", at: Date.now() - 3700000, undoable: false, undone: false, open: null },
        { id: 905, icon: "search", text: qsTr("Read 2 threads"), accounts: "Gmail", at: Date.now() - 7200000, undoable: false, undone: false, open: null }
    ]

    function open() {
        const p = pages()
        if (["off", "empty", "list", "listhover", "paused"].includes(view)) return
        const claude = p.aiAgents.find(a => a.name === "Claude Code")
        if (view.startsWith("agent") || view.startsWith("motion") && view !== "motionconnected") {
            p.openAgent(claude.id)
            return
        }
        if (view.startsWith("new")) {
            p.connectAgent()
            if (view === "newother") Qt.callLater(() => { p.connectPage.kind = "other"; p.connectPage.nameField.text = "Cursor" })
            return
        }
        const other = view === "commandother"
        p.agentCommand = { agent: claude.id, name: other ? "Cursor" : "Claude Code", kind: other ? "other" : "claude", key: "hbk_7Q2fM4xRkT9vLw3NpA8sYc5D" }
        p.aiView = "command"
    }
    // After the page is up: the state each view shows.
    function arrange() {
        const p = pages()
        arranged = true
        p.aiPage.agents = live(p.aiAgents)
        if (view.startsWith("agent") || view.startsWith("motion") && p.agent) {
            p.agentPage.agent = live([p.agent])[0]
            p.agentPage.activity = activity
            if (view === "agentone") {
                p.agentPage.columns = p.aiColumns.slice(0, 1)
                p.agentPage.activity = activity.slice(0, 3)
            }
        }
        if (view === "agentpreset") events.mouseClick(named(p.agentPage, "agentPreset").trigger, 20, 12, Qt.LeftButton, Qt.NoModifier, -1)
        if (view === "agentfocus") {
            const grid = named(p.agentPage, "agentAccessGrid")
            grid.forceActiveFocus(Qt.TabFocusReason)
            p.agentPage.table.moveTo(3, 1)
            const box = named(p.agentPage, "box:trash/later")
            events.mouseMove(box, 7, 7, -1, Qt.NoButton, Qt.NoModifier)
        }
        if (view === "agentbulk") {
            const box = named(p.agentPage, "box:trash/all")
            events.mouseClick(box, 7, 7, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (view === "agentremove") named(p.agentPage, "removeAgent").clicked()
        if (view === "agenthyperbox") {
            // Stored through Agents, as the table does: Change signatures for Gmail, two
            // Hyperbox boxes; then the page scrolls to the end of the table.
            const access = JSON.parse(JSON.stringify(p.agent.access))
            access.accounts[String(p.aiColumns[0].id)].push("signatures")
            access.hyperbox = ["appearance", "compose"]
            Agents.setAccess(p.agent.id, JSON.stringify(access))
            const f = p.agentPage.flickable
            const end = named(p.agentPage, "box:privacy/all").mapToItem(f.contentItem, 0, 0).y
            f.contentY = Math.max(0, Math.min(f.contentHeight - f.height, end - f.height + 140))
        }
        if (view === "listhover") events.mouseMove(named(p.aiPage, "agentRow"), 200, 30, -1, Qt.NoButton, Qt.NoModifier)
        if (view === "connected") p.commandPage.connected = true
        if (view === "commandcopied") p.commandPage.copyField.copy()
    }
    // The motion views: the change, recorded.
    readonly property int slow: 8
    readonly property string frames: out.replace(/\.png$/, "")
    property int frame: 0
    property double recordStart: 0
    Timer {
        id: recorder
        interval: 16
        repeat: true
        onTriggered: {
            const ms = Math.round((Date.now() - test.recordStart) / test.slow)
            if (ms > 700) { stop(); test.shoot(); return }
            test.main.contentItem.grabToImage(r => r.saveToFile(test.frames + "/f" + String(test.frame++).padStart(3, "0") + "-" + String(ms).padStart(4, "0") + ".png"))
        }
    }
    function act() {
        const p = pages()
        Theme.motionScale = slow
        recordStart = Date.now()
        recorder.start()
        if (view === "motionall") events.mouseClick(named(p.agentPage, "box:trash/all"), 7, 7, Qt.LeftButton, Qt.NoModifier, -1)
        if (view === "motionreadoff") events.mouseClick(named(p.agentPage, "box:read/" + String(p.aiColumns[1].id)), 7, 7, Qt.LeftButton, Qt.NoModifier, -1)
        if (view === "motionpreset") p.agentPage.table.choosePreset("read")
        if (view === "motionconnected") p.commandPage.connected = true
    }
    function shoot() {
        audit.run(main, probe.overlay)
        main.contentItem.grabToImage(result => {
            if (!result.saveToFile(test.out)) console.error("cannot write " + test.out)
            Qt.quit()
        })
    }

    // The answers to the seed: each new agent's key.
    property int keys: 0
    Connections {
        target: test.main ? Agents : null
        function onKeyMade() {
            test.keys += 1
            // One after another, so the list keeps the board's order.
            const next = test.queue.shift()
            if (next) next()
        }
        // A change made on the page shows with the board's live state.
        function onAgentsJsonChanged() {
            // After the pages read the new agents.
            Qt.callLater(() => {
                const p = test.pages()
                if (test.arranged && p && (test.view.startsWith("agent") || test.view.startsWith("motion")) && p.agent) p.agentPage.agent = test.live([p.agent])[0]
            })
        }
    }
    property var queue: []
    property bool arranged: false

    property double mark: 0
    function since(ms) { return Date.now() - mark > ms }
    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 20000
        steps: [
            { what: "the window is up", until: () => !!test.main && !!test.main.contentItem && !!test.shell(), then: () => { test.main.width = test.windowWidth; test.main.height = test.windowHeight } },
            { what: "its size", until: () => test.main.width === test.windowWidth && test.main.height === test.windowHeight },
            { what: "the mail is there", until: () => !!test.shell().mailboxChosen, then: () => { test.main.openSettingsSection(qsTr("AI")) } },
            { what: "the accounts are read", until: () => !!test.pages() && JSON.parse(Agents.columnsJson).length > 0, then: () => test.seed() },
            { what: "the agents are made", until: () => test.view === "off" || test.view === "empty" || test.pages().aiAgents.length === 3 && test.keys === 3,
              then: () => { test.pages().closeAi(); test.open(); test.mark = Date.now() } },
            { what: "the page is up", until: () => test.since(600), then: () => { test.arrange(); test.mark = Date.now() } },
            { what: "settled", until: () => test.since(1400), then: () => test.view.startsWith("motion") ? test.act() : test.shoot() }
        ]
    }
}
