import QtQuick
import Hyperbox

// The window's side of the agents' settings tools (docs/adr/0023). QtCore Settings keeps its
// values in memory, so an agent never writes the settings file: it asks the window, which
// changes the same Settings objects that Settings uses, and the window shows the change at once.
// Requests come from `Agents.windowRequested`; each gets one answer, `Agents.answerWindow`.
//     AgentSettings { source: window.mailOpen ? Agents : null; stores: ({ appearance: … }) }
// Ops: `read` { keys: [[category, name]] } → { values }, `write` { values: [[category, name,
// value]] } → { before }, `themes` (the theme files changed) → {}.
QtObject {
    id: root

    // Agents, once the mail store is open.
    property QtObject source: null
    // category → the window's Settings object of that category.
    property var stores: ({})
    // After a write, for the side effects that a Settings page does next to its own write.
    signal written(string category, string name, var value)
    // After a request's writes, once per category: pages that keep their own copy read again.
    signal changed(string category)

    function store(category) {
        const s = stores[category]
        if (!s) throw new Error("Hyperbox has no settings named " + category + ".")
        return s
    }
    // A declared property is the live value; any other key is read from the file's cache.
    function read(category, name) {
        const s = store(category)
        const value = name in s ? s[name] : s.value(name, null)
        return value === undefined ? null : value
    }
    function write(values) {
        const before = values.map(([category, name]) => read(category, name))
        const changed = []
        for (const [category, name, value] of values) {
            if (value === null || value === undefined) continue
            const s = store(category)
            if (name in s) s[name] = value
            // Written at once: the composer and the other Settings objects read the file.
            s.setValue(name, value)
            root.written(category, name, value)
            if (!changed.includes(category)) changed.push(category)
        }
        for (const category of changed) root.changed(category)
        return before
    }
    function run(op, args) {
        switch (op) {
        case "read": return { values: args.keys.map(([category, name]) => read(category, name)) }
        case "write": return { before: write(args.values) }
        case "themes":
            Themes.reload()
            return {}
        }
        throw new Error("Hyperbox cannot do " + op + " in the window.")
    }

    readonly property Connections _requests: Connections {
        target: root.source
        function onWindowRequested(request, op, args) {
            let answer
            try { answer = { ok: root.run(op, JSON.parse(args)) } }
            catch (e) { answer = { error: String(e.message ?? e) } }
            root.source.answerWindow(request, JSON.stringify(answer))
        }
    }
}
