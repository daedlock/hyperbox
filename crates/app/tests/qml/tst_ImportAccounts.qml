// env: HYPERBOX_IMPORT_HOME=crates/app/tests/fixtures/import-home
// env: HYPERBOX_IMPORT_PLATFORM=linux
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Accounts from other mail apps (artboard MoveIn) on the real
// Migrate and AccountSetup, in the demo service: no network and no keyring. Migrate scans the
// fixture home: Thunderbird with an IMAP account, a Gmail account, an account the demo has
// already (sam@example.com) and a POP account; Geary with an Outlook account. Real clicks on the
// found card, the rows, their boxes, Add, Back, Skip, Change server settings, Continue and the
// app password link; Enter and Escape as keys. The test results and the browser sign-in's ends
// are sent as the bridges' signals.
Item {
    id: test
    readonly property bool busy: driver.busy
    property string addedName: ""
    property var addedCalendars: null
    property var opened: []
    property int scans: 0

    function check(ok, what) {
        if (!ok) driver.fail(what)
    }
    function click(item) {
        check(item && item.visible && item.enabled, "clickable: " + (item ? item.text || item.label : "null"))
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    // A click on the row's text, away from its box.
    function clickRow(row) {
        events.mouseClick(row, row.width * 0.6, row.height - 18, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function type(text) {
        for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1)
    }
    function row(group, index) { return flow.importList.row(group, index) }
    // An account of the scan's answer (`migrate/accounts.rs`), with the servers its `found` has.
    function account(address, kind, profile, imap, extra) {
        const server = (host, port, security) => ({ host: host, port: port, security: security })
        return Object.assign({ address: address, name: "", label: "", kind: kind, sign_in: "password",
            needs_check: false, check: "", added: false,
            found: { address: address, profile: profile, from: "profile", verified: true,
                     settings: { imap: server(imap[0], imap[1], imap[2]), smtp: server(imap[0].replace("imap.", "smtp."), imap[3], imap[2]),
                                 user: address, sent_copy: profile !== "google" } } }, extra ?? {})
    }

    TestEvent { id: events }

    AddAccount {
        id: flow
        anchors.fill: parent
        googleSignIn: true
        openUrl: url => test.opened.push(url)
        onAdded: (name, calendars) => {
            test.addedName = name
            test.addedCalendars = calendars
        }
    }
    Connections {
        target: Migrate
        function onScanned() { test.scans += 1 }
    }

    StepDriver {
        id: driver
        timeout: 5000
        steps: [
            { what: "the chooser shows the found card when the scan answers",
              until: () => flow.settled && flow.step === "welcome" && flow.mailApps !== null && flow.importCard.visible
                  && flow.importReveal === 1,
              then: () => {
                  Theme.motionScale = 0
                  check(flow.importCard.title === "Found 2 mail apps", "the title, got " + flow.importCard.title)
                  check(flow.importCard.subtitle === "3 accounts you can add", "the subtitle, got " + flow.importCard.subtitle)
                  check(flow.importCard.headButton.text === "Add them" && flow.importCard.headButton.icon.name === "",
                        "Add them, with no icon")
                  check(flow.importCard.icon === "download", "the card's icon")
                  // The card is between the words and the buttons: 24 px under the words, 16 px
                  // over the buttons.
                  // (The card's box starts where the words end.)
                  const card = flow.importCard.mapToItem(flow, 0, 0)
                  const google = flow.googleButton.mapToItem(flow, 0, 0)
                  check(flow.importCard.y === 24, "24 px under the words, got " + flow.importCard.y)
                  check(Math.round(google.y - (card.y + flow.importCard.height)) === 16, "16 px over the buttons, got " + (google.y - card.y - flow.importCard.height))
                  click(flow.importCard.headButton)
              } },
            { what: "Add them: the accounts of each app, each address on once",
              until: () => flow.settled && flow.step === "importChoose",
              then: () => {
                  check(flow.sceneTitle.text === "Add your accounts", "the title, got " + flow.sceneTitle.text)
                  check(flow.sceneBody.text === "From the mail apps on this computer.", "the body, got " + flow.sceneBody.text)
                  check(flow.importList.width === 440, "the wide list, got " + flow.importList.width)
                  check(flow.importCount === 3 && flow.primaryButton.text === "Add 3 accounts", "Add 3 accounts, got " + flow.primaryButton.text)
                  check(flow.primaryButton.activeFocus, "the focus on Add")
                  check(row(0, 0).on && row(0, 1).on && row(1, 0).on, "the three accounts are on")
                  check(!row(0, 2).box.enabled && !row(0, 2).on, "the added account cannot be checked")
                  check(!row(0, 3).box.enabled && !row(0, 3).on, "the POP account cannot be checked")
                  click(flow.backButton)
              } },
            { what: "Back from the list: the chooser",
              until: () => flow.settled && flow.step === "welcome" && flow.importCard.visible,
              then: () => click(flow.importCard.headButton) },
            { what: "the list again", until: () => flow.settled && flow.step === "importChoose",
              then: () => {
                  clickRow(row(0, 0))
                  check(!row(0, 0).on && flow.importCount === 2, "a row click turns it off")
                  check(flow.primaryButton.text === "Add 2 accounts", "Add 2 accounts, got " + flow.primaryButton.text)
                  click(row(0, 0).box)
                  check(row(0, 0).on && flow.importCount === 3, "its box turns it on")
                  clickRow(row(0, 2))
                  events.mouseClick(row(0, 2).box, 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
                  clickRow(row(0, 3))
                  check(!row(0, 2).on && !row(0, 3).on && flow.importCount === 3, "the added and POP rows stay off")
                  // Only the IMAP account, for a queue of one that is skipped.
                  clickRow(row(0, 1))
                  clickRow(row(1, 0))
                  check(flow.importCount === 1 && flow.primaryButton.text === "Add 1 account", "Add 1 account, got " + flow.primaryButton.text)
                  clickRow(row(0, 0))
                  check(flow.importCount === 0 && !flow.primaryButton.enabled, "no account: Add is off")
                  clickRow(row(0, 0))
                  click(flow.primaryButton)
              } },
            { what: "Add: the first account with its servers",
              until: () => flow.settled && flow.step === "importSignIn" && flow.passwordField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Sign in to ana@example.com", "the title, got " + flow.sceneTitle.text)
                  check(flow.sceneBody.text === "Account 1 of 1 from Thunderbird", "the body, got " + flow.sceneBody.text)
                  click(flow.importSkipButton)
              } },
            { what: "every account skipped: the chooser again, with the card",
              until: () => flow.settled && flow.step === "welcome" && flow.importCard.visible,
              then: () => {
                  check(flow.importResults.length === 0 && flow.address === "", "nothing kept")
                  click(flow.importCard.headButton)
              } },
            { what: "the three accounts", until: () => flow.settled && flow.step === "importChoose" && flow.importCount === 3,
              then: () => click(flow.primaryButton) },
            { what: "account 1: the servers filled in, the password focused",
              until: () => flow.settled && flow.step === "importSignIn" && flow.passwordField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Sign in to ana@example.com", "the title, got " + flow.sceneTitle.text)
                  check(flow.sceneBody.text === "Account 1 of 3 from Thunderbird", "the body, got " + flow.sceneBody.text)
                  const s = flow.settings()
                  check(s.imap.host === "imap.example.com" && s.imap.port === 993 && s.imap.security === "tls"
                        && s.smtp.host === "smtp.example.com" && s.smtp.port === 587 && s.smtp.security === "starttls"
                        && s.user === "ana@example.com", "the servers, got " + JSON.stringify(s))
                  check(flow.importFactsItem.visible && flow.importFacts[0].value === "imap.example.com · TLS"
                        && flow.importFacts[1].value === "smtp.example.com · STARTTLS", "the facts, got " + JSON.stringify(flow.importFacts))
                  check(flow.importEditLink.visible && flow.importEditLink.text === "Change server settings"
                        && flow.importEditLink.icon.name === "pencil", "Change server settings")
                  check(flow.importSkipButton.visible && !flow.backButton.visible, "Skip this account, no Back")
                  check(flow.passwordField.label === "Password" && flow.passwordField.hint === "" && !flow.settingsLink.visible,
                        "a plain password, no app password hint")
                  check(flow.primaryButton.text === "Continue" && !flow.primaryButton.enabled, "Continue waits for the password")
                  type("secret")
                  click(flow.primaryButton)
                  // The demo would go to the network: the test answers.
                  AccountSetup.cancel()
                  AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "password" }))
              } },
            { what: "a wrong password: the field says it, with both ways on",
              until: () => flow.settled && flow.passwordField.error !== "" && flow.busy === "",
              then: () => {
                  check(flow.primaryButton.text === "Try again", "Try again, got " + flow.primaryButton.text)
                  check(flow.importEditLink.visible && flow.importSkipButton.visible && flow.importSkipButton.enabled, "Change server settings and Skip")
                  click(flow.importEditLink)
              } },
            { what: "Change server settings: the server form",
              until: () => flow.settled && flow.step === "manual" && flow.imapHostField.input.activeFocus,
              then: () => {
                  check(flow.imapHostField.text === "imap.example.com", "the server, got " + flow.imapHostField.text)
                  check(flow.importSkipButton.visible && flow.backButton.visible, "Skip and Back")
                  click(flow.backButton)
              } },
            { what: "Back: the sign-in again", until: () => flow.settled && flow.step === "importSignIn",
              then: () => {
                  // Enter on Skip skips: it runs no check with the typed password.
                  flow.importSkipButton.forceActiveFocus()
                  events.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
                  check(flow.busy === "", "no check runs, got busy " + flow.busy)
              } },
            { what: "Skip: account 2, a Google sign-in",
              until: () => flow.settled && flow.step === "importSignIn" && flow.importIndex === 1,
              then: () => {
                  check(flow.sceneTitle.text === "Sign in to ana.lima@example.net", "the title, got " + flow.sceneTitle.text)
                  check(flow.sceneBody.text === "Account 2 of 3 from Thunderbird", "the body, got " + flow.sceneBody.text)
                  check(flow.primaryButton.text === "Continue with Google" && flow.primaryButton.icon.name === "google", "Continue with Google")
                  check(!flow.passwordField.visible && !flow.importFactsItem.visible && !flow.importEditLink.visible, "no password, no servers")
                  check(flow.password === "", "the last password is gone")
                  click(flow.primaryButton)
              } },
            { what: "the Google browser sign-in with the address",
              until: () => flow.step === "google",
              then: () => {
                  check(flow.address === "ana.lima@example.net" && flow.googleFrom === "importSignIn", "the address, from the queue")
                  const url = "https://accounts.example.com/o/oauth2/auth"
                  MailService.googleSignIn(-1, "browser", "", url, "")
                  check(test.opened.length === 1 && test.opened[0] === url, "the browser opens, got " + JSON.stringify(test.opened))
              } },
            { what: "the demo refuses: Back returns to the queue",
              until: () => flow.settled && flow.step === "google" && flow.googleError !== null,
              then: () => click(flow.backButton) },
            { what: "the same account again", until: () => flow.settled && flow.step === "importSignIn" && flow.importIndex === 1,
              then: () => click(flow.primaryButton) },
            { what: "a cancelled sign-in returns to the queue", until: () => flow.step === "google",
              then: () => MailService.googleSignIn(-1, "cancelled", "", "", "") },
            { what: "the same account once more", until: () => flow.settled && flow.step === "importSignIn" && flow.importIndex === 1,
              then: () => click(flow.primaryButton) },
            { what: "Google adds it", until: () => flow.step === "google",
              then: () => MailService.googleSignIn(-1, "done", "ana.lima@example.net added", "", "") },
            { what: "account 3: a Microsoft sign-in, from Geary",
              until: () => flow.settled && flow.step === "importSignIn" && flow.importIndex === 2,
              then: () => {
                  check(flow.sceneBody.text === "Account 3 of 3 from Geary", "the body, got " + flow.sceneBody.text)
                  check(flow.primaryButton.text === "Continue with Microsoft" && flow.primaryButton.icon.name === "microsoft", "Continue with Microsoft")
                  click(flow.primaryButton)
              } },
            { what: "Microsoft says the account is in Hyperbox already", until: () => flow.step === "microsoft",
              then: () => MailService.microsoftSignIn(-1, "duplicate", JSON.stringify({ text: "This account is already in Hyperbox.", details: "" })) },
            { what: "the summary: what came in, and what was skipped",
              until: () => flow.settled && flow.step === "importSummary" && flow.primaryButton.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Your accounts are here", "the title, got " + flow.sceneTitle.text)
                  check(flow.sceneBody.text === "1 account came in. Its mail syncs from the server.", "the body, got " + flow.sceneBody.text)
                  const steps = flow.importSummarySteps.steps
                  check(steps.length === 3, "three rows, got " + JSON.stringify(steps))
                  check(steps[0].state === "info" && steps[0].label === "ana@example.com" && steps[0].meta === "skipped"
                        && steps[0].detail === "Add it later in Settings › Accounts.", "skipped, got " + JSON.stringify(steps[0]))
                  check(steps[1].state === "done" && steps[1].label === "ana.lima@example.net" && steps[1].meta === "Gmail",
                        "done, got " + JSON.stringify(steps[1]))
                  check(steps[2].state === "info" && steps[2].label === "ana.lima@example.org"
                        && steps[2].detail === "The account you signed in to is already in Hyperbox.", "the duplicate, got " + JSON.stringify(steps[2]))
                  check(!flow.backButton.visible && flow.keepOpen, "no Back; the page stays")
                  click(flow.primaryButton)
              } },
            { what: "Open the inbox", until: () => test.addedName !== "",
              then: () => {
                  // Thunderbird's label for it is its address: not a name, so the account keeps its own.
                  check(test.addedName === "ana.lima@example.net" && flow.handedOff, "the account that came in, got " + test.addedName)
                  // The account to rename is not there: nothing changes.
                  check(Migrate.keepNames("nobody@example.net", "Personal", "") === "", "no account, no name")
                  // The demo's accounts: Gmail (sam@example.com), Fastmail (sam@example.net) and
                  // Work (sam@example.org). A label is a name, cleaned; an address is not.
                  check(Migrate.keepNames("sam@example.net", " Per\u0007sonal\n mail ", "") === "Per sonal mail", "the label as a name")
                  check(Migrate.keepNames("sam@example.com", "SAM@example.com", "") === "", "an address is not a name")
                  // No two accounts share a name, also one that was just given and is not saved
                  // yet: the account then takes its address.
                  check(Migrate.keepNames("sam@example.com", "work", "") === "sam@example.com", "Work is taken")
                  check(Migrate.keepNames("sam@example.org", "Per sonal mail", "") === "sam@example.org", "a name just given is taken")
                  flow.handedOff = false
                  flow.importResults = []
                  test.scans = 0
                  flow.step = "welcome"
              } },
            // Google accounts, one address in two apps (the test sets the scan's answer).
            { what: "the chooser again", until: () => flow.settled && test.scans > 0,
              then: () => {
                  const google = address => test.account(address, "google", "google", ["imap.gmail.com", 993, "tls", 465], { sign_in: "oauth" })
                  flow.mailApps = [
                      { app: "thunderbird", name: "Thunderbird", profile_name: "", accounts: [google("w@example.net"), google("x@example.net"), google("y@example.net")] },
                      { app: "geary", name: "Geary", profile_name: "", accounts: [google("x@example.net")] }
                  ]
              } },
            { what: "one address in two apps is one account", until: () => flow.settled && flow.importCard.visible,
              then: () => {
                  check(flow.importCard.subtitle === "3 accounts you can add", "three addresses, got " + flow.importCard.subtitle)
                  click(flow.importCard.headButton)
              } },
            { what: "its first row is on", until: () => flow.settled && flow.step === "importChoose",
              then: () => {
                  check(row(0, 1).on && !row(1, 0).on && flow.importCount === 3, "Thunderbird's row only")
                  clickRow(row(1, 0))
                  check(!row(0, 1).on && row(1, 0).on && flow.importCount === 3, "Geary's row instead of Thunderbird's")
                  click(flow.primaryButton)
              } },
            { what: "account 1", until: () => flow.settled && flow.step === "importSignIn" && flow.importIndex === 0,
              then: () => {
                  check(flow.importQueue.map(q => q.account.address + "/" + q.app).join(" ")
                        === "w@example.net/Thunderbird y@example.net/Thunderbird x@example.net/Geary",
                        "the queue in the list's order, got " + JSON.stringify(flow.importQueue))
                  click(flow.primaryButton)
              } },
            // The person does not allow Hyperbox in Google's page, and takes an app password.
            // The demo's own refusal comes from another thread: this answer waits for it, else it
            // would replace the page.
            { what: "Google: not allowed", until: () => flow.step === "google" && flow.googleError !== null,
              then: () => MailService.googleSignIn(-1, "denied", "You did not allow Hyperbox to read your mail.", "", "") },
            { what: "the refusal page offers an app password, and Skip",
              until: () => flow.settled && flow.googleError !== null && flow.appPasswordButton && flow.appPasswordButton.visible,
              then: () => {
                  check(flow.importSkipButton.visible, "Skip this account")
                  click(flow.appPasswordButton)
              } },
            { what: "the app password page checks Gmail's servers for this account",
              until: () => flow.settled && flow.step === "gmailPassword",
              then: () => {
                  const s = flow.settings()
                  check(s.imap.host === "imap.gmail.com" && s.smtp.host === "smtp.gmail.com" && s.user === "w@example.net",
                        "Gmail's servers, got " + JSON.stringify(s))
                  check(flow.importSkipButton.visible && flow.backButton.visible, "Skip and Back")
                  click(flow.backButton)
              } },
            { what: "Back: the account in the queue, not the chooser",
              until: () => flow.settled && flow.step === "importSignIn",
              then: () => {
                  check(flow.importIndex === 0 && flow.importing && flow.sceneBody.text === "Account 1 of 3 from Thunderbird",
                        "account 1 of 3, got " + flow.sceneBody.text)
                  click(flow.primaryButton)
              } },
            { what: "Google says the account is in Hyperbox already", until: () => flow.step === "google",
              then: () => MailService.googleSignIn(-1, "duplicate", "This account is already in Hyperbox.", "", "") },
            { what: "skipped with its reason: account 2", until: () => flow.settled && flow.step === "importSignIn" && flow.importIndex === 1,
              then: () => {
                  check(flow.importResults.length === 1 && !flow.importResults[0].done
                        && flow.importResults[0].reason === "The account you signed in to is already in Hyperbox.",
                        "the reason, got " + JSON.stringify(flow.importResults))
                  click(flow.primaryButton)
              } },
            // In the browser, the person signs in to another account: the queue's x.
            { what: "Google adds another account than asked", until: () => flow.step === "google",
              then: () => MailService.googleSignIn(-1, "done", "x@example.net added", "", "") },
            { what: "the summary names the account that came in, once",
              until: () => flow.settled && flow.step === "importSummary",
              then: () => {
                  const steps = flow.importSummarySteps.steps
                  check(steps.length === 3, "three rows, got " + JSON.stringify(steps))
                  check(steps[1].state === "done" && steps[1].label === "x@example.net", "x came in, got " + JSON.stringify(steps[1]))
                  check(steps[2].state === "info" && steps[2].label === "y@example.net"
                        && steps[2].detail === "You signed in to x@example.net instead.", "y did not, got " + JSON.stringify(steps[2]))
                  flow.importResults = []
                  test.scans = 0
                  flow.step = "welcome"
              } },
            // Proton Mail through Bridge, and servers with no encryption.
            { what: "the chooser once more", until: () => flow.settled && test.scans > 0,
              then: () => {
                  flow.mailApps = [{ app: "thunderbird", name: "Thunderbird", profile_name: "", accounts: [
                      test.account("pia@proton.me", "imap", "proton", ["127.0.0.1", 1143, "starttls", 1025]),
                      test.account("lu@example.org", "imap", "generic", ["mail.example.org", 993, "tls", 465],
                                   { needs_check: true, check: "security" })
                  ] }]
              } },
            { what: "two accounts", until: () => flow.settled && flow.importCard.visible,
              then: () => click(flow.importCard.headButton) },
            { what: "the list", until: () => flow.settled && flow.step === "importChoose",
              then: () => click(flow.primaryButton) },
            { what: "a Proton account: Bridge's steps, with Skip",
              until: () => flow.settled && flow.step === "proton",
              then: () => {
                  check(flow.importIndex === 0 && flow.settings().imap.host === "127.0.0.1", "Bridge's servers, got " + JSON.stringify(flow.settings()))
                  check(flow.importSkipButton.visible && !flow.backButton.visible, "Skip, no Back")
                  click(flow.importSkipButton)
              } },
            { what: "servers with no encryption: the server form first, with its reason",
              until: () => flow.settled && flow.step === "manual" && flow.importIndex === 1,
              then: () => {
                  check(flow.importCheckBanner.visible, "the reason")
                  check(flow.importSkipButton.visible && !flow.backButton.visible, "Skip, no Back to a sign-in that skips the check")
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
                  check(flow.step === "manual", "Escape keeps the form")
                  click(flow.importSkipButton)
              } },
            { what: "both skipped: the chooser", until: () => flow.settled && flow.step === "welcome",
              then: () => {
                  check(!flow.importing && flow.importResults.length === 0, "the queue ended")
                  test.scans = 0
                  flow.step = "address"
                  flow.step = "welcome"
              } },
            { what: "no card when nothing can be added", until: () => flow.settled && test.scans > 0,
              then: () => {
                  flow.mailApps = [{ app: "thunderbird", name: "Thunderbird", profile_name: "", accounts: [
                      { address: "ana@example.org", name: "", label: "Home", kind: "pop", sign_in: "password", needs_check: false, check: "", added: false, found: null },
                      { address: "sam@example.com", name: "", label: "", kind: "imap", sign_in: "password", needs_check: false, check: "", added: true, found: {} }
                  ] }]
              } },
            { what: "the chooser as before", until: () => flow.settled && !flow.importOffered,
              then: () => {
                  check(!flow.importCard.visible && flow.importReveal === 0, "no card")
                  check(!flow.importCard.parent.visible, "no space for it")
              } },
            { what: "one app in two installs (the Microsoft Store too): each group says its install, or its folder when that is not enough",
              then: () => {
                  const group = (app, install, profile, place) => ({ app: app, name: app === "geary" ? "Geary" : "Thunderbird",
                      install: install, place: place, profile_name: profile, accounts: [test.account(app + install + place.length + "@example.org",
                      "imap", "generic", ["mail.example.org", 993, "tls", 465])] })
                  flow.mailApps = [group("thunderbird", "", "", "~/.thunderbird/a.default"),
                                   group("thunderbird", "flatpak", "", "~/.var/app/org.mozilla.thunderbird/.thunderbird/b.default"),
                                   group("thunderbird", "flatpak", "", "~/.var/app/org.mozilla.thunderbird_esr/.thunderbird/c.default"),
                                   group("thunderbird", "snap", "second", "~/snap/thunderbird/current/.config/thunderbird/d.second"),
                                   group("thunderbird", "store", "", "~\\AppData\\Local\\Packages\\MozillaThunderbird.MZLA_h5892qc0xkpca\\LocalCache\\Roaming\\Thunderbird\\Profiles\\e.default"),
                                   group("geary", "flatpak", "", "~/.var/app/org.gnome.Geary/config/geary")]
                  const captions = flow.mailApps.map(app => flow.importList.caption(app))
                  check(JSON.stringify(captions) === JSON.stringify(["Thunderbird",
                        "Thunderbird · Flatpak · ~/.var/app/org.mozilla.thunderbird/.thunderbird/b.default",
                        "Thunderbird · Flatpak · ~/.var/app/org.mozilla.thunderbird_esr/.thunderbird/c.default",
                        "Thunderbird · Snap · second", "Thunderbird · Microsoft Store", "Geary"]),
                        "the captions, got " + JSON.stringify(captions))
              } },
        ]
    }
}
