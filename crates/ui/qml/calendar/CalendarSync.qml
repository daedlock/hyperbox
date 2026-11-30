import QtQuick

// What the person sees about each calendar account's sync. The engine syncs every calendar in
// the background and sends the queued changes (contract v12b); this object only asks it to sync
// now (refreshWeek) and keeps the notices: Google consent, offline, retrying, failed.
QtObject {
    id: sync

    required property var model
    property bool active: false
    // The accounts in scope ({ key, address, connected }), all accounts, and the keys to sync.
    property var accounts: []
    property var scopedAccounts: []
    property var syncAccounts: []
    // The week starts ("yyyy-MM-dd") of the range on the screen.
    property var weeks: []
    // Reads the range again from the store.
    property var reload: () => {}
    signal consentStarted()
    // An account's calendar connected (Google gave it, or CalDAV opened).
    signal connected(string key)

    // Per account: the last result ({state, message}), `syncing` while a sync runs, and `asked`
    // when the person asked for it (only then the toolbar shows progress).
    property var states: ({})
    // Per account: how its connection stands ({state, message}): "authorizing", "consentFailed",
    // "wrongAccount" (Google; the message is the address chosen on Google's page), "password",
    // "noCalendar", "connectFailed" (CalDAV).
    property var consent: ({})
    property string authorizing: ""
    // The account whose CalDAV calendar connects now (no browser), or "".
    property string connecting: ""
    readonly property bool busy: scopedAccounts.some(a => states[a.key]?.syncing && states[a.key]?.asked)
    function noticeFor(key) { return consent[key] || states[key] || {} }
    readonly property var notices: accounts.filter(a => {
        if (a.key === authorizing) return true
        const state = noticeFor(a.key).state
        return scopedAccounts.includes(a) && ["failed", "offline", "retrying", "expired", "consentFailed", "wrongAccount"].includes(state)
    })

    function update(key, value) {
        const next = Object.assign({}, states)
        next[key] = value
        states = next
    }
    // Asks for a sync now: the calendar opened, the person asked, a notice's retry, a new
    // connection. The engine syncs its window; a week outside it is read on demand.
    function refreshDue(forceKey = "") {
        if (!active || !model.onlineMode) return
        for (const key of syncAccounts) {
            if (forceKey && forceKey !== "*" && forceKey !== key) continue
            if (consent[key]?.state === "authorizing") continue
            if (forceKey) update(key, Object.assign({}, states[key], {asked: true}))
            model.refreshWeek(weeks[0] ?? "", key)
        }
    }
    // A sync started or ended. `start` is the week of an on-demand read, else "".
    function refreshFinished(key, start, state, message, retryAfterSeconds) {
        const previous = states[key] || {}
        if (state === "syncing") {
            // The last notice stays while the sync runs: no flicker.
            update(key, Object.assign({}, previous, {syncing: true}))
            return
        }
        if (state === "superseded") {
            update(key, Object.assign({}, previous, {syncing: false, asked: false}))
            return
        }
        // "partial": some calendars synced and some did not; the message is quiet.
        if ((state === "synced" || state === "partial") && start) reload()
        update(key, state === "partial" ? {state: "synced"} : {state: state, message: message})
    }
    // Google asks in the browser; a CalDAV account signs in with its mail password, or with
    // `password` (its calendar's own app password) when that is not empty.
    function startConsent(account, password = "") {
        if (authorizing || connecting) return
        if (account.google) {
            consentStarted()
            model.connectCalendar(account.key)
        } else if (account.caldav) model.connectCaldav(account.key, password)
    }
    // The person left the account's notice (Back from its app password): the page starts again.
    function dismiss(key) {
        const next = Object.assign({}, consent)
        delete next[key]
        consent = next
    }
    function statusChanged(key, state, message) {
        const next = Object.assign({}, consent)
        if (["authorizing", "consentFailed", "wrongAccount", "password", "noCalendar", "connectFailed"].includes(state))
            next[key] = {state: state, message: message}
        else delete next[key]
        consent = next
        if (state === "authorizing") authorizing = key
        else if (authorizing === key) authorizing = ""
        if (state === "connecting") connecting = key
        else if (connecting === key) connecting = ""
        if (state === "connected") {
            update(key, {})
            connected(key)
            reload()
            Qt.callLater(refreshDue, key)
        }
    }
    onActiveChanged: if (active) refreshDue()
}
