import QtQuick
import Hyperbox.Ui

// The words of Settings › AI that several pages share: how long ago, and an agent's one-line
// summary ("All 3 accounts · can send from Gmail · used just now").
//     AgentWords { id: words; columns: Agents.columns }  words.summary(agent)
QtObject {
    // The accounts now: [{ id, name, calendar }].
    property var columns: []

    // "just now", "5 minutes ago", "2 hours ago", "3 days ago".
    function ago(ms) {
        const minutes = Math.floor((Date.now() - ms) / 60000)
        if (minutes < 2) return qsTr("just now")
        if (minutes < 60) return qsTr("%n minutes ago", "", minutes)
        const hours = Math.floor(minutes / 60)
        if (hours < 24) return qsTr("%n hours ago", "", hours)
        return qsTr("%n days ago", "", Math.floor(hours / 24))
    }
    function made(ms) {
        const day = new Date(ms)
        const today = new Date()
        return day.toDateString() === today.toDateString() ? qsTr("made today")
            : qsTr("made on %1").arg(day.toLocaleDateString(Format.locale, "MMMM d"))
    }
    // "Used just now", or when it was made for an agent that never connected.
    function lastUse(agent) {
        return agent.used > 0 ? qsTr("used %1").arg(ago(agent.used)) : made(agent.made)
    }
    function join(names) {
        return names.length < 2 ? (names[0] ?? "") : qsTr("%1 and %2").arg(names.slice(0, -1).join(", ")).arg(names[names.length - 1])
    }
    // The accounts where the agent may do `action` (with its base).
    function where(agent, action, base) {
        return columns.filter(c => {
            const have = agent.access.accounts[String(c.id)] ?? []
            return have.includes(action) && have.includes(base)
        }).map(c => c.name)
    }
    function summary(agent) {
        const reads = columns.filter(c => {
            const have = agent.access.accounts[String(c.id)] ?? []
            return have.includes("read") || have.includes("see")
        })
        const scope = reads.length === 0 ? qsTr("No accounts")
            : reads.length === columns.length && columns.length > 1 ? qsTr("All %n accounts", "", columns.length)
            : join(reads.map(c => c.name))
        const sends = where(agent, "send", "read")
        const can = sends.length > 0 ? qsTr("can send from %1").arg(join(sends))
            : ({ read: qsTr("read only"), organize: qsTr("read and organize"), all: qsTr("everything") })[agent.preset] ?? qsTr("custom access")
        return [scope, can, lastUse(agent)].join(" · ")
    }
}
