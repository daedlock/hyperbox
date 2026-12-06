import QtQuick
import Hyperbox

// The update journey (artboard Updates) for every surface: the
// More dot and menu item, the palette, Settings › General and the toasts at start. It reads the
// `Updates` bridge (`source`; tests pass a fake) and keeps the two switches and the last check
// between runs in `prefs` (QtCore Settings, category "updates").
QtObject {
    id: flow

    property QtObject source: Updates
    required property QtObject prefs
    // MailService says the network is gone.
    property bool offline: false
    // The running version (AppInfo.version).
    property string version: AppInfo.version

    // "Restart to update" was pressed: the quit is running (U6).
    property bool restarting: false

    readonly property string kind: source.kind
    // What About calls a release that updates itself ("AppImage", "macOS app").
    readonly property string installLabel: Platform.installLabel
    // The AppImage and the macOS app bundle update themselves (the same Velopack flow).
    readonly property bool selfUpdating: kind === "selfUpdating"
    readonly property bool packaged: kind === "package"
    readonly property string newVersion: source.newVersion
    // "What's new" for the running version: the notes the feed gave when it was found, kept in
    // `prefs.notesJson` ({ version: [lines] }, the last three versions).
    readonly property var installedNotes: {
        try { return JSON.parse(prefs.notesJson)[version] ?? [] } catch (e) { return [] }
    }
    // The update this run tried to install with "Restart to update" did not install (U11).
    readonly property bool installFailed: prefs.restartVersion !== "" && prefs.restartVersion !== version
        && !upToDateWith(prefs.restartVersion)

    // One name for the journey's state, as the spec's ids: "unsupported" (S1), "checking" (U3),
    // "downloading" (U4), "ready" (U5), "restarting" (U6), "checkOff" (U14/P3), "available" (U15/P2),
    // "installed" (P4), "failed" (U10), "installFailed" (U11), "offline" (U12), "idle" (U1/U9/P1).
    readonly property string status: {
        const s = source.state
        if (s === "unsupported") return "unsupported"
        if (restarting) return "restarting"
        if (s === "checking" || s === "downloading" || s === "installed") return s
        if (s === "ready") return installFailed ? "installFailed" : "ready"
        if (s === "available") return "available"
        if (offline) return "offline"
        if (s === "failed") return "failed"
        return prefs.checkAutomatically ? "idle" : "checkOff"
    }
    // The More dot: Hyperbox can finish an update for you (the spec's dot rule).
    readonly property bool dot: status === "ready" || status === "installed" || status === "installFailed"
        || status === "available" && selfUpdating
    // More › "Update now" (U15) or "Restart to update" (U5, U11, P4); empty: no item.
    readonly property string menuAction: status === "available" && selfUpdating ? "update"
        : status === "ready" || status === "installed" || status === "installFailed" ? "restart" : ""

    // Raised for Settings › General (the palette's "Update now", "Details", the "What's new" toast):
    // the page opens and puts the focus where the spec says.
    signal aboutRequested(string focus)
    // The app quits with the update; `Main` runs its quit path.
    signal quitRequested()

    // The new version's call to action, for the toast and the desktop notification: "update"
    // (download it), "restart" (it is on disk), "details" (a package manager installs it), or "".
    readonly property string offer: status === "available" ? (selfUpdating ? "update" : "details")
        : status === "ready" || status === "installed" ? "restart" : ""
    readonly property string offerTitle: status === "available" ? qsTr("Hyperbox %1 is available").arg(newVersion)
        : status === "ready" ? qsTr("Hyperbox %1 is ready").arg(newVersion)
        : status === "installed" ? qsTr("Hyperbox %1 is installed").arg(newVersion) : ""
    readonly property string offerBody: offer === "update" ? qsTr("Update now to download it.")
        : offer === "restart" ? qsTr("Restart Hyperbox to use it.")
        : offer === "details" ? qsTr("Update it with your package manager.") : ""
    readonly property string offerAction: offer === "update" ? qsTr("Update now")
        : offer === "restart" ? qsTr("Restart to update")
        : offer === "details" ? qsTr("Details") : ""
    // Dismiss on the toast hides it for a day (`prefs.offerDismissed`, ms since the epoch).
    readonly property int snooze: 24 * 60 * 60 * 1000
    function offerSnoozed(now) { return now - prefs.offerDismissed < snooze }
    function dismissOffer() { prefs.offerDismissed = Date.now() }
    function takeOffer() {
        if (offer === "update") updateNow()
        else if (offer === "restart") restart()
        else if (offer === "details") {
            // The command is in Settings › About; the toast has done its work for today.
            dismissOffer()
            aboutRequested("command")
        }
    }

    function upToDateWith(v) {
        const parse = t => t.split(".").map(n => parseInt(n, 10) || 0)
        const a = parse(version), b = parse(v)
        for (let i = 0; i < 3; ++i) if (a[i] !== b[i]) return a[i] > b[i]
        return true
    }

    function check() { source.checkNow() }
    function updateNow() { source.downloadNow() }
    // "Restart to update": the quit path runs; `prepare` applies only if the quit happens.
    function restart() {
        prefs.restartVersion = newVersion
        quitRequested()
    }
    function prepare() {
        restarting = true
        source.prepareRestart()
    }
    function cancelRestart() {
        prefs.restartVersion = ""
    }

    // At start: the switches and the last check from the last run, and P4 when the window shows.
    Component.onCompleted: {
        source.setSettings(prefs.checkAutomatically, prefs.installAutomatically)
        source.restoreLastChecked(prefs.lastChecked)
    }
    readonly property Connections _sourceChanges: Connections {
        target: flow.source
        function onLastCheckedChanged() { flow.prefs.lastChecked = flow.source.lastChecked }
        function onNewNotesJsonChanged() {
            const lines = JSON.parse(flow.source.newNotesJson)
            if (flow.newVersion === "" || lines.length === 0) return
            let kept = {}
            try { kept = JSON.parse(flow.prefs.notesJson) } catch (e) {}
            kept[flow.newVersion] = lines
            const versions = Object.keys(kept)
            for (const v of versions.slice(0, Math.max(0, versions.length - 3))) delete kept[v]
            flow.prefs.notesJson = JSON.stringify(kept)
        }
    }
    readonly property Connections _prefChanges: Connections {
        target: flow.prefs
        function onCheckAutomaticallyChanged() { flow.source.setSettings(flow.prefs.checkAutomatically, flow.prefs.installAutomatically) }
        function onInstallAutomaticallyChanged() { flow.source.setSettings(flow.prefs.checkAutomatically, flow.prefs.installAutomatically) }
    }

    // The toast at start, once: "updated" (U8) or "didn't install" (U11); "" for none. `Main`
    // shows it when the window shows and no compose sheet is open, then calls `startToastShown`.
    readonly property string startToast: prefs.lastRunVersion !== "" && prefs.lastRunVersion !== version
        && upToDateWith(prefs.lastRunVersion) && !installFailed ? "updated"
        : installFailed && prefs.restartVersion !== prefs.failToastFor ? "installFailed" : ""
    function startToastShown() {
        if (startToast === "installFailed") prefs.failToastFor = prefs.restartVersion
        else {
            prefs.lastRunVersion = version
            prefs.restartVersion = ""
        }
    }
    function firstRun() {
        if (prefs.lastRunVersion === "") prefs.lastRunVersion = version
    }
}
