import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Add account with three choices (artboards
// SetupChooser, SetupAddress) on the real AccountSetup, in the demo service: no network and no
// keyring. Real clicks on each control: the chooser's three buttons, Continue, Type settings,
// Back, Edit, Use these servers, Connect, Cancel and Continue with Google. The demo finds
// providers by domain only; other lookup answers, the test results and the calendar answer are
// sent as AccountSetup's signals. The test checks the step shown, what the address step found
// and the servers and profile the app sends on, and that Back keeps the corrections.
Item {
    id: test
    readonly property bool busy: driver.busy
    property int foundAnswers: 0
    property string addedName: ""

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
    function retype(field, text) {
        field.input.forceActiveFocus()
        field.input.selectAll()
        type(text)
    }
    function found(address, extra) {
        const domain = address.slice(address.indexOf("@") + 1)
        const server = (host, port) => ({ host: host, port: port, security: "tls" })
        return JSON.stringify(Object.assign({
            address: address, duplicate: false, known: "", name: domain, source: "autoconfig",
            from: "mx", verified: false, calendar: false, calendar_host: null, profile: "generic", fallback_user: null,
            help: { app_password: null, settings: null, plans: null },
            settings: { imap: server("mail." + domain, 993), smtp: server("mail." + domain, 465), user: address, sent_copy: true }
        }, extra))
    }

    // The Fastmail profile's page (crates/providers).
    readonly property string fastmailPage: "https://www.fastmail.help/hc/en-us/articles/360058752854-App-passwords"

    TestEvent { id: events }

    AddAccount {
        id: flow
        anchors.fill: parent
        onAdded: name => test.addedName = name
    }
    Connections {
        target: AccountSetup
        function onFound() { test.foundAnswers += 1 }
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the chooser: three choices", until: () => flow.step === "welcome" && flow.googleButton.activeFocus,
              then: () => {
                  Theme.motionScale = 0
                  flow.syncWaitMax = 100
                  check(flow.scene === "welcome" && flow.sceneTitle.text === "Add your first account"
                        && flow.sceneBody.text === "Read Gmail, Outlook, iCloud and all your other mail in one fast inbox.", "the first-run words")
                  check(flow.googleButton.visible && flow.microsoftButton.visible && flow.otherButton.visible, "Google, Microsoft, Other provider")
                  check(flow.otherButton.text === "Other provider", "Other provider, got " + flow.otherButton.text)
                  check(!flow.cancelButton.visible, "first run: no Cancel")
                  click(flow.microsoftButton)
              } },
            { what: "Microsoft: no lookup, the browser sign-in reaches the demo service",
              until: () => flow.step === "microsoft" && flow.googleError !== null,
              then: () => {
                  check(flow.profile === "microsoft" && test.foundAnswers === 0, "no address lookup")
                  check(flow.googleError.details.includes("demo cannot add accounts"), "the demo's answer")
                  click(flow.backButton)
              } },
            { what: "Cancel goes back to the chooser", until: () => flow.step === "welcome",
              then: () => click(flow.googleButton) },
            { what: "Google: no lookup, the demo refuses before a browser opens",
              until: () => flow.step === "google" && flow.googleError !== null,
              then: () => {
                  check(flow.profile === "google" && test.foundAnswers === 0, "no address lookup")
                  click(flow.backButton)
              } },
            { what: "the chooser again", until: () => flow.step === "welcome",
              then: () => click(flow.otherButton) },
            { what: "Other provider: the address", until: () => flow.step === "address" && flow.addressField.input.activeFocus,
              then: () => {
                  check(flow.card.title === "Other provider" && flow.card.body === "Hyperbox finds your provider from your address.", "the SetupAddress words")
                  check(flow.primaryButton.text === "Continue" && !flow.primaryButton.enabled, "Continue is off with no address")
                  check(flow.backButton.text === "Back", "Back")
                  type("lina@north")
                  check(flow.primaryButton.enabled, "Continue is on for typed text (SetupAddress typed, invalid)")
                  click(flow.primaryButton)
              } },
            { what: "a partial address: the field says why", until: () => flow.addressField.error !== "",
              then: () => {
                  check(flow.addressField.error === "Type a full email address, for example name@example.com.", "the words, got " + flow.addressField.error)
                  check(test.foundAnswers === 0 && flow.busy === "", "no lookup")
                  type(".example")
                  check(flow.addressField.error === "", "typing clears the error")
                  click(flow.primaryButton)
              } },
            { what: "nothing found (the demo has no network): No settings found",
              until: () => flow.result === "notFound" && flow.foundCard.visible,
              then: () => {
                  check(test.foundAnswers === 1 && flow.step === "address", "one lookup, in place")
                  check(flow.foundCard.title === "No settings found" && flow.foundCard.subtitle === "north.example", "the card, got " + flow.foundCard.title)
                  check(!flow.passwordField.visible, "no password yet")
                  check(flow.primaryButton.text === "Type settings", "Type settings, got " + flow.primaryButton.text)
                  click(flow.primaryButton)
              } },
            { what: "Type settings: the server form, filled in", until: () => flow.step === "manual" && flow.imapHostField.input.activeFocus,
              then: () => {
                  check(flow.card.title === "Server settings" && flow.card.width === 560, "ImapCustom, 560 px")
                  check(flow.imapHostField.text === "imap.north.example" && flow.settings().smtp.host === "smtp.north.example", "the suggestions")
                  retype(flow.imapHostField, "mail.north.example")
                  flow.passwordField.input.forceActiveFocus()
                  type("abcd")
                  click(flow.backButton)
              } },
            { what: "Back keeps the corrections", until: () => flow.step === "address",
              then: () => {
                  check(flow.imapHost === "mail.north.example" && flow.password === "abcd", "the corrected server and the password")
                  check(flow.result === "notFound" && flow.address === "lina@north.example", "the address and what was found")
                  click(flow.backButton)
              } },
            { what: "Back to the chooser keeps the address", until: () => flow.step === "welcome",
              then: () => click(flow.otherButton) },
            { what: "the address step as it was", until: () => flow.step === "address",
              then: () => {
                  check(flow.address === "lina@north.example" && flow.result === "notFound", "the address and the result stay")
                  // An edit removes the result (T5) and Continue comes back.
                  retype(flow.addressField, "lina@fastmail.com")
                  check(flow.result === "" && flow.primaryButton.text === "Continue", "a new address: Continue")
                  check(flow.password === "", "the password goes with the old address")
                  click(flow.primaryButton)
              } },
            { what: "Fastmail found: the how-to and the app password", until: () => flow.result === "provider" && flow.passwordField.input.activeFocus,
              then: () => {
                  check(test.foundAnswers === 2, "a second lookup")
                  check(flow.foundCard.title === "Fastmail account found" && flow.foundCard.subtitle === "From the known providers", "the card, got " + flow.foundCard.title + " / " + flow.foundCard.subtitle)
                  check(flow.foundCard.headAction === "Open Fastmail" && flow.helpPage("app_password") === test.fastmailPage, "the Fastmail page")
                  check(flow.foundCard.steps.length === 3 && flow.foundCard.text.startsWith("Fastmail needs an app password"), "the how-to")
                  check(flow.passwordField.label === "App password", "an app password")
                  const s = flow.settings()
                  check(s.imap.host === "imap.fastmail.com" && s.imap.port === 993 && s.smtp.host === "smtp.fastmail.com" && s.user === "lina@fastmail.com",
                        "Fastmail's servers, got " + JSON.stringify(s))
                  check(flow.found.profile === "fastmail" && flow.wantsCalendar, "the Fastmail profile, with its calendar")
                  check(flow.primaryButton.text === "Connect" && !flow.primaryButton.enabled, "Connect waits for the password")
                  type("abcdabcdabcdabcd")
                  check(flow.primaryButton.enabled, "Connect is on")
                  // A refused app password: the field says it (SetupAddress failed).
                  AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "password" }))
              } },
            { what: "a refused app password", until: () => flow.passwordField.error !== "",
              then: () => {
                  check(flow.passwordField.error === "Fastmail did not accept this app password. Copy it again, or make a new one.", "the words, got " + flow.passwordField.error)
                  check(flow.foundCard.visible && !flow.foundHead.visible, "the how-to stays")
                  check(flow.passwordField.input.selectedText === flow.passwordField.text, "the password is selected")
                  // Google Workspace found by its mail server records.
                  retype(flow.addressField, "sam@studio.example")
                  AccountSetup.found(test.found("sam@studio.example", { known: "gmail", name: "Gmail", source: "preset", from: "mx", verified: true, profile: "google" }))
              } },
            { what: "Google found: Continue with Google, with its mark", until: () => flow.result === "google",
              then: () => {
                  check(flow.foundCard.title === "Google account found" && flow.foundCard.subtitle === "studio.example uses Google Workspace", "the card, got " + flow.foundCard.subtitle)
                  check(flow.foundCard.icon === "google", "the Google mark in the card head")
                  check(flow.primaryButton.text === "Continue with Google" && flow.primaryButton.icon.name === "google", "Continue with Google")
                  check(!flow.passwordField.visible && !flow.editButton.visible, "no password, no Edit")
                  click(flow.primaryButton)
              } },
            { what: "Continue with Google: the demo refuses", until: () => flow.step === "google" && flow.googleError !== null,
              then: () => {
                  check(flow.profile === "google", "the Google profile")
                  click(flow.backButton)
              } },
            { what: "Cancel returns to the provider found", until: () => flow.step === "address",
              then: () => {
                  check(flow.result === "google" && flow.address === "sam@studio.example", "still Google, same address")
                  // Microsoft 365 found by its tenant.
                  retype(flow.addressField, "sam@work.example.com")
                  AccountSetup.found(test.found("sam@work.example.com", { known: "microsoft365", name: "Microsoft 365", source: "preset", from: "tenant", verified: true, profile: "microsoft" }))
              } },
            { what: "Microsoft found", until: () => flow.result === "microsoft",
              then: () => {
                  check(flow.foundCard.title === "Microsoft account found" && flow.foundCard.subtitle === "work.example.com uses Microsoft 365", "the card, got " + flow.foundCard.subtitle)
                  check(flow.foundCard.icon === "microsoft", "the Microsoft mark")
                  check(flow.primaryButton.text === "Continue with Microsoft", "Continue with Microsoft")
                  // Servers from DNS that the person must confirm.
                  retype(flow.addressField, "lina@north.example")
                  AccountSetup.found(test.found("lina@north.example", {}))
              } },
            { what: "servers found, not confirmed", until: () => flow.result === "unverified",
              then: () => {
                  check(flow.foundCard.title === "Servers found, not confirmed" && flow.foundCard.subtitle === "From the mail server records of north.example", "the card")
                  check(flow.foundCard.facts.length === 2 && flow.foundCard.facts[0].value === "mail.north.example · 993 · TLS", "the servers, got " + JSON.stringify(flow.foundCard.facts))
                  check(flow.editButton.visible && flow.primaryButton.text === "Use these servers", "Edit and Use these servers")
                  check(!flow.passwordField.visible, "no password before the yes")
                  click(flow.editButton)
              } },
            { what: "Edit opens the server form with these servers", until: () => flow.step === "manual",
              then: () => {
                  check(flow.imapHostField.text === "mail.north.example", "the found server")
                  retype(flow.imapHostField, "imap.north.example")
                  click(flow.backButton)
              } },
            { what: "back at the servers to confirm", until: () => flow.step === "address" && flow.result === "unverified",
              then: () => {
                  check(flow.imapHost === "imap.north.example", "the correction stays, got " + flow.imapHost)
                  click(flow.primaryButton)
              } },
            { what: "the yes asks for the password in place", until: () => flow.passwordField.visible && flow.passwordField.input.activeFocus,
              then: () => {
                  check(flow.confirmed && flow.step === "address", "confirmed, same step")
                  check(flow.passwordField.label === "Password", "a plain password")
                  check(flow.primaryButton.text === "Connect", "Connect")
                  type("secret")
                  click(flow.primaryButton)
                  // The demo would ask the DNS for imap.north.example: its answer is dropped.
                  AccountSetup.cancel()
              } },
            { what: "connecting: the how-to folds, the checks show", until: () => flow.busy === "imap",
              then: () => {
                  check(flow.foundHead.visible && !flow.foundCard.visible, "the card folds to its head")
                  check(flow.connectSteps.visible && flow.connectSteps.steps[0].state === "run" && flow.connectSteps.steps[0].meta === "imap.north.example",
                        "Mail runs, got " + JSON.stringify(flow.connectSteps.steps))
                  check(flow.primaryButton.loading && !flow.primaryButton.enabled, "the button runs")
                  check(flow.backButton.text === "Cancel" && flow.addressField.input.readOnly && flow.passwordField.input.readOnly, "Cancel; fields read-only")
                  click(flow.backButton)
              } },
            { what: "Cancel stops the test, the step stays", until: () => flow.busy === "",
              then: () => {
                  check(flow.step === "address" && flow.password === "secret" && flow.foundCard.visible, "the step and the password stay")
                  click(flow.primaryButton)
                  AccountSetup.cancel()
              } },
            { what: "Connect again", until: () => flow.busy === "imap",
              then: () => {
                  check(JSON.stringify(flow.settings().imap) === JSON.stringify({ host: "imap.north.example", port: 993, security: "tls" }), "the corrected server goes to the check")
                  AccountSetup.stage("smtp")
              } },
            { what: "sending runs", until: () => flow.busy === "smtp",
              then: () => {
                  const s = flow.connectSteps.steps
                  check(s[0].state === "done" && s[1].state === "run" && s[2].label === "Calendar" && s[2].state === "wait", "the checks, got " + JSON.stringify(s))
                  AccountSetup.checked(JSON.stringify({ ok: true, can_move: true, has_archive: true, settings: flow.settings() }))
              } },
            { what: "the calendar check runs in place", until: () => flow.busy === "calendar",
              then: () => {
                  check(flow.step === "address" && flow.connectSteps.steps[2].state === "run", "Calendar runs in the address step")
                  AccountSetup.calendarFound(JSON.stringify({ ok: true, home_set: "https://dav.north.example/home/", host: "dav.north.example",
                      discovered: {}, calendars: [{ name: "Personal", color: null }, { name: "Work", color: null }] }))
              } },
            // The demo refuses every save: the address step says so, with Try again.
            { what: "the save: the record the app sends", until: () => flow.problemKind === "failed",
              then: () => {
                  const record = flow.saveRequest()
                  check(record.address === "lina@north.example" && record.profile === "generic", "the account, got " + JSON.stringify(record))
                  check(record.settings.imap.host === "imap.north.example" && record.settings.smtp.host === "mail.north.example", "the servers")
                  check(record.calendar !== null && record.calendar.home_set === "https://dav.north.example/home/", "the calendar")
                  check(flow.problemBanner.visible && flow.primaryButton.text === "Try again", "the refused save, Try again")
                  AccountSetup.saved(JSON.stringify({ ok: true, name: "north.example", tone: 2 }))
              } },
            { what: "Connected holds, then the account is added", until: () => flow.connected,
              then: () => {
                  check(flow.primaryButton.text === "Connected" && flow.primaryButton.icon.name === "check", "Connected with a check")
                  check(!flow.backButton.visible, "no Back")
                  check(flow.connectSteps.steps.every(s => s.state === "done") && flow.connectSteps.steps[2].meta === "2 calendars", "every check done, got " + JSON.stringify(flow.connectSteps.steps))
                  check(test.addedName === "", "not yet: Connected holds for min-spinner")
              } },
            { what: "first run: the first sync holds the page", until: () => flow.scene === "syncing",
              then: () => check(flow.sceneTitle.text === "Getting your mail" && test.addedName === "", "Getting your mail, not added yet") },
            { what: "then done names the address", until: () => flow.scene === "done",
              then: () => check(flow.sceneBody.text === "lina@north.example is on this computer.", "the address, got " + flow.sceneBody.text) },
            { what: "added after done", until: () => test.addedName === "north.example" },
        ]
    }
}
