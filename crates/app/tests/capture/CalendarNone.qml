import QtQuick
import Hyperbox
import Hyperbox.Ui

// Capture driver for the calendar when no account can have a calendar (artboard CalendarTurnOn,
// lever state "none"), on a fake calendar model with one Proton account: no account, browser or
// network. The scene rests, so any moment shows the same frame.
//   hyperbox-capture file://$PWD/crates/app/tests/capture/CalendarNone.qml /tmp/p/none-dark.png 1280 800 dark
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
                { key: "a:1", name: "Proton", address: "me@proton.example", tone: 1, provider: "Proton",
                  service: "Proton Mail", google: false, caldav: false, connected: false, calendarless: true, calendars: [] }] })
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
