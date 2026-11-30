import QtQuick
import Hyperbox
import Hyperbox.Ui

// Capture driver for the calendar scoped to an account that cannot have a calendar while another
// account has one (artboard CalendarTurnOn, lever partial "proton"), on a fake calendar model: no
// account, browser or network. The scene rests, so any moment shows the same frame.
//   hyperbox-capture file://$PWD/crates/app/tests/capture/CalendarCalendarlessScope.qml /tmp/p/proton-dark.png 1280 800 dark
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800

    CalendarWeekPage {
        id: week
        anchors.fill: parent
        demoMode: false
        weekModel: fake
        // As the rail's account choice does.
        Component.onCompleted: accountScope = 4
    }

    QtObject {
        id: fake
        property string initialDate: "2026-11-30"
        property bool onlineMode: true
        property bool loading: false
        property string error: ""
        property string weekJson: "{}"
        signal calendarStatus(string key, string state, string message)
        signal openConsent(string url)
        signal refreshFinished(string key, string start, string state, string message, real retryAfterSeconds)
        function loadWeek(start, scope, hidden) {
            weekJson = JSON.stringify({ startDate: start, events: [], accounts: [
                { key: "a:1", name: "Gmail", address: "you@example.com", tone: 1, provider: "Google", service: "Google",
                  google: true, caldav: false, connected: true, calendarless: false, calendars: [
                    { key: "c:1", name: "Personal", shade: 1, writable: true, primary: true },
                    { key: "c:2", name: "Family", shade: 2, writable: true, primary: false },
                    { key: "c:3", name: "Birthdays", shade: 3, writable: false, primary: false }] },
                { key: "a:4", name: "Proton", address: "me@proton.example", tone: 4, provider: "Proton", service: "Proton Mail",
                  google: false, caldav: false, connected: false, calendarless: true, calendars: [] }] })
        }
        function loadMonth(start, scope, hidden) { loadWeek(start, scope, hidden) }
        function refreshWeek(start, key) {}
    }

    Timer {
        interval: 600
        running: true
        onTriggered: test.busy = false
    }
}
