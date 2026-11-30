import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The calendar step of account setup (artboard
// MailOnboard calendar, with the states of SetupCalendar; calendar.md K1–K3, K6) on the real AccountSetup, in the demo service: no
// network and no keyring. The demo never answers a calendar check, so the test sends
// AccountSetup's answers (`checked`, `calendarFound`, `saved`) and clicks the real buttons:
// Cancel during the first check, Connect with a typed address, Connect again (retry) after "no
// calendars", the yes to another host, Connect with the calendar's own password, and Skip. It
// checks the record AddAccount sends to AccountSetup.save: the CalDAV home and the quirks in
// `discovered`, and whether the calendar's own password goes with it.
Item {
    id: test
    readonly property bool busy: driver.busy
    property string addedName: ""
    property var addedCalendars: null

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function click(item) {
        check(item && item.visible && item.enabled, "clickable: " + (item ? item.text || item.label : "null"))
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function type(text) {
        for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1)
    }
    // The mail check passed (the demo does not sign in anywhere).
    function mailChecked() {
        AccountSetup.checked(JSON.stringify({ ok: true, can_move: true, has_archive: true,
            settings: { imap: flow.settings().imap, smtp: flow.settings().smtp, user: "lina@fastmail.com", sent_copy: true } }))
    }
    function answer(json) {
        AccountSetup.calendarFound(JSON.stringify(json))
    }
    readonly property var quirks: ({ one_get_at_a_time: false, auth_error_for_missing: false, multiget_omits_missing: true, may_miss_deletions: false })
    readonly property string home: "https://caldav.fastmail.com/dav/calendars/user/lina@fastmail.com/"

    TestEvent { id: events }

    // Another account: the card adds it at once (first run holds for its first sync).
    AddAccount {
        id: flow
        anchors.fill: parent
        firstRun: false
        onAdded: (name, calendars) => {
            test.addedName = name
            test.addedCalendars = calendars
        }
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the chooser shows", until: () => flow.settled && flow.step === "welcome",
              then: () => {
                  Theme.motionScale = 0
                  click(flow.otherButton)
              } },
            { what: "the address", until: () => flow.settled && flow.step === "address" && flow.addressField.input.activeFocus,
              then: () => {
                  type("lina@fastmail.com")
                  click(flow.primaryButton)
              } },
            { what: "Fastmail found", until: () => flow.settled && flow.result === "provider" && flow.passwordField.input.activeFocus,
              then: () => {
                  type("mail-app-password")
                  check(flow.wantsCalendar && flow.found.calendar_host === "caldav.fastmail.com", "Fastmail has a CalDAV calendar")
                  mailChecked()
              } },
            { what: "connecting: the calendar check runs in place (SetupAddress connecting)", until: () => flow.settled && flow.step === "address" && flow.busy === "calendar",
              then: () => {
                  check(flow.view === "checking" && flow.sceneTitle.text === "Connecting to Fastmail", "the checks, got " + flow.sceneTitle.text)
                  const steps = flow.connectSteps.steps
                  check(flow.connectSteps.visible && steps.length === 3 && steps[2].state === "run"
                        && steps[2].label === "Calendar" && steps[2].meta === "caldav.fastmail.com", "the steps, got " + JSON.stringify(steps))
                  check(flow.backButton.text === "Cancel", "Cancel, got " + flow.backButton.text)
                  check(flow.primaryButton.loading && !flow.primaryButton.enabled, "Connecting… runs")
                  click(flow.backButton)
              } },
            { what: "Cancel: the password stays, nothing saved", until: () => flow.settled && flow.step === "address" && flow.busy === "",
              then: () => {
                  // An answer of the cancelled check comes too late and changes nothing.
                  answer({ ok: true, home_set: test.home, host: "caldav.fastmail.com", discovered: { quirks: test.quirks }, calendars: [] })
                  check(flow.step === "address" && flow.calendar === null, "the late answer is dropped")
                  check(flow.password === "mail-app-password", "the password stays")
                  mailChecked()
              } },
            { what: "the check again", until: () => flow.settled && flow.step === "address" && flow.busy === "calendar",
              then: () => answer({ ok: false, kind: "not_found" }) },
            { what: "not found (K3): the calendar address", until: () => flow.settled && flow.calendarUrlField.visible && flow.calendarUrlField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "No calendar found", "the K3 title, got " + flow.sceneTitle.text)
                  check(flow.sceneBody.text.startsWith("Hyperbox could not find a calendar for fastmail.com."), "the K3 words, got " + flow.sceneBody.text)
                  check(flow.backButton.text === "Skip the calendar", "Skip")
                  check(flow.primaryButton.text === "Connect" && !flow.primaryButton.enabled, "Connect waits for an address")
                  type("https://www.north.example/")
                  click(flow.primaryButton)
              } },
            { what: "checking the typed address", until: () => flow.settled && flow.busy === "calendar",
              then: () => {
                  check(flow.calendarRequest.url === "https://www.north.example/" && !flow.calendarRequest.own, "the manual URL with the mail password")
                  check(flow.checkingHost === "www.north.example", "Checking www.north.example…, got " + flow.checkingHost)
                  check(flow.primaryButton.loading && !flow.primaryButton.enabled, "Connecting… runs")
                  answer({ ok: false, kind: "not_calendar", host: "www.north.example" })
              } },
            { what: "not a calendar: the field says why", until: () => flow.settled && flow.calendarUrlField.error !== "",
              then: () => {
                  check(flow.calendarUrlField.error === "www.north.example answered, but it has no calendars. Check the address with your provider.",
                        "the error, got " + flow.calendarUrlField.error)
                  flow.calendarUrlField.input.selectAll()
                  type("https://dav.north.example/")
                  click(flow.primaryButton)
              } },
            { what: "retry with the corrected address", until: () => flow.settled && flow.busy === "calendar" && flow.calendarRequest.url === "https://dav.north.example/",
              then: () => answer({ ok: false, kind: "other_host", host: "dav.hosting.example", url: "https://dav.hosting.example/caldav/" }) },
            { what: "another server asks for a yes", until: () => flow.settled && flow.calendarKind === "other_host" && flow.calendarFacts.visible,
              then: () => {
                  check(flow.sceneTitle.text === "Your calendar is on another server", "the title, got " + flow.sceneTitle.text)
                  check(flow.calendarFacts.facts.length === 2 && flow.calendarFacts.facts[1].value === "dav.hosting.example · TLS", "the facts")
                  check(!flow.calendarHelp.visible, "the facts as a plain list, no card")
                  check(flow.primaryButton.text === "Use dav.hosting.example", "the yes, got " + flow.primaryButton.text)
                  click(flow.primaryButton)
              } },
            { what: "the yes connects to that host", until: () => flow.settled && flow.busy === "calendar",
              then: () => {
                  check(flow.calendarRequest.url === "https://dav.hosting.example/caldav/", "the confirmed URL")
                  answer({ ok: false, kind: "password" })
              } },
            { what: "a mail-only password: the calendar password", until: () => flow.settled && flow.calendarPasswordField.visible && flow.calendarPasswordField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "This password is for mail only", "the title, got " + flow.sceneTitle.text)
                  check(flow.calendarHelp.visible && flow.calendarHelp.headAction === "Open Fastmail", "the Fastmail how-to")
                  check(!flow.primaryButton.enabled, "Connect waits for the password")
                  type("calendar-app-password")
                  click(flow.primaryButton)
              } },
            { what: "Connect with the calendar's own password", until: () => flow.settled && flow.busy === "calendar",
              then: () => {
                  check(flow.calendarRequest.own && flow.calendarRequest.url === "https://dav.hosting.example/caldav/", "the own password, same host")
                  answer({ ok: true, home_set: test.home, host: "caldav.fastmail.com", discovered: { quirks: test.quirks },
                           calendars: [{ name: "Personal", color: "#3a87ad" }, { name: "Work", color: null }] })
              } },
            // The demo refuses every save, so the mail step shows why.
            { what: "found: the account is saved with its calendar", until: () => flow.settled && flow.problemKind === "failed",
              then: () => {
                  const record = flow.saveRequest()
                  check(record.profile === "fastmail" && record.address === "lina@fastmail.com", "the account, got " + JSON.stringify(record))
                  check(record.calendar !== null && record.calendar.home_set === test.home, "the CalDAV home, got " + JSON.stringify(record.calendar))
                  check(JSON.stringify(record.calendar.discovered) === JSON.stringify({ quirks: test.quirks }), "the quirks in discovered")
                  check(flow.calendar.own && flow.calendarPassword === "calendar-app-password", "the calendar's own password goes with it")
                  check(flow.step === "address" && flow.problemBanner.visible, "a refused save shows on the mail step")
                  AccountSetup.saved(JSON.stringify({ ok: true, name: "Fastmail", tone: 2 }))
              } },
            { what: "the saved account names its calendars", until: () => flow.settled && test.addedName === "Fastmail",
              then: () => {
                  check(test.addedCalendars.length === 2 && test.addedCalendars[0].name === "Personal", "the calendar names, got " + JSON.stringify(test.addedCalendars))
                  test.addedName = ""
                  flow.connected = false
                  mailChecked()
              } },
            { what: "a new check", until: () => flow.settled && flow.step === "address" && flow.busy === "calendar",
              then: () => {
                  check(flow.calendarUrl === "" && flow.calendarPassword === "", "a new check starts clean")
                  answer({ ok: false, kind: "offline" })
              } },
            { what: "offline: Try again repeats the check", until: () => flow.settled && flow.calendarKind === "offline",
              then: () => {
                  check(flow.primaryButton.text === "Try again" && flow.primaryButton.enabled, "Try again")
                  click(flow.primaryButton)
              } },
            { what: "the check runs again from the address", until: () => flow.settled && flow.busy === "calendar",
              then: () => {
                  check(flow.calendarRequest.url === null && !flow.calendarRequest.own, "from the address, with the mail password")
                  answer({ ok: false, kind: "not_found" })
              } },
            { what: "Skip: the account without a calendar", until: () => flow.settled && flow.calendarKind === "not_found" && flow.backButton.text === "Skip the calendar",
              then: () => click(flow.backButton) },
            { what: "saved without a calendar", until: () => flow.settled && flow.problemKind === "failed",
              then: () => {
                  check(flow.saveRequest().calendar === null, "no calendar in the record")
                  AccountSetup.saved(JSON.stringify({ ok: true, name: "Fastmail", tone: 2 }))
              } },
            { what: "added with no calendars", until: () => flow.settled && test.addedName === "Fastmail",
              then: () => {
                  flow.connected = false
                  check(test.addedCalendars.length === 0, "no calendars")
                  // Google's calendar uses Google's sign-in: no CalDAV step.
                  flow.found = Object.assign({}, flow.found, { known: "gmail", profile: "google", calendar_host: null })
                  check(!flow.wantsCalendar, "no CalDAV step for Google")
              } },
        ]
    }
}
