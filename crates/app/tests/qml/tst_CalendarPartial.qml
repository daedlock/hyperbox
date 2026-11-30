import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

// One calendar on, two off (artboard CalendarTurnOn "partial"), on a fake model: no browser,
// keyring or network. The sidebar lists every account that can have a calendar; the off rows
// are real buttons that pick the account, the page's Connect starts that account's connection,
// the password state's Connect sends the app password, its settings link opens the provider's page
// and its Back goes to Unified Calendar, and a success turns the row into an account group.
// Unified Calendar shows no banner about the accounts still off.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy
    // The pages the screen opened in the browser.
    property var opened: []
    TestEvent { id: input }
    CalendarWeekPage {
        id: week
        anchors.fill: parent
        demoMode: false
        weekModel: fake
        openUrl: url => {
            test.opened = test.opened.concat([url])
            return true
        }
    }

    QtObject {
        id: fake
        property string initialDate: "2026-11-30"
        property bool onlineMode: true
        property bool loading: false
        property string error: ""
        property string weekJson: "{}"
        property var on: ["a:1"]
        property var consents: []
        // [key, password] for each CalDAV connection.
        property var caldav: []
        signal calendarStatus(string key, string state, string message)
        signal openConsent(string url)
        signal refreshFinished(string key, string start, string state, string message, real retryAfterSeconds)

        function loadWeek(start, scope, hidden) {
            const accounts = [
                { key: "a:1", name: "Gmail", address: "you@example.com", tone: 1, google: true, caldav: false, service: "Google",
                  calendars: [{ key: "c:1", name: "Personal", shade: 1, writable: true, primary: true }] },
                { key: "a:3", name: "Work", address: "you@north.example", tone: 3, google: true, caldav: false, service: "Google",
                  calendars: [] },
                { key: "a:2", name: "Fastmail", address: "me@fastmail.example", tone: 2, google: false, caldav: true,
                  service: "Fastmail", passwordHelp: "https://www.fastmail.com/settings/security/apps",
                  calendars: [{ key: "c:2", name: "Personal & family", shade: 1, writable: true, primary: true }] },
                // Proton: no calendar to turn on, so it is not listed.
                { key: "a:4", name: "Proton", address: "me@proton.example", tone: 4, google: false, caldav: false, calendars: [] }
            ].map(a => Object.assign(a, { connected: on.includes(a.key), calendars: on.includes(a.key) ? a.calendars : [] }))
            weekJson = JSON.stringify({ startDate: start, events: [], accounts: accounts })
        }
        function loadMonth(start, scope, hidden) { loadWeek(start, scope, hidden) }
        function connectCalendar(key) {
            consents = consents.concat([key])
            calendarStatus(key, "authorizing", "")
        }
        function connectCaldav(key, password) {
            caldav = caldav.concat([[key, password]])
            calendarStatus(key, "connecting", "")
        }
        function cancelConsent() { calendarStatus(consents[consents.length - 1], "cancelled", "") }
        function refreshWeek(start, key) {}
    }

    function find(item, predicate) {
        if (!item || !item.visible) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const match = find(child, predicate)
            if (match) return match
        }
        return null
    }
    function click(item) {
        if (!item || !item.enabled || item.width <= 0 || item.height <= 0) return false
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        return true
    }
    function offRows() {
        const rows = []
        const walk = item => {
            if (!item?.visible) return
            if (item.objectName === "calendarAccountOff") rows.push(item)
            for (const child of item.children) walk(child)
        }
        walk(week)
        return rows
    }
    function offRow(name) { return offRows().find(r => r.text === name) ?? null }
    function named(name) { return find(week, i => i.objectName === name) }
    function title() { return named("calendarSetupTitle")?.text ?? "" }

    StepDriver {
        id: driver
        interval: 60
        timeout: 6000
        steps: [
            { what: "the sidebar lists the two accounts that are off, after Gmail, and nothing nags",
              until: () => week.week.startDate !== undefined && test.offRows().length === 2,
              then: () => {
                  const names = test.offRows().map(r => r.text)
                  if (names.join() !== "Work,Fastmail") throw new Error("off rows: " + names)
                  if (test.offRow("Work").Accessible.name !== "Work, calendar off") throw new Error("accessible name")
                  if (test.offRow("Work").kbd !== "G 2" || test.offRow("Fastmail").kbd !== "G 3") throw new Error("shortcuts")
                  if (week.setupShown || week.notices.length) throw new Error("Unified Calendar shows a setup or a notice")
                  if (week.writableCalendars.some(c => c.accountKey !== "a:1")) throw new Error("a calendar of an off account is offered")
              } },
            { what: "a click on the Work row picks Work and shows its onboarding",
              until: () => test.click(test.offRow("Work")) },
            { what: "the Work page names the account and connects Google",
              until: () => week.scope === "a:3" && test.title() === "Add your Work calendar"
                  && week.scopeName === "Work" && test.offRow("Work")?.selected,
              then: () => {
                  if (!test.click(test.named("connectGoogleCalendar"))) throw new Error("no Connect Google Calendar")
              } },
            { what: "Google's sign-in starts for Work, and its row turns",
              until: () => fake.consents.join() === "a:3" && test.offRow("Work")?.busy,
              then: () => week.weekModel.cancelConsent() },
            { what: "a click on the Fastmail row picks it", until: () => !week.authorizing && test.click(test.offRow("Fastmail")) },
            { what: "the Fastmail page signs in with the mail password",
              until: () => week.scope === "a:2" && test.title() === "Add your Fastmail calendar",
              then: () => {
                  if (!test.click(test.named("connectCalendar"))) throw new Error("no Connect calendar")
              } },
            { what: "the mail password is tried, the page gets the events and the row spins",
              until: () => fake.caldav.length === 1 && fake.caldav[0].join() === "a:2,"
                  && test.title() === "Getting your events" && test.offRow("Fastmail")?.busy,
              then: () => fake.calendarStatus("a:2", "password", "") },
            { what: "Fastmail refused the mail password: the app password form, its settings link and Back",
              until: () => test.title() === "Fastmail needs an app password" && test.named("calendarAppPassword")?.visible,
              then: () => {
                  const link = test.named("calendarPasswordSettings")
                  if (link?.text !== "Open Fastmail settings") throw new Error("the settings link: " + link?.text)
                  if (!test.click(link)) throw new Error("no settings link")
                  if (test.opened.join() !== "https://www.fastmail.com/settings/security/apps") throw new Error("the settings page: " + test.opened)
                  if (!test.click(test.named("calendarPasswordBack"))) throw new Error("no Back")
              } },
            { what: "Back: Unified Calendar, Fastmail still off",
              until: () => week.scope === "" && !week.setupShown && test.offRow("Fastmail")?.visible },
            { what: "the Fastmail row picks it again", until: () => test.click(test.offRow("Fastmail")) },
            { what: "the app password form again",
              until: () => week.scope === "a:2" && test.title() === "Fastmail needs an app password" && test.named("calendarAppPassword")?.visible,
              then: () => {
                  const field = test.named("calendarAppPassword")
                  field.input.forceActiveFocus()
                  field.text = "  calendar-app-password "
                  if (!test.click(test.named("connectAppPassword"))) throw new Error("no Connect")
              } },
            { what: "the app password goes to the model, trimmed in Rust, and the page connects",
              until: () => fake.caldav.length === 2 && fake.caldav[1][1] === "  calendar-app-password "
                  && test.title() === "Getting your events",
              then: () => fake.calendarStatus("a:2", "password", "This app password did not open the calendar. Check it and try again.") },
            { what: "a refused app password shows its error on the field",
              until: () => test.named("calendarAppPassword")?.error.startsWith("This app password"),
              then: () => {
                  test.named("calendarAppPassword").text = "right"
                  if (!test.click(test.named("connectAppPassword"))) throw new Error("no Connect")
              } },
            { what: "the right app password connects",
              until: () => fake.caldav.length === 3 && fake.caldav[2][1] === "right",
              then: () => {
                  fake.on = fake.on.concat(["a:2"])
                  fake.calendarStatus("a:2", "connected", "")
                  fake.refreshFinished("a:2", "", "syncing", "", 0)
                  fake.refreshFinished("a:2", "", "synced", "", 0)
              } },
            { what: "the done plays, then Fastmail's week with its calendars in the sidebar, and Work is still off",
              timeout: 8000,
              until: () => !week.setupShown && week.scope === "a:2" && week.offAccounts.map(a => a.key).join() === "a:3"
                  && week.calendarAccounts.map(a => a.key).join() === "a:1,a:2"
                  && !!test.find(week, i => i.text === "Personal & family") },
            { what: "G 3 picks the Work onboarding (the off rows come after the groups)",
              until: () => {
                  week.forceActiveFocus()
                  input.keyClick(Qt.Key_G, Qt.NoModifier, -1)
                  input.keyClick(Qt.Key_3, Qt.NoModifier, -1)
                  return week.scope === "a:3" && test.title() === "Add your Work calendar"
              } },
            { what: "a second click on the selected Work row is its Connect",
              until: () => test.click(test.offRow("Work")) },
            { what: "Work's sign-in starts again", until: () => fake.consents.join() === "a:3,a:3" },
        ]
    }
}
