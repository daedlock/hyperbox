import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

// Exercise the real window, settings controls and mailbox navigation with isolated demo mail.
// The desktop stand-in grants background operation and declines the autostart request.
Item {
    id: test
    readonly property bool busy: driver.busy
    property bool inboxReady: false
    property real target: -1
    property real account: -1
    property string accountName: ""
    readonly property var shell: main.contentItem.children[0].children.find(c => c.item?.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item?.pages)?.item ?? null
    readonly property var calendar: main.contentItem.children[0].children.find(c => c.objectName === "calendarLoader")?.item ?? null
    property string eventKey: ""
    property string opened: ""
    Main { id: main; desktop: portal; openUrl: url => { test.opened = url } }
    TestEvent { id: input }
    Connections {
        target: test.shell?.threads ?? null
        function onLoaded() {
            if (driver.step === 1 && test.shell.scope === test.account)
                test.inboxReady = true
        }
    }
    QtObject {
        id: portal
        property bool liveProfile: true
        property bool backgroundAllowed: true
        property bool backgroundReady: true
        property bool autostart: false
        property string scope: ""
        property var accounts: []
        property int firstClose: 0
        property int loginRequests: 0
        property bool foreground: false
        signal activated(string kind, real account, real target, string detail, string token)
        function setForeground(value) { foreground = value }
        property bool calendarShown: false
        function setCalendarShown(value) { calendarShown = value }
        function configure(all, json, twelveHour) { scope = all; accounts = JSON.parse(json) }
        function stillRunning() { firstClose++ }
        // The Linux portal cannot be read: it asks again.
        function readBackground(login) { requestBackground(login) }
        function requestBackground(login) {
            if (login) loginRequests++
            backgroundReady = false
            Qt.callLater(() => { backgroundReady = true })
        }
    }
    function control(item, text) {
        for (const child of item.children) {
            if (!child.visible) continue
            if (child.text === text && child.clicked !== undefined) return child
            const nested = control(child, text)
            if (nested) return nested
        }
        return null
    }
    function select(item, label) {
        for (const child of item.children) {
            if (child.label === label && child.trigger !== undefined) return child
            const nested = select(child, label)
            if (nested) return nested
        }
        return null
    }
    function click(item) {
        if (!item) return console.error("FAIL: missing visible control at step " + (driver.step + 1))
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }
    StepDriver {
        id: driver
        interval: 30
        timeout: 8000
        windows: [main]
        steps: [
            { what: "the window shows the demo mail", until: () => test.shell && main.visible && test.shell.nav.accounts.length && test.shell.threads.threadCount > 1,
              then: () => {
                  const a = test.shell.nav.accounts[0]
                  test.account = a.id
                  test.accountName = a.name
                  test.shell.go(a.id, "inbox", "")
              } },
            { what: "the account's Inbox loads", until: () => test.inboxReady && test.shell.listPane.listView.count > 1,
              then: () => {
                  test.target = test.shell.threads.threadId(1)
                  main.settingsOpen = true
              } },
            { what: "Settings opens", until: () => test.settings,
              then: () => test.click(test.control(test.settings.nav, "Notifications")) },
            { what: "the Notifications page shows", until: () => test.settings.section === "Notifications",
              then: () => {
                  test.check(portal.scope === "people" && portal.accounts.length === 0, "Mail from people for every account by default")
                  test.click(test.select(test.settings, "Notify about").trigger)
              } },
            { what: "the choices for all accounts open", until: () => test.select(test.settings, "Notify about").list?.opened,
              then: () => {
                  test.click(test.control(test.select(test.settings, "Notify about").list.contentItem, "All new mail"))
                  test.check(portal.scope === "all", "the choice for all accounts applies right away")
              } },
            { what: "the choices for all accounts close", until: () => !test.select(test.settings, "Notify about").list.visible,
              then: () => test.click(test.select(test.settings, "Notify about, " + test.accountName).trigger) },
            { what: "the account's choices open", until: () => test.select(test.settings, "Notify about, " + test.accountName).list.opened,
              then: () => {
                  const choice = test.select(test.settings, "Notify about, " + test.accountName)
                  test.click(test.control(choice.list.contentItem, "Nothing"))
                  test.check(JSON.stringify(portal.accounts) === JSON.stringify([[test.account, "nothing"]]), "one account's own choice reaches the bridge, got " + JSON.stringify(portal.accounts))
                  test.check(choice.value === "nothing", "the account shows its own choice")
              } },
            { what: "the account's choices close", until: () => !test.select(test.settings, "Notify about, " + test.accountName).list.visible,
              then: () => {
                  test.settings.notifications.scope = "people"
                  test.click(test.control(test.settings.nav, "General"))
              } },
            { what: "General shows", until: () => test.settings.section === "General" && !test.settings.pages.stack.busy,
              then: () => test.click(test.control(test.settings, "Start Hyperbox at login")) },
            { what: "the desktop declines the login request", until: () => portal.backgroundReady && portal.loginRequests === 1,
              then: () => {
                  test.check(!test.control(test.settings, "Start Hyperbox at login").checked, "a denied login request restores the switch")
                  main.close()
                  test.check(!main.visible && !portal.foreground && portal.firstClose === 1, "closing hides the window and explains once")
                  // On the real desktop the native bridge raises the window before issuing this action.
                  main.show()
                  portal.activated("thread", test.account, test.target, "", "")
              } },
            { what: "the notified thread opens", until: () => !main.settingsOpen && test.shell.threadShown === test.target,
              then: () => {
                  const shell = test.shell
                  test.check(shell.currentThread === test.target && shell.listPane.currentIndex === shell.threads.rowOf(test.target), "a non-first notified row opens in its Inbox")
                  // Main routes a notification after the switch to Mail (8d1f0e3d), on a later event loop turn.
                  portal.activated("inbox", shell.nav.accounts[1].id, -1, "", "")
              } },
            { what: "the other account's Inbox opens", until: () => test.shell.scope === test.shell.nav.accounts[1].id,
              then: () => portal.activated("today", -1, -1, "", "") },
            // Calendar reminders: the missed-reminders summary opens today, a
            // reminder opens its event card.
            { what: "the calendar opens on today", until: () => main.displayingCalendar && test.calendar?.events.some(e => e.startMs),
              then: () => {
                  const event = test.calendar.events.find(e => e.startMs)
                  test.eventKey = event.key
                  test.calendar.goToday()
                  portal.activated("event", event.accountId, Number(event.key.slice(2)), event.startDate, "")
              } },
            { what: "the reminder's event card opens", until: () => test.calendar.selectedKey === test.eventKey && test.calendar.eventCard,
              then: () => {
                  test.calendar.eventCard.close()
                  portal.activated("join", -1, -1, "https://meet.example.com/abc-defg-hij", "")
                  test.check(test.opened === "https://meet.example.com/abc-defg-hij", "Join opens the video link")
                  test.check(portal.calendarShown, "the bridge knows the Calendar is shown")
                  test.check(main.displayingCalendar, "Join leaves the window as it is")
                  portal.activated("day", -1, -1, "2026-12-24", "")
              } },
            { what: "a cancellation opens its day", until: () => test.calendar.viewDate.getMonth() === 11 && test.calendar.viewDate.getDate() === 24,
              then: () => main.requestWorkspace(false) },
            { what: "Mail shows again", until: () => !main.calendarOpen && !test.calendar?.eventCard,
              then: () => {
                  main.close()
                  test.check(!main.visible && portal.firstClose === 1, "later closes remain quiet")
                  main.show()
                  test.shell.compose.newMessageTo("draft@example.com")
              } },
            { what: "the composer opens", until: () => test.shell.compose.sheet.opened,
              then: () => {
                  portal.backgroundAllowed = false
                  main.close()
                  test.check(!main.visible && !test.shell.compose.quitDialog.visible, "closing without background permission saves the draft and exits")
                  // The test must not end while a popup is open. A hidden window never
                  // lays out, so the composer closes in the shown window.
                  main.show()
              } },
            { what: "the composer closes", then: () => test.shell.compose.sheet.close() },
            { what: "the composer is closed and says the draft is saved",
              until: () => !test.shell.compose.sheet.visible && test.shell.toast.opened && test.shell.toast.message === "Draft saved",
              then: () => test.shell.toast.dismiss() },
            { what: "the toast is closed", until: () => !test.shell.toast.visible },
        ]
    }
    Timer {
        interval: 8000
        running: driver.busy
        onTriggered: {
            driver.fail("desktop notification journey timed out")
            if (test.shell) test.shell.compose.quitting = true
            main.close()
        }
    }
}
