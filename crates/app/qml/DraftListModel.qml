import QtQuick

// Compose saves are the editable copy. A server message is its mirror only when
// its Account, stable Message-ID and immutable remote location match our journal.
KeyedListModel {
    id: root
    property var local: []
    property var server: []
    property bool hasOlderServerDrafts: false
    property var owned: []
    property var accounts: []
    property real scope: -1
    property bool active: false

    readonly property var replyThreads: {
        const threads = {}
        for (const d of local) {
            if (d.thread > 0 && d.kind !== "new") threads[d.thread] = true
        }
        return threads
    }
    entries: {
        if (!active) return []
        const rows = []
        function mirrorKey(account, messageId, remote) { return JSON.stringify([account, messageId, remote]) }
        const mirrors = new Set(owned.map(p =>
            mirrorKey(p.account, p.messageId ?? "", p.location)))
        function add(d, isLocal) {
            if (scope >= 0 && scope !== d.account) return
            const owner = accounts.find(a => a.id === d.account)
            const key = d.account + "/" + d.id
            rows.push({
                entryKey: (isLocal ? "local/" : "server/") + key,
                draftId: isLocal ? String(d.id) : "", serverMessage: isLocal ? -1 : d.id,
                accountId: d.account, account: owner?.tone ?? 1,
                from: d.to.length ? qsTr("To %1").arg(d.to.join(", ")) : qsTr("No recipients"),
                avatarName: d.to[0] || "?",
                subject: d.subject || qsTr("No subject"), snippet: d.snippet || "",
                date: d.updated, status: "draft"
            })
        }
        // Page the merged timeline. An old local draft must not sit above an unseen
        // newer server page just because we already have its text on this device.
        const oldest = hasOlderServerDrafts && server.length ? server[server.length - 1].updated : -Infinity
        for (const d of local)
            if (d.updated >= oldest) add(d, true)
        for (const d of server) {
            // Editing a foreign draft makes a local copy tied to that original location.
            if (!mirrors.has(mirrorKey(d.account, d.messageId, d.remote))
                    && !mirrors.has(mirrorKey(d.account, "", d.remote))) add(d, false)
        }
        return rows.sort((a,b) => b.date - a.date || a.entryKey.localeCompare(b.entryKey))
    }
}
