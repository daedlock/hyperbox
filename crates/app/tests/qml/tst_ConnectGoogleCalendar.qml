import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

// Exercise the screen with two mail accounts and no browser, keyring or network. While Google's
// page waits, the real "Open the browser again" opens the same page again.
Item {
    id: test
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
        property string initialDate: "2026-11-12"
        property bool onlineMode: true
        property bool loading: false
        property string error: ""
        property string weekJson: "{}"
        property bool connected: false
        property bool synced: false
        property int attempts: 0
        property int cancellations: 0
        property string requestedKey: ""
        property var reads: []
        signal calendarStatus(string key, string state, string message)
        signal openConsent(string url)
        signal refreshFinished(string key, string start, string state, string message, real retryAfterSeconds)

        function loadWeek(start, scope, hidden) {
            weekJson = JSON.stringify({startDate: start, events: [], accounts: [
                {key: "a:1", name: "Personal", address: "person@example.com",
                 tone: 1, google: true, connected: connected,
                 calendars: synced ? [{key: "c:1", name: "Home", shade: 1}] : []},
                {key: "a:2", name: "Other", address: "other@example.com",
                 tone: 2, google: false, connected: false, calendars: []}
            ]})
        }
        function connectCalendar(key) {
            requestedKey = key
            attempts++
            calendarStatus(key, "authorizing", "")
            openConsent("https://accounts.example.com/consent/" + attempts)
        }
        function cancelConsent() {
            cancellations++
            calendarStatus(requestedKey, "cancelled", "")
        }
        function refreshWeek(start, key) {
            reads = reads.concat([{ key: key, start: start }])
        }
        // The engine reports the account's sync: start "" (the window), no Retry-After.
        function finish(state) {
            if (state === "synced") synced = true
            refreshFinished("a:1", "", state, "Temporary failure", 0)
        }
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
    // The old limit was for the whole test, not for each step.
    Timer { interval: 10200; running: true; onTriggered: if (driver.busy) driver.fail("Google Calendar connection stalled") }
    function connectButton() { return find(week, i => i.objectName === "connectGoogleCalendar") }
    function title() { return find(week, i => i.objectName === "calendarSetupTitle")?.text ?? "" }
    StepDriver {
        id: driver
        interval: 60
        timeout: 10200
        steps: [
            { what: "Connect starts the sign-in", until: () => week.setupVisible && week.connectAccounts.length === 1 && test.click(test.connectButton()) },
            // The page says it waits (no banner says it again): its only button is Cancel.
            { what: "the sign-in waits for the account", until: () => fake.requestedKey === "a:1" && !test.connectButton()
                  && test.title() === "Continue in your browser" && !test.find(week, i => i.text?.includes?.("Waiting for Google")),
              then: () => {
                  if (test.opened.join() !== "https://accounts.example.com/consent/1") throw new Error("Google's page: " + test.opened)
                  if (!test.click(test.find(week, i => i.objectName === "calendarOpenBrowserAgain"))) throw new Error("no Open the browser again")
                  if (test.opened.join() !== "https://accounts.example.com/consent/1,https://accounts.example.com/consent/1")
                      throw new Error("the same page again: " + test.opened)
                  week.chooseScope("a:2")
              } },
            { what: "Cancel ends the sign-in and Connect starts it again",
              until: () => {
                  if (week.authorizing) {
                      test.click(test.find(week, i => i.text === "Cancel" && i.clicked !== undefined))
                      return false
                  }
                  if (fake.cancellations !== 1) return false
                  if (week.scope !== "") { week.chooseScope(""); return false }
                  return test.click(test.connectButton())
              } },
            { what: "the second sign-in starts", until: () => fake.attempts === 2,
              then: () => fake.calendarStatus("a:1", "consentFailed", "Calendar access was declined.") },
            { what: "the page's Try again starts a third sign-in, and no banner repeats the refusal",
              until: () => test.title() === "Google did not allow access"
                  && !test.find(week, i => i.action === "Connect" && i.text.includes("access was declined"))
                  && test.connectButton()?.text === "Try again" && test.click(test.connectButton()) },
            { what: "the third sign-in starts", until: () => fake.attempts === 3,
              then: () => {
                  fake.connected = true
                  fake.calendarStatus("a:1", "connected", "")
              } },
            { what: "the sync after connecting shows its progress",
              until: () => {
                  if (test.title() !== "Getting your events") return false
                  if (fake.reads.length !== 1 || fake.reads[0].key !== "a:1") return false
                  // The sync after connecting shows progress until the engine reports its end.
                  fake.finish("syncing")
                  if (!week.syncBusy) return false
                  fake.finish("retrying")
                  if (week.syncBusy || week.notices.length !== 1) return false
                  // A background retry shows no progress and keeps the notice: no flicker.
                  fake.finish("syncing")
                  return !week.syncBusy && week.notices.length === 1
              } },
            { what: "a sync the person asks for ends the notice",
              until: () => {
                  // The person asks: progress until the sync ends, then the notice goes.
                  week.refreshDue("*")
                  if (fake.reads.length !== 2 || !week.syncBusy) return false
                  fake.finish("synced")
                  return !week.syncBusy && week.notices.length === 0
              },
              then: () => week.reload() },
            { what: "the week grid shows", until: () => !week.setupVisible && test.find(week, i => i.objectName === "calendarWeekTimeGrid"),
              then: () => {
                  // Navigation reads the store only: no QML timer or step asks for a sync.
                  week.chooseScope("c:1")
                  week.selectDate(week.addDays(week.requestedStart, 7))
                  week.selectDate(week.addDays(week.requestedStart, -7))
              } },
            { what: "navigation asks for no sync", until: () => fake.reads.length === 2,
              then: () => {
                  // Revoke this shared calendar while it is selected.
                  fake.synced = false
                  week.reload()
              } },
            { what: "a revoked calendar leaves the scope", until: () => !week.scope && fake.reads.length === 2 },
        ]
    }
}
