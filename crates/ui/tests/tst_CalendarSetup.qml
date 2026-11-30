import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. The calendar page with no calendar (artboard CalendarOnboard):
// it clicks the real buttons for one and for many Google accounts in each phase (start, waiting,
// denied, offline) and checks the signals, the copy and which actions are off. Then an account
// connects: the page holds through syncing and done, and hands off to the week. Last, reduced
// motion in a waiting row, a connection whose first sync never shows, and one whose first sync
// fails.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) driver.fail(what)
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
    function click(item) {
        check(item && item.visible && item.enabled, "clickable: " + (item ? item.text : "null"))
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function button(objectName) { return find(setup, i => i.objectName === objectName) }
    function title() { return button("calendarSetupTitle")?.text ?? "" }
    function list() { return button("calendarSetupAccounts") }
    // The column sits 2 parts of the free space above it and 3 below, as CSS flex shares it.
    function checkPlace() {
        const column = button("calendarSetupTitle").parent.parent
        const free = setup.height - column.height
        check(Math.abs(column.y - 0.4 * free) <= 1, "2 parts above: " + column.y + " of " + free)
    }

    readonly property var gmail: ({ key: "a:1", name: "Gmail", address: "you@example.com", tone: 1 })
    readonly property var work: ({ key: "a:2", name: "Work", address: "you@north.example", tone: 3 })
    property var consent: ({})
    property var syncs: ({})
    property var requested: []
    property int cancels: 0
    property int handOffs: 0

    TestEvent { id: events }

    CalendarSetup {
        id: setup
        anchors.fill: parent
        accounts: [test.gmail]
        noticeFor: key => test.consent[key] ?? {}
        syncStates: test.syncs
        onConnectRequested: account => test.requested = test.requested.concat([account.key])
        onCancelRequested: test.cancels++
        onHandOff: test.handOffs++
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "one account: one Connect button", then: () => {
                check(title() === "Add your Google calendar", "the one-account title: " + title())
                check(!list(), "no account list for one account")
                checkPlace()
                click(button("connectGoogleCalendar"))
                check(requested.join() === "a:1", "Connect asks for the account: " + requested)
                setup.authorizing = "a:1"
              } },
            { what: "one account waits: only Cancel", then: () => {
                check(title() === "Continue in your browser", "the waiting title: " + title())
                check(!button("connectGoogleCalendar"), "no Connect while the browser is open")
                click(button("cancelGoogleCalendar"))
                check(cancels === 1, "Cancel ends the consent")
                setup.authorizing = ""
                consent = { "a:1": { state: "consentFailed", message: "Calendar access was declined." } }
              } },
            { what: "one account denied: Try again", then: () => {
                check(title() === "Google did not allow access", "the denied title: " + title())
                const again = button("connectGoogleCalendar")
                check(again.text === "Try again", "the button says Try again: " + again.text)
                click(again)
                check(requested.join() === "a:1,a:1", "Try again asks again: " + requested)
                consent = {}
                setup.online = false
              } },
            { what: "one account offline: Connect is off", then: () => {
                check(setup.phase === "offline" && !button("connectGoogleCalendar").enabled, "Connect is off when offline")
                setup.online = true
                setup.accounts = [test.gmail, test.work]
              } },
            { what: "many accounts: a row each, Connect on a row", then: () => {
                check(title() === "Add your calendars", "the many-account title: " + title())
                checkPlace()
                check(!button("connectGoogleCalendar"), "no single button for many accounts")
                click(list().actionButton(1))
                check(requested[2] === "a:2", "the row's Connect asks for its account: " + requested)
                setup.authorizing = "a:2"
              } },
            { what: "many accounts wait: the row cancels, the others are off", then: () => {
                check(!list().actionButton(0).enabled, "the other row's Connect is off")
                const cancel = list().actionButton(1)
                check(cancel.text === "Cancel", "the waiting row says Cancel: " + cancel.text)
                click(cancel)
                check(cancels === 2, "the row's Cancel ends the consent")
                setup.authorizing = ""
                consent = { "a:2": { state: "consentFailed", message: "" } }
              } },
            { what: "many accounts denied: the row tries again, another can connect", then: () => {
                check(setup.copy.denied[1] === "Allow calendar access on the Google page, or connect another account.", "the many denied line")
                const again = list().actionButton(1)
                check(again.text === "Try again", "the denied row says Try again: " + again.text)
                click(again)
                click(list().actionButton(0))
                check(requested.slice(3).join() === "a:2,a:1", "Try again and Connect ask for their accounts: " + requested)
                consent = {}
                setup.online = false
              } },
            { what: "many accounts offline: every Connect is off", then: () => {
                check(!list().actionButton(0).enabled && !list().actionButton(1).enabled, "every Connect is off when offline")
                setup.online = true
                setup.accountConnected("a:1")
                setup.accounts = [test.work]
              } },
            { what: "connected: the page holds and gets the events", then: () => {
                check(setup.holding && title() === "Getting your events", "the syncing title: " + title())
                check(list().visible && list().services[0].detail === "getting events…" && list().services[1].name === "Work", "the connected row gets its events")
                syncs = { "a:1": { syncing: true } }
                Theme.motionScale = 1
                setup.calendarsAvailable = true
                syncs = { "a:1": { state: "synced" } }
              } },
            { what: "done plays, then the week takes the page",
              until: () => title() === "Your calendar is ready" && !list() },
            { what: "the hand-off", until: () => handOffs === 1 && !setup.holding && !setup.leaving, then: () => {
                Theme.motionScale = 0
                setup.calendarsAvailable = false
                setup.accounts = [test.gmail, test.work]
                setup.authorizing = "a:1"
              } },
            // At motion scale 0 the spinner shows its label in place of the ring: in a row's
            // 16 px mark it ran over the name.
            { what: "reduced motion: the waiting row keeps its mark", then: () => {
                check(list().services[0].state === "run", "the first row waits")
                check(!find(list(), i => i.label === "Loading…"), "no spinner label in a row")
                setup.authorizing = ""
                setup.syncWaitMax = 300
                setup.accountConnected("a:2")
              } },
            // A first sync that never shows (it ended before the connection, or did not start)
            // must not hold the page on "Getting your events".
            { what: "no sync and no calendar: the page comes back",
              until: () => setup.hold === "" && title() === "Add your calendars",
              then: () => {
                  setup.syncWaitMax = 600000
                  setup.accountConnected("a:2")
                  syncs = { "a:2": { syncing: true } }
              } },
            { what: "a first sync runs: the page holds", then: () => {
                check(setup.hold === "syncing" && title() === "Getting your events", "the syncing title: " + title())
                syncs = { "a:2": { state: "failed" } }
              } },
            // A first sync that fails gives the page back at once, with no wait.
            { what: "the first sync fails: the page comes back",
              until: () => setup.hold === "" && title() === "Add your calendars",
              then: () => check(handOffs === 1, "no hand-off: " + handOffs) }
        ]
    }
}
