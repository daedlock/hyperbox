pragma Singleton
import QtQuick

// The person's own aliases, for every place that shows an address: `find(address)` is
// { address, real, on } for an alias, else null. The app sets `senders` (ComposeFlow.senders):
//     readonly property var known: AliasBook.find(email)
//     Icon { visible: known !== null; name: "alias" }
//     Tooltip { visible: known !== null && hover.hovered; text: AliasBook.about(known) }
QtObject {
    id: root

    property var senders: []

    // As text: the accounts come again with each sync, and nothing that shows an alias may be made
    // again for that.
    readonly property string drawn: {
        const known = {}
        for (const s of senders.filter(s => s.hosted)) {
            const real = senders.find(o => o.own && o.account === s.account)?.address ?? ""
            const alias = { address: s.address, real, on: s.hosted.enabled }
            // Older mail can name an address that the alias had.
            for (const a of [...(s.hosted.former ?? []), s.address]) known[a.toLowerCase()] = Object.assign({}, alias, { address: a })
        }
        return JSON.stringify(known)
    }
    readonly property var known: JSON.parse(drawn)

    function find(address) { return known[String(address ?? "").toLowerCase()] ?? null }
    // The first alias in a list of { email }.
    function among(people) {
        for (const p of people ?? []) {
            const alias = find(p.email)
            if (alias) return alias
        }
        return null
    }
    // Where the address already shows: "Alias of sam@example.com".
    function about(alias) {
        return !alias ? "" : alias.on ? qsTr("Alias of %1").arg(alias.real) : qsTr("Alias of %1, turned off").arg(alias.real)
    }
    // Where only a name shows: the alias too.
    function full(alias) {
        return !alias ? "" : alias.on ? qsTr("%1, alias of %2").arg(alias.address).arg(alias.real)
            : qsTr("%1, alias of %2, turned off").arg(alias.address).arg(alias.real)
    }
}
