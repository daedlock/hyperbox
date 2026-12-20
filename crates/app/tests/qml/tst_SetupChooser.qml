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
        googleSignIn: true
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
            { what: "the chooser: three choices", until: () => flow.settled && flow.step === "welcome" && flow.googleButton.activeFocus,
              then: () => {
                  Theme.motionScale = 0
                  flow.syncWaitMax = 1500
                  check(flow.view === "welcome" && flow.sceneTitle.text === "Add your first account"
                        && flow.sceneBody.text === "Read Gmail, Outlook, iCloud and all your other mail in one fast inbox.", "the first-run words")
                  check(flow.googleButton.visible && flow.microsoftButton.visible && flow.otherButton.visible, "Google, Microsoft, Other provider")
                  check(flow.otherButton.text === "Other provider", "Other provider, got " + flow.otherButton.text)
                  check(!flow.cancelButton.visible, "first run: no Cancel")
                  click(flow.microsoftButton)
              } },
            { what: "Microsoft: no lookup, the browser sign-in reaches the demo service",
              until: () => flow.settled && flow.step === "microsoft" && flow.googleError !== null,
              then: () => {
                  check(flow.profile === "microsoft" && test.foundAnswers === 0, "no address lookup")
                  check(flow.googleError.details.includes("demo cannot add accounts"), "the demo's answer")
                  click(flow.backButton)
              } },
            { what: "Cancel goes back to the chooser", until: () => flow.settled && flow.step === "welcome",
              then: () => click(flow.googleButton) },
            { what: "the Gmail page: the Google sign-in first", until: () => flow.settled && flow.step === "gmail" && flow.primaryButton.activeFocus,
              then: () => click(flow.primaryButton) },
            { what: "Google: no lookup, the demo refuses before a browser opens",
              until: () => flow.settled && flow.step === "google" && flow.googleError !== null,
              then: () => {
                  check(flow.profile === "google" && test.foundAnswers === 0, "no address lookup")
                  click(flow.backButton)
              } },
            { what: "Back from the error: the Gmail page, then the chooser", until: () => flow.settled && flow.step === "gmail",
              then: () => click(flow.backButton) },
            { what: "the chooser again", until: () => flow.settled && flow.step === "welcome",
              then: () => click(flow.otherButton) },
            { what: "Other provider: the address", until: () => flow.settled && flow.step === "address" && flow.addressField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Your email address" && flow.sceneBody.text === "Hyperbox finds the settings of your provider.", "the MailOnboard address words")
                  check(flow.primaryButton.text === "Continue" && !flow.primaryButton.enabled, "Continue is off with no address")
                  check(flow.backButton.text === "Back", "Back")
                  type("lina@north")
                  check(!flow.primaryButton.enabled && flow.addressField.error === "", "Continue stays off for a partial address, with no error")
                  events.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
                  check(test.foundAnswers === 0 && flow.busy === "", "Enter does not look up a partial address")
                  type(".example")
                  check(flow.primaryButton.enabled, "Continue is on for a full address")
                  click(flow.primaryButton)
              } },
            { what: "nothing found (the demo has no network): No settings found",
              until: () => flow.settled && flow.result === "notFound" && flow.foundCard.visible,
              then: () => {
                  check(test.foundAnswers === 1 && flow.step === "address" && flow.view === "found", "one lookup, the found view")
                  check(flow.sceneTitle.text === "No settings found" && flow.sceneBody.text === "lina@north.example", "the words, got " + flow.sceneTitle.text)
                  check(flow.foundCard.title === "north.example", "the card, got " + flow.foundCard.title)
                  check(!flow.passwordField.visible && !flow.addressField.visible, "no field")
                  check(flow.primaryButton.text === "Type settings", "Type settings, got " + flow.primaryButton.text)
                  click(flow.primaryButton)
              } },
            { what: "Type settings: the server form, filled in", until: () => flow.settled && flow.step === "manual" && flow.imapHostField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Server settings", "the title, got " + flow.sceneTitle.text)
                  check(flow.imapHostField.label === "Incoming server (IMAP)" && flow.imapPortField.width === 92, "the server and its 92 px port")
                  check(flow.imapHostField.text === "imap.north.example" && flow.settings().smtp.host === "smtp.north.example", "the suggestions")
                  retype(flow.imapHostField, "mail.north.example")
                  flow.passwordField.input.forceActiveFocus()
                  type("abcd")
                  click(flow.backButton)
              } },
            { what: "Back keeps the corrections", until: () => flow.settled && flow.step === "address" && flow.view === "found",
              then: () => {
                  check(flow.imapHost === "mail.north.example" && flow.password === "abcd", "the corrected server and the password")
                  check(flow.result === "notFound" && flow.address === "lina@north.example", "the address and what was found")
                  click(flow.backButton)
              } },
            { what: "Back from what was found: the address again", until: () => flow.settled && flow.view === "address",
              then: () => {
                  check(flow.address === "lina@north.example" && flow.result === "" && flow.password === "", "the address stays, what was found goes")
                  click(flow.backButton)
              } },
            { what: "Back to the chooser keeps the address", until: () => flow.settled && flow.step === "welcome",
              then: () => click(flow.otherButton) },
            { what: "the address step as it was", until: () => flow.settled && flow.step === "address" && flow.addressField.input.activeFocus,
              then: () => {
                  check(flow.address === "lina@north.example", "the address stays")
                  retype(flow.addressField, "lina@fastmail.com")
                  check(flow.result === "" && flow.primaryButton.text === "Continue", "a new address: Continue")
                  click(flow.primaryButton)
              } },
            { what: "Fastmail found: Sign in to Fastmail, the app password", until: () => flow.settled && flow.view === "password" && flow.passwordField.input.activeFocus,
              then: () => {
                  check(test.foundAnswers === 2 && flow.result === "provider", "a second lookup")
                  check(flow.sceneTitle.text === "Sign in to Fastmail" && flow.sceneBody.text === "lina@fastmail.com", "the words, got " + flow.sceneTitle.text)
                  check(!flow.foundCard.visible, "no card: the field says how")
                  check(flow.passwordField.label === "App password" && flow.passwordField.hint === "Fastmail needs an app password for mail apps. Make one in your Fastmail settings.",
                        "the label and the hint, got " + flow.passwordField.hint)
                  check(flow.settingsLink.visible && flow.settingsLink.text === "Open Fastmail settings" && flow.helpPage("app_password") === test.fastmailPage, "the Fastmail page")
                  check(flow.backButton.visible && flow.backButton.text === "Back", "Back is the second action")
                  const s = flow.settings()
                  check(s.imap.host === "imap.fastmail.com" && s.imap.port === 993 && s.smtp.host === "smtp.fastmail.com" && s.user === "lina@fastmail.com",
                        "Fastmail's servers, got " + JSON.stringify(s))
                  check(flow.found.profile === "fastmail" && flow.wantsCalendar, "the Fastmail profile, with its calendar")
                  check(flow.primaryButton.text === "Continue" && !flow.primaryButton.enabled, "Continue waits for the password")
                  type("abcdabcdabcdabcd")
                  check(flow.primaryButton.enabled, "Continue is on")
                  // A refused app password: the field says it (MailOnboard wrong).
                  AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "password" }))
              } },
            { what: "a refused app password", until: () => flow.settled && flow.passwordField.error !== "",
              then: () => {
                  check(flow.passwordField.error === "Fastmail did not accept this app password. Your Fastmail password does not work here: make an app password in your Fastmail settings.", "the words, got " + flow.passwordField.error)
                  check(flow.primaryButton.text === "Try again", "Try again, got " + flow.primaryButton.text)
                  check(flow.passwordField.input.selectedText === flow.passwordField.text, "the password is selected")
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "Esc: the address again", until: () => flow.settled && flow.view === "address" && flow.addressField.input.activeFocus,
              then: () => {
                  // Google Workspace found by its mail server records.
                  retype(flow.addressField, "sam@studio.example")
                  AccountSetup.found(test.found("sam@studio.example", { known: "gmail", name: "Gmail", source: "preset", from: "mx", verified: true, profile: "google" }))
              } },
            { what: "a Google Workspace domain: the Gmail page with three paths", until: () => flow.settled && flow.step === "gmail" && flow.primaryButton.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Sign in with Google" && flow.sceneBody.text === "studio.example uses Google Workspace.", "the words, got " + flow.sceneBody.text)
                  check(flow.gmailCard.title === "Google shows a warning first", "the warning card, got " + flow.gmailCard.title)
                  check(flow.primaryButton.text === "Continue with Google" && flow.primaryButton.icon.name === "google", "Continue with Google")
                  check(flow.waysList.visible && !flow.passwordField.visible && !flow.editButton.visible, "the other ways, no password, no Edit")
                  click(flow.primaryButton)
              } },
            { what: "Continue with Google: the demo refuses", until: () => flow.settled && flow.step === "google" && flow.googleError !== null,
              then: () => {
                  check(flow.profile === "google", "the Google profile")
                  click(flow.backButton)
              } },
            { what: "Cancel returns to the Gmail page", until: () => flow.settled && flow.step === "gmail",
              then: () => click(flow.backButton) },
            { what: "Back: the address, kept", until: () => flow.settled && flow.view === "address",
              then: () => {
                  check(flow.address === "sam@studio.example", "the address is kept, got " + flow.address)
                  // Microsoft 365 found by its tenant.
                  retype(flow.addressField, "sam@work.example.com")
                  AccountSetup.found(test.found("sam@work.example.com", { known: "microsoft365", name: "Microsoft 365", source: "preset", from: "tenant", verified: true, profile: "microsoft" }))
              } },
            { what: "Microsoft found", until: () => flow.settled && flow.result === "microsoft",
              then: () => {
                  check(flow.foundCard.title === "work.example.com uses Microsoft 365", "the card, got " + flow.foundCard.title)
                  check(flow.foundCard.icon === "microsoft", "the Microsoft mark")
                  check(flow.primaryButton.text === "Continue with Microsoft", "Continue with Microsoft")
                  click(flow.backButton)
              } },
            { what: "Back: the address once more", until: () => flow.settled && flow.view === "address",
              then: () => {
                  // Servers from DNS that the person must confirm.
                  retype(flow.addressField, "lina@north.example")
                  AccountSetup.found(test.found("lina@north.example", {}))
              } },
            { what: "servers found, not confirmed", until: () => flow.settled && flow.result === "unverified",
              then: () => {
                  check(flow.sceneTitle.text === "Servers found, not confirmed" && flow.foundCard.title === "From the mail server records of north.example", "the card")
                  check(flow.foundCard.facts.length === 2 && flow.foundCard.facts[0].value === "mail.north.example · 993 · TLS", "the servers, got " + JSON.stringify(flow.foundCard.facts))
                  check(flow.editButton.visible && flow.primaryButton.text === "Use these servers", "Edit and Use these servers")
                  check(!flow.passwordField.visible, "no password before the yes")
                  click(flow.editButton)
              } },
            { what: "Edit opens the server form with these servers", until: () => flow.settled && flow.step === "manual",
              then: () => {
                  check(flow.imapHostField.text === "mail.north.example", "the found server")
                  retype(flow.imapHostField, "imap.north.example")
                  click(flow.backButton)
              } },
            { what: "back at the servers to confirm", until: () => flow.settled && flow.step === "address" && flow.result === "unverified",
              then: () => {
                  check(flow.imapHost === "imap.north.example", "the correction stays, got " + flow.imapHost)
                  click(flow.primaryButton)
              } },
            { what: "the yes asks for the password", until: () => flow.settled && flow.passwordField.visible && flow.passwordField.input.activeFocus,
              then: () => {
                  check(flow.confirmed && flow.step === "address" && flow.view === "password", "confirmed, the password view")
                  check(flow.sceneTitle.text === "Sign in to north.example", "the title, got " + flow.sceneTitle.text)
                  check(flow.passwordField.label === "Password" && flow.foundCard.visible && flow.editButton.visible && flow.backButton.visible, "a plain password, the servers, Edit and Back")
                  check(flow.primaryButton.text === "Continue", "Continue")
                  type("secret")
                  click(flow.primaryButton)
                  // The demo would ask the DNS for imap.north.example: its answer is dropped.
                  AccountSetup.cancel()
              } },
            { what: "connecting: the checks show", until: () => flow.settled && flow.busy === "imap",
              then: () => {
                  check(flow.view === "checking" && !flow.passwordField.visible, "the checking view")
                  check(flow.connectSteps.visible && flow.connectSteps.steps[0].state === "run" && flow.connectSteps.steps[0].meta === "imap.north.example",
                        "Mail runs, got " + JSON.stringify(flow.connectSteps.steps))
                  check(flow.primaryButton.loading && !flow.primaryButton.enabled, "the button runs")
                  check(flow.backButton.text === "Cancel", "Cancel")
                  click(flow.backButton)
              } },
            { what: "Cancel stops the test, the step stays", until: () => flow.settled && flow.busy === "",
              then: () => {
                  check(flow.view === "password" && flow.password === "secret" && flow.foundCard.visible, "the view and the password stay")
                  click(flow.primaryButton)
                  AccountSetup.cancel()
              } },
            { what: "Connect again", until: () => flow.settled && flow.busy === "imap",
              then: () => {
                  check(JSON.stringify(flow.settings().imap) === JSON.stringify({ host: "imap.north.example", port: 993, security: "tls" }), "the corrected server goes to the check")
                  AccountSetup.stage("smtp")
              } },
            { what: "sending runs", until: () => flow.settled && flow.busy === "smtp",
              then: () => {
                  const s = flow.connectSteps.steps
                  check(s[0].state === "done" && s[1].state === "run" && s[2].label === "Calendar" && s[2].state === "wait", "the checks, got " + JSON.stringify(s))
                  AccountSetup.checked(JSON.stringify({ ok: true, can_move: true, has_archive: true, settings: flow.settings() }))
              } },
            { what: "the calendar check runs in place", until: () => flow.settled && flow.busy === "calendar",
              then: () => {
                  check(flow.step === "address" && flow.view === "checking" && flow.connectSteps.steps[2].state === "run", "Calendar runs in the checks")
                  AccountSetup.calendarFound(JSON.stringify({ ok: true, home_set: "https://dav.north.example/home/", host: "dav.north.example",
                      discovered: {}, calendars: [{ name: "Personal", color: null }, { name: "Work", color: null }] }))
              } },
            // The demo refuses every save: the password view says so, with Try again.
            { what: "the save: the record the app sends", until: () => flow.settled && flow.problemKind === "failed",
              then: () => {
                  const record = flow.saveRequest()
                  check(record.address === "lina@north.example" && record.profile === "generic", "the account, got " + JSON.stringify(record))
                  check(record.settings.imap.host === "imap.north.example" && record.settings.smtp.host === "mail.north.example", "the servers")
                  check(record.calendar !== null && record.calendar.home_set === "https://dav.north.example/home/", "the calendar")
                  check(flow.problemBanner.visible && flow.primaryButton.text === "Try again", "the refused save, Try again")
                  AccountSetup.saved(JSON.stringify({ ok: true, name: "north.example", tone: 2 }))
              } },
            { what: "Connected holds, then the account is added", until: () => flow.settled && flow.connected,
              then: () => {
                  check(flow.primaryButton.text === "Connected" && flow.primaryButton.icon.name === "check", "Connected with a check")
                  check(!flow.backButton.visible, "no Back")
                  check(flow.connectSteps.steps.every(s => s.state === "done") && flow.connectSteps.steps[2].meta === "2 calendars", "every check done, got " + JSON.stringify(flow.connectSteps.steps))
                  check(test.addedName === "", "not yet: Connected holds for min-spinner")
              } },
            { what: "first run: the first sync holds the page", until: () => flow.settled && flow.view === "syncing",
              then: () => check(flow.sceneTitle.text === "Getting your mail" && test.addedName === "", "Getting your mail, not added yet") },
            { what: "then done names the address", until: () => flow.settled && flow.view === "done",
              then: () => check(flow.sceneBody.text === "lina@north.example is on this computer.", "the address, got " + flow.sceneBody.text) },
            { what: "added after done", until: () => flow.settled && test.addedName === "north.example" },
        ]
    }
}
