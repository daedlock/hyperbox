import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// No account can have a calendar (artboard CalendarTurnOn "none"): the calendar page in the real
// window, on a fake model with a Proton account only. The page names the provider, New event is
// off and says why, the calendar list has no heading, the sidebar has no calendar count and no
// Booking, and the real Add another account button opens the window's add-account chooser. A
// Microsoft account is never named: its calendar comes with the Microsoft sign-in. A second
// provider makes the line name both. When a calendar connects, the count and Booking come back.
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
        property bool other: false
        property bool outlookCalendar: false
        signal calendarStatus(string key, string state, string message)
        signal openConsent(string url)
        signal refreshFinished(string key, string start, string state, string message, real retryAfterSeconds)
        function loadWeek(start, scope, hidden) {
            const accounts = [{ key: "a:4", name: "Proton", address: "me@proton.example", tone: 4, provider: "Proton",
                                service: "Proton Mail", google: false, caldav: false, connected: false, calendarless: true, calendars: [] }]
            // A Microsoft account from before its calendar came with the sign-in: no calendar, and
            // not one whose provider keeps it from mail apps.
            if (outlook)
                accounts.push({ key: "a:5", name: "Work", address: "me@outlook.example", tone: 5, provider: "Microsoft",
                                service: "Outlook", google: false, caldav: false, connected: outlookCalendar, calendarless: false,
                                calendars: outlookCalendar ? [{ key: "c:5", name: "Calendar", shade: 1, writable: true, primary: true }] : [] })
            if (other)
                accounts.push({ key: "a:6", name: "Home", address: "me@mail.example", tone: 6, provider: "",
                                service: "Example Mail", google: false, caldav: false, connected: false, calendarless: true, calendars: [] })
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
                  check(!named("calendarCount"), "no calendar count under the account header")
                  check(!named("bookingPanel"), "no Booking section with no calendar")
                  check(!named("connectGoogleCalendar") && !named("connectCalendar"), "no Connect button")
                  fake.outlook = true
                  calendar.reload()
              } },
            { what: "a Microsoft account with no calendar is not named", until: () => calendar.accounts.length === 2,
              then: () => {
                  check(body() === "Proton does not share its calendar with mail apps. Add an account that has one, such as Google, iCloud or Fastmail.",
                        "Microsoft is never in the line: " + body())
                  fake.other = true
                  calendar.reload()
              } },
            { what: "two providers: the line names both", until: () => body().startsWith("Proton and Example Mail"),
              then: () => {
                  check(body() === "Proton and Example Mail do not share their calendars with mail apps. Add an account that has one, such as Google, iCloud or Fastmail.",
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
            { what: "the chooser closes", until: () => !flow,
              then: () => {
                  fake.outlookCalendar = true
                  calendar.reload()
              } },
            { what: "Microsoft's calendar: the week, the count and Booking", until: () => !named("calendarSetupTitle") && !!named("bookingPanel"),
              // One account with a calendar: the line under the header is its address (single).
              then: () => check(named("calendarCount")?.text === "me@outlook.example", "the line is back: " + named("calendarCount")?.text) }
        ]
    }
}
