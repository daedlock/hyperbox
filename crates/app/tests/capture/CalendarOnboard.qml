import QtQuick
import Hyperbox
import Hyperbox.Ui

// Capture driver for the calendar page with no calendar (artboard CalendarOnboard), on a fake
// calendar model: no account, browser or network. The out file's name picks the phase (start,
// waiting, syncing, done, denied, wrong, offline, password) and "many" for two Google accounts.
// "password": a Gmail calendar is on and Fastmail's page asks for its app password. "wrong": the
// Google page chose another account; with "scoped", the Gmail calendar is on and Work's page says it. The scene moves
// (motion scale 1) and the grab waits `at` ms ("at1500"), so a still shows the motion as the
// artboard's renders do.
//   hyperbox-capture file://$PWD/crates/app/tests/capture/CalendarOnboard.qml /tmp/onboard/waiting-many-at1200.png 1280 800 dark
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string name: out.replace(/^.*\//, "")
    readonly property string phase: ["waiting", "syncing", "done", "denied", "wrong", "offline", "password"].find(p => name.includes(p)) ?? "start"
    readonly property bool scoped: name.includes("scoped")
    readonly property bool many: name.includes("many") || scoped
    readonly property int at: Number((name.match(/at(\d+)/) ?? [0, 1500])[1])

    CalendarWeekPage {
        id: week
        anchors.fill: parent
        demoMode: false
        weekModel: fake
        openUrl: url => true
    }

    QtObject {
        id: fake
        property string initialDate: "2026-11-30"
        property bool onlineMode: test.phase !== "offline"
        property bool loading: false
        property string error: ""
        property string weekJson: "{}"
        property bool connected: false
        property bool synced: false
        signal calendarStatus(string key, string state, string message)
        signal openConsent(string url)
        signal refreshFinished(string key, string start, string state, string message, real retryAfterSeconds)

        function loadWeek(start, scope, hidden) {
            const accounts = [{ key: "a:1", name: "Gmail", address: "you@example.com", tone: 1, google: true,
                                connected: connected, calendars: synced ? [{ key: "c:1", name: "Personal", shade: 1, writable: true }] : [] }]
            if (test.phase === "password" || test.scoped) {
                accounts[0].connected = true
                accounts[0].calendars = [{ key: "c:1", name: "Personal", shade: 1, writable: true }]
            }
            if (test.phase === "password") {
                accounts.push({ key: "a:5", name: "Fastmail", address: "me@fastmail.example", tone: 2, google: false, caldav: true,
                                service: "Fastmail", passwordHelp: "https://www.fastmail.example/settings/apps", connected: false, calendars: [] })
            }
            if (test.many)
                accounts.push({ key: "a:2", name: "Work", address: "you@north.example", tone: 3, google: true, connected: false, calendars: [] })
            weekJson = JSON.stringify({ startDate: start, events: [], accounts: accounts })
        }
        function loadMonth(start, scope, hidden) { loadWeek(start, scope, hidden) }
        function connectCalendar(key) {}
        function cancelConsent() {}
        function refreshWeek(start, key) {}
    }

    Timer {
        id: drive
        interval: 300
        running: true
        onTriggered: {
            Theme.motionScale = 1
            if (test.phase === "waiting") {
                fake.calendarStatus("a:1", "authorizing", "")
                fake.openConsent("https://accounts.example.com/consent")
            } else if (test.phase === "password") {
                week.chooseScope("a:5")
                fake.calendarStatus("a:5", "password", "")
            }
            else if (test.phase === "denied") fake.calendarStatus("a:1", "consentFailed", "Calendar access was declined.")
            else if (test.phase === "wrong") {
                if (test.scoped) week.chooseScope("a:2")
                fake.calendarStatus(test.scoped ? "a:2" : "a:1", "wrongAccount", "other@example.com")
            }
            else if (test.phase === "syncing" || test.phase === "done") {
                fake.connected = true
                fake.calendarStatus("a:1", "connected", "")
                fake.refreshFinished("a:1", "", "syncing", "", 0)
                if (test.phase === "done") {
                    fake.synced = true
                    fake.refreshFinished("a:1", "", "synced", "", 0)
                    week.reload()
                }
            }
            hold.start()
        }
    }
    Timer {
        id: hold
        interval: test.at
        onTriggered: test.busy = false
    }
}
