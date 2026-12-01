import QtCore
import QtQuick
import QtTest
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Captures of the Updates artboard's states (Hyperbox Screens canvas, artboard Updates;
// artboard Updates) on the real window (Main.qml) in the demo, islands layout, with a
// fake update source in place of the `Updates` bridge (no network, no Velopack). The out file's
// name picks the state, the theme and the window size:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/UpdatesApp.qml <dir>/ready-dark-1440x900.png 1440 900 dark
// States: the artboard's state names (about, checking, downloading, ready, ready-menu, available,
// package-available, source, …). offer-available, offer-ready and package-offer show the inverted
// toast of a new version over the mail.
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property string out: args[2]
    readonly property var parts: String(out).split("/").pop().replace(/\.png$/, "").match(/^([\w-]+)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    readonly property string theme: parts[2]
    readonly property int windowWidth: Number(parts[3])
    readonly property int windowHeight: Number(parts[4])

    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Settings { id: updatePrefs; location: AppInfo.settingsFile; category: "updates" }
    Component.onCompleted: {
        look.setValue("theme", test.theme)
        look.setValue("layout", "islands")
        look.setValue("motion", "full")
        look.sync()
        const s = test.state
        updatePrefs.setValue("checkAutomatically", !s.endsWith("check-off"))
        updatePrefs.setValue("installAutomatically", !["available", "offer-available", "package-offer", "available-menu", "palette-available", "switch-focus"].includes(s))
        updatePrefs.setValue("lastChecked", Date.now() - 12 * 60000)
        updatePrefs.setValue("lastRunVersion", s === "updated" ? "0.0.9" : AppInfo.version)
        updatePrefs.setValue("restartVersion", s.startsWith("install-failed") ? "9.9.9" : "")
        updatePrefs.setValue("failToastFor", s === "install-failed-about" ? "9.9.9" : "")
        // Only the offer states show the new version's toast.
        updatePrefs.setValue("offerDismissed", s.includes("offer") ? 0 : Date.now())
        updatePrefs.setValue("notesJson", JSON.stringify({ [AppInfo.version]: [
            "The first release: one window for mail, calendar and booking links on every Linux desktop.",
            "An AppImage for every distribution, and the AUR package hyperbox-bin.",
            "Your mail stays on this computer. Passwords stay in the system keyring."] }))
        updatePrefs.sync()
        mainLoader.active = true
    }
    Loader {
        id: mainLoader
        active: false
        sourceComponent: Main { width: test.windowWidth; height: test.windowHeight }
    }
    readonly property var main: mainLoader.item
    TestEvent { id: input }

    // The bridge as the state needs it.
    QtObject {
        id: fake
        readonly property bool pkg: test.state.startsWith("package")
        property string kind: test.state === "source" ? "source" : pkg ? "package" : "appimage"
        property string state: ({
            about: "idle", "switch-focus": "idle", "check-off": "idle", checking: "checking", available: "available",
            "available-focus": "available", "available-menu": "available", "palette-available": "available",
            downloading: "downloading", "downloading-offline": "downloading", ready: "ready", "ready-focus": "ready",
            "ready-rail": "ready", "ready-menu": "ready", palette: "ready", "palette-check": "idle", restarting: "ready",
            updated: "idle", failed: "failed", "failed-auto": "idle", "install-failed": "ready", "install-failed-about": "ready",
            offline: "idle", "version-copied": "idle", "package-current": "idle", "package-available": "available",
            "package-copied": "available", "package-explained": "available", "package-installed": "installed",
            "package-check-off": "idle", source: "unsupported", "offer-available": "available", "offer-ready": "ready",
            "package-offer": "available"
        })[test.state] ?? "idle"
        property string newVersion: ["idle", "checking", "failed", "unsupported"].includes(state) ? "" : "9.9.9"
        property real newSize: 12373196
        property string released: "2026-11-28T10:00:00Z"
        property string newNotesJson: "[]"
        property real progress: 0.36
        readonly property real now: Format.now ?? Date.now()
        property real lastChecked: now - (test.state.endsWith("check-off") ? 3 * 86400000 : test.state === "failed-auto" ? 86400000 : 12 * 60000)
        property real nextCheck: new Date(2026, 10, 29, 18, 40).getTime()
        property bool lastCheckFailed: test.state === "failed-auto"
        property bool installsOnQuit: true
        property string explanation: test.state === "package-explained" ? "Update Hyperbox with your package manager: sudo dnf upgrade hyperbox" : ""
        property string command: pkg && test.state !== "package-explained" ? "yay -Syu hyperbox-bin" : ""
        property string packageLabel: test.state === "package-explained" ? "" : pkg ? "AUR" : ""
        property string packageSource: test.state === "package-explained" ? "" : pkg ? "the AUR" : ""
        function checkNow() {}
        function downloadNow() {}
        function setSettings(check, install) {}
        function restoreLastChecked(ms) {}
        function prepareRestart() {}
        function refreshInstalled() {}
    }

    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children ?? []) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    Item { id: probe; parent: test.main ? test.main.contentItem : null; readonly property var overlay: T.Overlay.overlay }
    function overlay() { return { visible: true, children: [main.contentItem, probe.overlay].filter(i => !!i) } }
    function named(name) { return find(overlay(), i => i.objectName === name) }
    function shell() { return find(main.contentItem, i => i.compose !== undefined && i.openGlobalMore !== undefined) }
    function moreButton() { return named("workspaceMore") }
    function shoot() {
        main.contentItem.grabToImage(result => {
            if (!result.saveToFile(test.out)) console.error("cannot write " + test.out)
            Qt.quit()
        })
    }

    readonly property bool mail: state.includes("offer") || ["ready-rail", "ready-menu", "available-menu", "palette", "palette-check", "palette-available", "updated", "install-failed"].includes(state)

    function prepare() {
        const u = main.updates
        u.source = fake
        if (state === "offline" || state === "downloading-offline") u.offline = true
        if (state === "restarting") u.restarting = true
        if (!mail) main.openSettingsSection(qsTr("General"))
        // The states below show the mouse path: the nav keeps no keyboard ring.
        Qt.callLater(() => (named("checkAutomaticallySwitch") ?? named("copyVersion"))?.forceActiveFocus(Qt.MouseFocusReason))
    }
    function act() {
        const s = state
        const pages = () => find(overlay(), i => i.updateStatus !== undefined && i.focusUpdates !== undefined)
        if (s === "ready-menu" || s === "available-menu") {
            moreButton().forceActiveFocus(Qt.TabFocusReason)
            input.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
        } else if (s === "ready-rail") {
            input.mouseMove(moreButton(), 20, 20, -1, Qt.NoButton, Qt.NoModifier)
        } else if (s.startsWith("palette")) {
            shell().openCommandPalette()
            for (const key of [Qt.Key_U, Qt.Key_P, Qt.Key_D]) input.keyClick(key, Qt.NoModifier, -1)
        } else if (s === "updated") {
            shell().compose.showToast({ message: qsTr("Hyperbox is updated to %1").arg(AppInfo.version), action: qsTr("What is new") }, () => {})
        } else if (s === "install-failed") {
            shell().compose.showToast({ message: qsTr("Hyperbox %1 did not install").arg("9.9.9"), action: qsTr("Details"), tone: "error" }, () => {})
        } else if (s === "switch-focus") {
            named("installAutomaticallySwitch").forceActiveFocus(Qt.TabFocusReason)
        } else if (s === "checking" || s === "failed") {
            pages().updateStatus.checkButton.forceActiveFocus(Qt.TabFocusReason)
        } else if (s === "downloading") {
            pages().updateStatus.statusItem.forceActiveFocus(Qt.TabFocusReason)
        } else if (["ready-focus", "available-focus", "install-failed-about", "restarting", "package-installed"].includes(s)) {
            pages().updateStatus.primaryButton.forceActiveFocus(Qt.TabFocusReason)
        } else if (s === "package-copied") {
            const b = pages().updateStatus.commandField.button
            b.forceActiveFocus(Qt.TabFocusReason)
            input.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
        } else if (s === "version-copied") {
            const b = named("copyVersion")
            b.forceActiveFocus(Qt.TabFocusReason)
            input.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
        }
    }

    property double mark: 0
    function since(ms) { return Date.now() - mark > ms }
    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 20000
        steps: [
            { what: "the window is up", until: () => !!test.main && !!test.main.contentItem && !!test.shell(), then: () => { test.main.width = test.windowWidth; test.main.height = test.windowHeight } },
            { what: "its size", until: () => test.main.width === test.windowWidth && test.main.height === test.windowHeight },
            { what: "the mail is there", until: () => !!test.shell().mailboxChosen, then: () => { test.prepare(); test.mark = Date.now() } },
            { what: "the page", until: () => test.since(700), then: () => { test.act(); test.mark = Date.now() } },
            { what: "settled", until: () => test.since(900) && (!test.state.includes("offer") || test.since(1800) && test.shell().compose.toast.opened),
              then: () => test.shoot() }
        ]
    }
}
