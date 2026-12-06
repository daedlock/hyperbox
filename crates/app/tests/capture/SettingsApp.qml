import QtCore
import QtQuick
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Captures of each Settings page on the real window (Main.qml) in the demo. The out file's name
// picks the page, the theme, the layout and the window size:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/SettingsApp.qml <dir>/appearance-dark-islands-1890x992.png 1890 992 dark
// Pages: the section names in lowercase (general, appearance, accounts, notifications, privacy,
// booking, about), "account" (the first account's page) and "home" (Settings as it opens: in a
// narrow window, the section list). A state after a "+" sets up the page first: accounts+note (a
// new sync window), account+N (the account at index N), privacy+blocked, booking+off,
// booking+loading, booking+unreachable, booking+paused, booking+calError. Page "switch" records the change from the first section to
// the second as frames in <dir>/<name>/fNNN-<ms>.png. The motion runs 8 times slower (the
// offscreen clock runs ahead of the wall clock); <ms> is the time at normal speed.
// Before it saves, the capture prints what LayoutAudit finds wrong in the layout ("layout: …" lines).
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property string out: args[2]
    readonly property var parts: String(out).split("/").pop().replace(/\.png$/, "").match(/^([\w+]+)-(dark|light)-(classic|islands)-(\d+)x(\d+)$/)
    readonly property string page: parts[1].split("+")[0]
    readonly property string state: parts[1].split("+")[1] ?? ""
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

    function find(item, test) {
        if (!item || !item.visible) return null
        if (test(item)) return item
        for (const child of item.children) {
            const found = find(child, test)
            if (found) return found
        }
        return null
    }
    function shell() { return find(main.contentItem, i => i.compose !== undefined && i.openGlobalMore !== undefined) }
    function pages() { return find(main.contentItem, i => i.sectionPages !== undefined && i.openAccount !== undefined) }
    function open() {
        if (page === "home") {
            main.showSettings(Qt.OtherFocusReason)
        } else if (page === "switch") {
            main.openSettingsSection(qsTr("General"))
        } else if (page === "account") {
            main.openSettingsSection(qsTr("Accounts"))
            Qt.callLater(() => pages().openAccount(JSON.parse(MailService.accountsJson)[Number(state || 0)].id))
        } else {
            if (page === "booking" && state !== "") Booking.useDemo(state)
            if (page === "privacy" && state === "blocked") Qt.callLater(() => pages().privacy.blockRemoteImages = true)
            if (state === "note") Qt.callLater(() => pages().windowChosen = "90")
            if (state.startsWith("mac")) Qt.callLater(() => test.useMac(state))
            main.openSettingsSection(page.charAt(0).toUpperCase() + page.slice(1))
        }
    }
    // A system state on any desktop, as SystemSetup reads it on macOS:
    // mac_<notifications>_<login>_<mail>[_nobadge], such as general+mac_off_approval_other or
    // notifications+mac_on_on_hyperbox_nobadge. Notifications: on, off, quiet or unasked.
    QtObject {
        id: fakeSystem
        property string defaultMail: "ok"
        readonly property string mailHandler: "Mail"
        property string login: "ok"
        readonly property bool loginItem: false
        property string notifications: "ok"
        property bool bannersOff: false
        property string badge: "ok"
        readonly property string tray: "unknown"
        readonly property bool trayOptional: true
        readonly property bool opensSettings: true
        function refresh() {}
        function askNotifications() {}
        function makeDefaultMail() {}
        function openSettings(check) {}
    }
    function useMac(state) {
        const [, notifications, login, mail, badge] = state.split("_")
        fakeSystem.notifications = { on: "ok", off: "needsYou", quiet: "needsYou", unasked: "unasked" }[notifications] ?? "ok"
        fakeSystem.bannersOff = notifications === "quiet"
        fakeSystem.login = login === "approval" ? "needsYou" : "ok"
        fakeSystem.defaultMail = mail === "hyperbox" ? "ok" : "needsYou"
        fakeSystem.badge = notifications !== "on" ? "unknown" : badge === "nobadge" ? "needsYou" : "ok"
        pages().system = fakeSystem
    }
    function shoot() {
        audit.run(main, probe.overlay)
        main.contentItem.grabToImage(result => {
            if (!result.saveToFile(test.out)) console.error("cannot write " + test.out)
            Qt.quit()
        })
    }

    readonly property int slow: 8
    readonly property string frames: out.replace(/\.png$/, "")
    property int frame: 0
    Timer {
        id: recorder
        interval: 16
        repeat: true
        onTriggered: {
            const ms = Math.round((Date.now() - test.mark) / test.slow)
            if (ms > 400) { stop(); test.shoot(); return }
            test.main.contentItem.grabToImage(r => r.saveToFile(test.frames + "/f" + String(test.frame++).padStart(3, "0") + "-" + String(ms).padStart(4, "0") + ".png"))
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
            { what: "the mail is there", until: () => !!test.shell().mailboxChosen, then: () => { test.open(); test.mark = Date.now() } },
            { what: "settled", until: () => test.since(1200), then: () => {
                if (test.page !== "switch") return test.shoot()
                Theme.motionScale = test.slow
                test.mark = Date.now()
                test.pages().openSection(test.pages().sections[1])
                recorder.start()
            } }
        ]
    }
}
