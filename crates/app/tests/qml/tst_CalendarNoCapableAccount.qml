import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// No account can have a calendar (artboard CalendarTurnOn "none"): the calendar page in the real
// window, on a fake model with a Proton account only. The page names the provider, New event is
// off and says why, the calendar list has no heading, and the real Add another account button
// opens the window's add-account chooser. A second provider makes the line name both.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var calendar: find(main.contentItem, i => i.objectName === "calendarLoader")?.item ?? null
    readonly property var flow: main.contentItem.children[0].children.find(c => c.item?.otherButton)?.item ?? null

    Main { id: main }
    TestEvent { id: events }

    QtObject {
        id: fake
        property string initialDate: "2026-11-30"
        property bool onlineMode: true
        property bool loading: false
        property string error: ""
        property string weekJson: "{}"
        property bool outlook: false
        signal calendarStatus(string key, string state, string message)
        signal openConsent(string url)
        signal refreshFinished(string key, string start, string state, string message, real retryAfterSeconds)
        function loadWeek(start, scope, hidden) {
            const accounts = [{ key: "a:4", name: "Proton", address: "me@proton.example", tone: 4, provider: "Proton",
                                service: "Proton Mail", google: false, caldav: false, connected: false, calendars: [] }]
            if (outlook)
                accounts.push({ key: "a:5", name: "Work", address: "me@outlook.example", tone: 5, provider: "Microsoft",
                                service: "Outlook", google: false, caldav: false, connected: false, calendars: [] })
            weekJson = JSON.stringify({ startDate: start, events: [], accounts: accounts })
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
    function named(name) { return find(calendar, i => i.objectName === name) }
    function body() { return named("calendarSetupTitle")?.parent.bodyItem.text ?? "" }

    StepDriver {
        id: driver
        windows: [main]
        interval: 35
        timeout: 4000
        steps: [
            { what: "the demo window opens its calendar", until: () => main.visible && !AccountSetup.needed,
              then: () => {
                  Theme.motionScale = 0
                  main.calendarOpen = true
              } },
            { what: "the calendar page loads", until: () => main.displayingCalendar && !!calendar,
              then: () => {
                  calendar.demoMode = false
                  calendar.weekModel = fake
                  calendar.reload()
              } },
            { what: "only Proton: the page says why and offers another account",
              until: () => named("calendarSetupTitle")?.text === "Your accounts have no calendar",
              then: () => {
                  check(body() === "Proton does not share its calendar with mail apps. Add an account that has one, such as Google, iCloud or Fastmail.",
                        "the line names the provider: " + body())
                  const create = named("calendarSidebarCreate")
                  check(create && !create.enabled, "New event is off with no calendar")
                  check(create?.tooltip === "Add an account that has a calendar first", "New event says why: " + create?.tooltip)
                  check(!named("calendarListLabel"), "no heading over an empty calendar list")
                  check(!named("connectGoogleCalendar") && !named("connectCalendar"), "no Connect button")
                  fake.outlook = true
                  calendar.reload()
              } },
            { what: "two providers: the line names both", until: () => body().startsWith("Proton and Microsoft"),
              then: () => {
                  check(body() === "Proton and Microsoft do not share their calendars with mail apps. Add an account that has one, such as Google, iCloud or Fastmail.",
                        "the line for two providers: " + body())
                  const add = named("addAnotherAccount")
                  check(add && add.enabled && add.text === "Add another account", "the Add another account button")
                  check(!main.adding, "no add-account flow before the click")
                  events.mouseClick(add, add.width / 2, add.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the click opens the add-account chooser", until: () => main.adding && flow?.step === "welcome",
              then: () => {
                  check(flow.otherButton.visible, "the chooser offers Other provider")
                  main.adding = false
              } },
            { what: "the chooser closes", until: () => !flow }
        ]
    }
}
