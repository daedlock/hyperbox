import QtQuick
import Hyperbox
import Hyperbox.Ui

// The mail sync status: each account's sync state, the problem the banner shows, the footer's
// status and activities, and an account's health mark. AppShell makes one and keeps its inputs.
QtObject {
    required property var threads
    required property real scope
    // The open folder's name, for "Refreshing Inbox".
    required property string place
    required property var accountSyncs
    required property var firstSyncs

    // Each account's sync state: [{ id, name, tone, state, reason, retryAt, retryEvery }].
    readonly property var syncStates: JSON.parse(MailService.accountStatesJson)
    readonly property var scopeState: scope < 0 ? null : syncStates.find(a => a.id === scope) ?? null
    readonly property string viewStatus: scopeState === null ? MailService.status
        : ({ idle: qsTr("Synced just now"), syncing: qsTr("Syncing…"), offline: qsTr("Offline"),
             busy: qsTr("Waiting for the server"), failed: qsTr("Sync failed"), signIn: qsTr("Sign in needed"),
             blocked: qsTr("Mail paused") })[scopeState.state] ?? ""
    // The account problem the banner shows: one at a time, the one that matters most first (no
    // network, then a server that fails or asks to wait, then a failed sync, as Geary orders them).
    readonly property var problem: ["offline", "signIn", "blocked", "busy", "failed"].map(k => syncStates.find(a => a.state === k && (scope < 0 || a.id === scope))).find(a => a !== undefined) ?? null
    // A problem the account page's card fixes, in the footer: the account and the short cause.
    readonly property string fixStatus: !problem || !problem.fix ? ""
        : ({ outlookImap: qsTr("%1: IMAP is off"), fastmailPlan: qsTr("%1: password not accepted"),
             adminConsent: qsTr("%1: mail paused"),
             bridgeCert: problem.declined ? qsTr("%1: paused") : qsTr("%1: Bridge certificate changed") })[problem.fix].arg(problem.name)
    // Account sync and selected-folder pages can be active independently. By account id; the Board
    // gives those of its columns.
    property var folderRequests: JSON.parse(threads.folderRequestsJson || "{}")
    readonly property var syncActivities: {
        if (threads.searching || problem) return []
        const rows = []
        for (const account of syncStates) {
            if (scope >= 0 && account.id !== scope) continue
            const page = folderRequests[account.id]
            const progress = firstSyncs.find(s => s.id === account.id)
            if (page === undefined && account.state !== "syncing") continue
            let details = []
            if (page !== undefined)
                details.push(page ? qsTr("Fetching older messages in %1").arg(place) : qsTr("Refreshing %1").arg(place))
            if (account.state === "syncing") {
                if (account.phase === "folders") details.push(qsTr("Checking the folder list"))
                else if (account.phase === "headers" || progress) details.push(qsTr("Fetching message headers"))
                else if (account.phase === "changes") details.push(qsTr("Checking for mailbox changes"))
                else if (!details.length) details.push(qsTr("Preparing to sync"))
                if (progress) {
                    const n = progress.messages.toLocaleString(Format.locale, "f", 0)
                    details.push(progress.total > 0
                        ? qsTr("%1 of about %2 messages synced").arg(n).arg(progress.total.toLocaleString(Format.locale, "f", 0))
                        : (progress.messages === 1 ? qsTr("1 message synced") : qsTr("%1 messages synced").arg(n)))
                }
            }
            rows.push({ name: account.name, tone: account.tone, detail: details.join("\n") })
        }
        return rows
    }
    // The open view syncs: the footer's "Syncing…".
    readonly property bool syncing: syncActivities.length > 0

    // A refresh the person asked for (the list's button) runs until each account it woke has
    // ended one round. Another account's round, or one more round that the wake queued, does
    // not hold it.
    readonly property bool refreshing: refreshWaits.length > 0
    property var refreshWaits: []
    property var refreshStarted: []
    function askRefresh() {
        const woken = syncStates.filter(a => (scope < 0 || a.id === scope)
            && ["idle", "syncing", "offline", "failed"].includes(a.state))
        refreshWaits = woken.map(a => a.id)
        // A round that already runs ends the wait: the wake runs one more, in the background.
        refreshStarted = woken.filter(a => a.state === "syncing").map(a => a.id)
        refreshStart.restart()
    }
    onSyncStatesChanged: {
        if (!refreshWaits.length) return
        const started = refreshStarted.slice()
        const waits = refreshWaits.filter(id => {
            const state = syncStates.find(a => a.id === id)?.state
            if (state === "syncing") {
                if (!started.includes(id)) started.push(id)
                return true
            }
            return state !== undefined && !started.includes(id)
        })
        refreshStarted = started
        refreshWaits = waits
    }
    // An account the wake did not start (it went offline again at once) ends the wait.
    property Timer refreshStart: Timer {
        interval: 2000
        onTriggered: refreshWaits = refreshWaits.filter(id => refreshStarted.includes(id))
    }
    readonly property bool allOffline: syncStates.length > 0 && syncStates.every(a => a.state === "offline")
    // S6 and S11: a sign-in, offline, certificate or failed sync shows on its account; offline
    // only while another account works (else the banner says it for all).
    function health(account) {
        const s = syncStates.find(x => x.id === account.id)
        if (accountSyncs.some(f => f.id === account.id)) return { health: "syncing", healthText: qsTr("Syncing…") }
        if (!s) return {}
        if (s.fix === "outlookImap") return { health: "signIn", healthText: qsTr("IMAP is off") }
        if (s.fix === "fastmailPlan") return { health: "signIn", healthText: qsTr("Password not accepted") }
        if (s.fix === "adminConsent") return { health: "signIn", healthText: qsTr("Mail needs approval") }
        if (s.fix === "bridgeCert") return { health: "cert", healthText: qsTr("Bridge certificate changed") }
        if (s.state === "signIn") return { health: "signIn", healthText: qsTr("Sign-in expired") }
        if (s.state === "offline" && !allOffline) return { health: "offline", healthText: qsTr("Not reachable") }
        if (s.state === "failed") return { health: "failed", healthText: qsTr("Could not sync") }
        return {}
    }
    // When the account tries again: "Next try in 42 s." from the server's wait, repeated while
    // the server says the same; empty when the wait is not known.
    function nextTry(account, now) {
        if (account.retryAt <= 0) return ""
        const at = nextTryAt(account, now)
        const seconds = Math.ceil((at - now) / 1000)
        return seconds <= 90 ? qsTr("Next try in %1 s.").arg(seconds)
            : qsTr("Next try at %1.").arg(new Date(at).toLocaleTimeString(Format.locale, Locale.ShortFormat))
    }
    // The next try in ms: the server's wait, repeated while the server says the same.
    function nextTryAt(account, now) {
        const every = account.retryEvery * 1000
        let at = account.retryAt
        if (at <= now && every > 0) at += Math.ceil((now - at + 1) / every) * every
        return at
    }
}
