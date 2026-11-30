import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The calendar scoped to an account that cannot have a calendar while another account has one
// (artboard CalendarTurnOn partial "proton"), on a fake model: no browser, keyring or network.
// The rail picks Proton: the scope chip names it, the page says why it has no calendar, New event
// is off, and the real Show all calendars button goes back to Unified Calendar. A Microsoft
// account with no calendar (from before its calendar came with the sign-in) is never named as a
// provider that does not share one.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy
    property real railAccount: -2
    TestEvent { id: input }
    CalendarWeekPage {
        id: week
        anchors.fill: parent
        demoMode: false
        weekModel: fake
        onAccountScopeRequested: account => test.railAccount = account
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
                  google: true, caldav: false, connected: true, calendarless: false,
                  calendars: [{ key: "c:1", name: "Personal", shade: 1, writable: true, primary: true }] },
                { key: "a:4", name: "Proton", address: "me@proton.example", tone: 4, provider: "Proton", service: "Proton Mail",
                  google: false, caldav: false, connected: false, calendarless: true, calendars: [] },
                { key: "a:5", name: "Work", address: "me@outlook.example", tone: 5, provider: "Microsoft", service: "Outlook",
                  google: false, caldav: false, connected: false, calendarless: false, calendars: [] }] })
        }
        function loadMonth(start, scope, hidden) { loadWeek(start, scope, hidden) }
        function refreshWeek(start, key) {}
    }

    function check(ok, message) {
        if (!ok) driver.fail(message)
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
    function named(name) { return find(week, i => i.objectName === name) }
    function title() { return named("calendarSetupTitle")?.text ?? "" }
    function body() { return named("calendarSetupTitle")?.parent.bodyItem.text ?? "" }
    function chip() { return find(week, i => i.tooltip === "Show all calendars" && i.icon?.name === "x" && i.opacity === 1) }

    StepDriver {
        id: driver
        interval: 35
        timeout: 4000
        steps: [
            { what: "Unified Calendar shows Gmail's week", until: () => week.week.startDate !== undefined && week.accounts.length === 3 && !week.setupShown,
              then: () => {
                  Theme.motionScale = 0
                  week.accountScope = 4
              } },
            { what: "the rail's Proton: the page says Proton has no calendar", until: () => title() === "Proton has no calendar" && !!chip(),
              then: () => {
                  check(body() === "Proton does not share its calendar with mail apps.", "the line names the provider: " + body())
                  check(chip().text === "Proton", "the scope chip names the account: " + chip().text)
                  const create = named("calendarSidebarCreate")
                  check(create && !create.enabled, "New event is off for Proton")
                  check(!named("addAnotherAccount"), "no Add another account while Gmail has a calendar")
                  const all = named("showAllCalendars")
                  check(all && all.enabled && all.variant === "secondary" && all.icon.name === "layers",
                        "a secondary Show all calendars with the layers icon")
                  test.click(all)
              } },
            { what: "Show all calendars goes back to Unified Calendar", until: () => week.scope === "" && !week.setupShown,
              then: () => {
                  check(test.railAccount === -1, "the rail follows to all accounts: " + test.railAccount)
                  check(named("calendarSidebarCreate")?.enabled, "New event is on again")
                  week.accountScope = 5
              } },
            { what: "a Microsoft account with no calendar: no provider line", until: () => title() === "Work has no calendar",
              then: () => {
                  check(body() === "", "Microsoft is not named as a provider that does not share: " + body())
                  check(!!named("showAllCalendars"), "Show all calendars")
              } }
        ]
    }

    function click(item) {
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
}
