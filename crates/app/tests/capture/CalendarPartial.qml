import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui

// Capture driver for the calendar with one account's calendar on and two off (artboard
// CalendarTurnOn, lever "partial"), on a fake calendar model: no account, browser or network.
// Gmail is on, Work (Google) and Fastmail (CalDAV) are off. The out file's name picks the state:
// unified, hover (the pointer on Work), work (Work picked), fastmail (Fastmail picked),
// fastmailSync (its calendar connects), fastmailPassword (Fastmail refused the mail password),
// fastmailDone (it connected: the done sequence, then its week), pulse (the first calendar
// connects from the full onboarding: after its done, the rows still off pulse). The grab waits
// `at` ms after the last step ("at1500").
//   hyperbox-capture file://$PWD/crates/app/tests/capture/CalendarPartial.qml /tmp/p/work-dark.png 1280 800 dark
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string name: out.replace(/^.*\//, "").replace(/-(dark|light).*$/, "")
    readonly property string state: name.replace(/-?at\d+$/, "")
    readonly property int at: Number((out.match(/at(\d+)/) ?? [0, 600])[1])

    TestEvent { id: input }
    CalendarWeekPage {
        id: week
        anchors.fill: parent
        demoMode: false
        weekModel: fake
    }

    QtObject {
        id: fake
        property string initialDate: "2026-11-30"
        property bool onlineMode: true
        property bool loading: false
        property string error: ""
        property string weekJson: "{}"
        // The accounts whose calendar is on.
        property var on: test.state === "pulse" ? [] : ["a:1"]
        signal calendarStatus(string key, string state, string message)
        signal openConsent(string url)
        signal refreshFinished(string key, string start, string state, string message, real retryAfterSeconds)

        readonly property var calendars: ({
            "a:1": [{ key: "c:1", name: "Personal", shade: 1, writable: true, primary: true },
                    { key: "c:2", name: "Family", shade: 2, writable: true },
                    { key: "c:3", name: "Birthdays", shade: 3, writable: false }],
            "a:2": [{ key: "c:4", name: "Personal & family", shade: 1, writable: true, primary: true }],
            "a:3": [{ key: "c:5", name: "Work", shade: 1, writable: true, primary: true }]
        })
        function event(day, from, to, title, cal, where) {
            const c = calendars["a:1"].find(c => c.name === cal)
            const start = from.split(":").map(Number), end = to.split(":").map(Number)
            const first = start[0] * 60 + start[1], last = end[0] * 60 + end[1]
            return { key: "e:" + day + title, calendarKey: c.key, accountId: 1, editable: true, title: title,
                     location: where ?? "", calendar: cal, account: "Gmail", tone: 1, shade: c.shade, day: day,
                     span: 1, startMinute: first, endMinute: last, startFraction: first / 1440,
                     lengthFraction: (last - first) / 1440, column: 0, columns: 1, lane: 0, allDay: false,
                     startDate: "2026-11-30", endDate: "2026-11-30" }
        }
        function loadWeek(start, scope, hidden) {
            const accounts = [
                { key: "a:1", name: "Gmail", address: "you@example.com", tone: 1, google: true, caldav: false, service: "Google" },
                { key: "a:3", name: "Work", address: "you@north.example", tone: 3, google: true, caldav: false, service: "Google" },
                { key: "a:2", name: "Fastmail", address: "me@fastmail.example", tone: 2, google: false, caldav: true,
                  service: "Fastmail", passwordHelp: "https://www.fastmail.com/settings/security/apps" }
            ].map(a => Object.assign(a, { connected: on.includes(a.key), calendars: on.includes(a.key) ? calendars[a.key] : [] }))
            const gmail = on.includes("a:1") && start === "2026-11-30" && (!scope || scope === "a:1") ? [
                event(0, "09:30", "10:00", "Weekly planning", "Personal"), event(0, "13:00", "14:00", "Lunch with Lina", "Personal"),
                event(1, "10:00", "11:30", "Dentist", "Personal", "Dr. Aziz clinic"), event(1, "19:00", "21:00", "Dinner at Nour’s", "Family"),
                event(2, "11:00", "11:45", "Call with the landlord", "Personal"), event(2, "18:30", "19:30", "Gym", "Personal"),
                event(3, "15:00", "16:00", "Pick up the keys", "Family"), event(4, "14:00", "15:00", "Haircut", "Personal"),
                event(5, "11:00", "13:00", "Brunch with the family", "Family"), event(6, "10:00", "11:30", "Long run", "Personal"),
                event(6, "18:00", "19:00", "Call Mum", "Family")
            ] : []
            weekJson = JSON.stringify({ startDate: start, events: gmail, accounts: accounts })
        }
        function loadMonth(start, scope, hidden) { loadWeek(start, scope, hidden) }
        function connectCalendar(key) { calendarStatus(key, "authorizing", "") }
        function connectCaldav(key, password) {
            calendarStatus(key, "connecting", "")
            if (test.state === "fastmailPassword") calendarStatus(key, "password", "")
        }
        function cancelConsent() {}
        function refreshWeek(start, key) {}
        // The account's calendar is on and its first sync ends.
        function connect(key) {
            on = on.concat([key])
            calendarStatus(key, "connected", "")
            refreshFinished(key, "", "syncing", "", 0)
            week.reload()
            refreshFinished(key, "", "synced", "", 0)
        }
    }

    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function click(item) { input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function offRow(name) { return find(week, i => i.objectName === "calendarAccountOff" && i.text === name) }

    property int step: 0
    Timer {
        interval: 300
        repeat: true
        running: test.busy && !hold.running
        onTriggered: {
            Theme.motionScale = 1
            const s = test.state
            const work = test.offRow("Work"), fastmail = test.offRow("Fastmail")
            if (!work || !fastmail) return
            if (test.step === 0) {
                if (s === "hover") input.mouseMove(work, work.width / 2, work.height / 2, -1, Qt.NoButton, Qt.NoModifier)
                if (s === "work") test.click(work)
                if (s.startsWith("fastmail")) test.click(fastmail)
                if (s === "pulse") {
                    test.step = 2
                    fake.connect("a:1")
                    hold.start()
                    return
                }
                test.step = 1
                if (s === "fastmailSync" || s === "fastmailPassword" || s === "fastmailDone") return
                hold.start()
            } else if (test.step === 1) {
                const connect = test.find(week, i => i.objectName === "connectCalendar")
                if (!connect) return
                test.click(connect)
                test.step = 2
                if (s === "fastmailDone") fake.connect("a:2")
                hold.start()
            }
        }
    }
    Timer {
        id: hold
        interval: test.at
        onTriggered: test.busy = false
    }
}
