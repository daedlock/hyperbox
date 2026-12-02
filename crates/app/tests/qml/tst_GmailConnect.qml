import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Gmail (artboards GmailConnect, GmailConnectThemes) on the real
// AccountSetup, in the demo service. Real clicks on every control the flow wires: the Gmail page's
// two other ways, the quiet links, the help card's footer action, "Show all steps" and "Hide
// steps", Change, the banner's action, "Not now". The routing after a refusal (`refusedBy`): Back
// from the app password and the own app goes to the refusal page, and no link leads to a path
// that already failed. Google's answers wait for the active window. Google's answers, the client
// file's and the save's are sent as the services' signals, except an unreadable file, which the
// real AccountSetup reads. Nothing here keeps a client file (Continue on a good file is not
// pressed: the Rust tests cover the save).
Item {
    id: test
    readonly property bool busy: driver.busy
    property string opened: ""
    property int raised: 0
    property int chose: 0
    property string addedName: ""
    readonly property string clientId: "481209537716-fake.apps.googleusercontent.com"

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function click(item) {
        check(item && item.visible && item.enabled, "clickable: " + (item ? item.text : "null"))
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function type(text) {
        for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1)
    }
    function key(k) { events.keyClick(k, Qt.NoModifier, -1) }
    function gmailFound(address) {
        return JSON.stringify({
            address: address, duplicate: false, known: "gmail", name: "Gmail", source: "preset", from: "profile",
            verified: true, calendar: false, calendar_host: null, profile: "google", fallback_user: null,
            help: { app_password: null, settings: null, plans: null },
            settings: { imap: { host: "imap.gmail.com", port: 993, security: "tls" }, smtp: { host: "smtp.gmail.com", port: 465, security: "tls" },
                        user: address, sent_copy: false }
        })
    }
    // A browser sign-in that waits, as the service reports it (no browser opens).
    function waitForGoogle() {
        flow.browserIssuer = "google"
        flow.googleFrom = "gmail"
        flow.googleError = null
        flow.step = "google"
    }
    function linkKeys() { return flow.shownLinks.map(l => l.key).join(",") }

    TestEvent { id: events }

    AddAccount {
        id: flow
        anchors.fill: parent
        firstRun: false
        openUrl: url => test.opened = url
        raiseWindow: () => test.raised += 1
        chooseClientFile: () => test.chose += 1
        onAdded: name => test.addedName = name
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the chooser", until: () => flow.settled && flow.step === "welcome",
              then: () => {
                  // The test decides when the window is active.
                  flow.windowActive = true
                  click(flow.googleButton)
              } },
            { what: "Continue with Google opens the Gmail page with three paths", until: () => flow.settled && flow.step === "gmail" && flow.primaryButton.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Sign in with Google" && flow.sceneBody.text === "One sign-in in your browser gives mail and calendar.", "the words, got " + flow.sceneBody.text)
                  check(flow.gmailCard.title === "Google shows a warning first" && flow.gmailCard.subtitle === "Its review of Hyperbox is not finished.", "the warning card")
                  check(flow.primaryButton.text === "Continue with Google" && flow.primaryButton.icon.name === "google" && flow.primaryButton.variant === "primary", "the one filled primary")
                  check(flow.waysList.visible && flow.waysList.label === "Other ways to connect", "the other ways")
                  const row = flow.waysList.row("password")
                  check(row.description === "No calendar. Needs 2‑Step Verification." && row.Accessible.name.startsWith("App password, "), "the row's second line and its name")
                  check(!flow.quietLinks.visible && flow.backButton.text === "Back", "no quiet links, Back")
                  click(row)
              } },
            { what: "App password: its page, focus in the empty address", until: () => flow.settled && flow.step === "gmailPassword" && flow.addressField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Sign in with an app password" && flow.sceneBody.text === "App passwords need 2‑Step Verification.", "the words")
                  check(flow.addressField.hideLabel && flow.passwordField.hideLabel && flow.passwordField.placeholderText === "App password, 16 letters", "no visible labels")
                  check(flow.appPasswordCard.title === "Make an app password" && !flow.primaryButton.enabled, "the card, Continue off")
                  type("you@gmail.com")
                  flow.passwordField.input.forceActiveFocus()
                  type("correcthorse1")
                  key(Qt.Key_Return)
              } },
            { what: "a short app password says why, Continue stays off", until: () => flow.passwordField.error !== "",
              then: () => {
                  check(flow.passwordField.error === "App passwords have 16 letters. This one does not.", "the short message, got " + flow.passwordField.error)
                  check(!flow.primaryButton.enabled && flow.step === "gmailPassword", "Continue off")
                  flow.passwordField.input.selectAll()
                  type("abcd efgh ijkl mnop")
              } },
            { what: "16 letters in four groups: Continue on", until: () => flow.primaryButton.enabled,
              then: () => {
                  check(flow.passwordField.error === "" && flow.appPasswordText === "abcdefghijklmnop", "the spaces do not count")
                  click(flow.appPasswordCard.headButton)
                  check(test.opened === "https://myaccount.google.com/apppasswords", "Open Google, got " + test.opened)
                  click(flow.noPasswordPageButton)
              } },
            { what: "Google shows no App passwords page (gmail.com): 2-Step Verification", until: () => flow.settled && flow.step === "gmailHelp" && flow.primaryButton.activeFocus,
              then: () => {
                  check(flow.gmailHelpCard.title === "Check 2‑Step Verification" && flow.gmailHelpCard.text.includes("use the Google sign-in"), "the card for no refusal")
                  check(test.linkKeys() === "signin", "the Google sign-in link, got " + test.linkKeys())
                  click(flow.primaryButton)
                  check(test.opened.includes("two-step-verification"), "Open 2-Step Verification")
                  key(Qt.Key_Escape)
              } },
            { what: "Esc: the app password page again", until: () => flow.settled && flow.step === "gmailPassword",
              then: () => {
                  click(flow.noPasswordPageButton)
              } },
            { what: "the help page again", until: () => flow.settled && flow.step === "gmailHelp",
              then: () => click(flow.quietLinks.link("signin")) },
            { what: "Use the Google sign-in: the Gmail page", until: () => flow.settled && flow.step === "gmail",
              then: () => click(flow.backButton) },
            { what: "Back: the chooser", until: () => flow.settled && flow.step === "welcome",
              then: () => click(flow.otherButton) },
            { what: "Other provider", until: () => flow.settled && flow.step === "address" && flow.addressField.input.activeFocus,
              then: () => {
                  flow.addressField.input.selectAll()
                  type("you@gmail.com")
                  AccountSetup.found(test.gmailFound("you@gmail.com"))
              } },
            { what: "a typed gmail.com address opens the Gmail page", until: () => flow.settled && flow.step === "gmail",
              then: () => {
                  check(flow.gmailFrom === "address" && flow.sceneBody.text === "Sign in as you@gmail.com in your browser.", "the typed words, got " + flow.sceneBody.text)
                  click(flow.waysList.row("ownapp"))
              } },
            { what: "Your own Google app: the guide and the file button", until: () => flow.settled && flow.step === "ownApp" && flow.primaryButton.activeFocus,
              then: () => {
                  check(flow.ownAppCard.steps.length === 4 && !flow.stepsToggle.visible && !flow.clientFileField.visible, "four steps, no file yet")
                  check(flow.primaryButton.text === "Choose the JSON file…" && flow.primaryButton.icon.name === "file", "Choose the JSON file…")
                  click(flow.primaryButton)
                  check(test.chose === 1, "the file dialog opens")
                  // The real AccountSetup reads a file that is not there.
                  flow.readClientFile("file:///nonexistent-hyperbox-test/client_secret.json")
              } },
            { what: "a file that cannot be read", until: () => flow.settled && flow.clientFile !== null && flow.busy === "",
              then: () => {
                  check(flow.clientFile.kind === "unreadable" && flow.clientFile.file === "client_secret.json", "unreadable, got " + JSON.stringify(flow.clientFile))
                  check(flow.clientFileField.error === "Hyperbox could not read this file. Choose it again.", "the field error")
                  check(flow.primaryButton.text === "Choose another JSON file…" && !flow.changeFileButton.visible, "Choose another, no Change")
                  // A good file (the answer of the read).
                  flow.busy = "client"
                  AccountSetup.googleClientRead(JSON.stringify({ ok: true, file: "client_secret_802113947286.apps.googleusercontent.com.json", project: "hyperbox-me-48213" }))
              } },
            { what: "a good file: the guide collapses to its last step", until: () => flow.settled && flow.clientFile?.ok === true && !flow.working,
              then: () => {
                  check(flow.ownAppCard.steps.length === 0 && flow.ownAppCard.text.includes("Publish"), "the last step only")
                  check(flow.stepsToggle.visible && flow.stepsToggle.text === "Show all steps", "Show all steps")
                  check(flow.clientFileOk.visible && flow.clientFileField.error === "", "the good-file line")
                  check(flow.primaryButton.text === "Continue with Google" && flow.primaryButton.icon.name === "google", "Continue with Google")
                  click(flow.changeFileButton)
                  check(test.chose === 2, "Change opens the dialog")
                  click(flow.stepsToggle)
              } },
            { what: "Show all steps: the four steps, focus stays", until: () => flow.ownSteps,
              then: () => {
                  check(flow.ownAppCard.steps.length === 4 && flow.stepsToggle.text === "Hide steps" && flow.stepsToggle.activeFocus, "Hide steps keeps the focus")
                  key(Qt.Key_Return)
              } },
            { what: "Enter on Hide steps collapses the guide", until: () => !flow.ownSteps,
              then: () => {
                  check(flow.step === "ownApp" && flow.stepsToggle.text === "Show all steps", "still the own app page")
                  flow.busy = "client"
                  AccountSetup.googleClientRead(JSON.stringify({ ok: false, file: "client_secret_web.json", kind: "web" }))
              } },
            { what: "a Web application client", until: () => flow.clientFile?.kind === "web",
              then: () => {
                  check(flow.clientFileField.error.startsWith("This client is a Web application.") && flow.ownAppCard.text.includes("Step 3"), "the web error, step 3")
                  flow.busy = "client"
                  AccountSetup.googleClientRead(JSON.stringify({ ok: false, file: "notes.json", kind: "notClient" }))
              } },
            { what: "not a client file", until: () => flow.clientFile?.kind === "notClient",
              then: () => {
                  check(flow.clientFileField.error.startsWith("Hyperbox found no Google client in this file."), "the bad-file error")
                  click(flow.backButton)
              } },
            { what: "Back with no refusal: the Gmail page", until: () => flow.settled && flow.step === "gmail",
              then: () => {
                  // Each file read asked for the window too (the real one and the three sent).
                  check(test.raised === 4, "each file read asks for the window, got " + test.raised)
                  test.raised = 0
                  test.waitForGoogle()
                  // Google answers while the browser has the focus.
                  flow.windowActive = false
                  MailService.googleSignIn(-1, "refusedAdmin", "The admin of your Google Workspace blocks apps that Google has not verified.", "", test.clientId)
              } },
            { what: "the answer waits for the window: it asks to come to the front", until: () => test.raised === 1,
              then: () => {
                  check(flow.googleError === null && flow.view === "waiting", "still waiting while the window is not active")
                  flow.windowActive = true
              } },
            { what: "the admin refusal shows when the window is active", until: () => flow.settled && flow.view === "browserError",
              then: () => {
                  check(flow.refusedBy === "admin" && flow.sceneTitle.text === "Google did not let Hyperbox sign in", "refused by the admin")
                  check(flow.clientIdField.visible && flow.clientIdField.value === test.clientId, "the client ID for the admin")
                  check(flow.primaryButton.text === "Use an app password" && flow.primaryButton.icon.name === "lock", "Use an app password")
                  check(!flow.quietLinks.visible && flow.backButton.text === "Back", "no own app link, Back")
                  click(flow.primaryButton)
              } },
            { what: "the app password with the typed address, focus in the password", until: () => flow.settled && flow.step === "gmailPassword" && flow.passwordField.input.activeFocus,
              then: () => {
                  check(flow.addressField.text === "you@gmail.com", "the address carries")
                  click(flow.backButton)
              } },
            { what: "Back after an admin refusal: the refusal page, not the Gmail page", until: () => flow.settled && flow.view === "browserError" && flow.googleState === "refusedAdmin",
              then: () => click(flow.backButton) },
            { what: "Back from the refusal: the Gmail page", until: () => flow.settled && flow.step === "gmail",
              then: () => {
                  test.waitForGoogle()
                  check(flow.refusedBy === "admin", "the refusal stays until a new sign-in")
                  MailService.googleSignIn(-1, "refused", "", "", "")
              } },
            { what: "the limit refusal", until: () => flow.settled && flow.view === "browserError" && flow.googleState === "refused",
              then: () => {
                  check(flow.refusedBy === "limit" && flow.googleBannerItem.text.startsWith("Until Google ends its review of Hyperbox"), "the limit words")
                  check(test.linkKeys() === "ownapp", "only the own app link, got " + test.linkKeys())
                  click(flow.quietLinks.link("ownapp"))
              } },
            { what: "the own app after the limit", until: () => flow.settled && flow.step === "ownApp",
              then: () => key(Qt.Key_Escape) },
            { what: "Esc after the limit: the refusal page", until: () => flow.settled && flow.googleState === "refused",
              then: () => click(flow.primaryButton) },
            { what: "the app password after the limit", until: () => flow.settled && flow.step === "gmailPassword",
              then: () => click(flow.noPasswordPageButton) },
            { what: "no App passwords page after the limit: the own app, never the sign-in", until: () => flow.settled && flow.step === "gmailHelp",
              then: () => {
                  check(test.linkKeys() === "ownapp" && flow.gmailHelpCard.text.includes("use your own Google app"), "the own app, got " + test.linkKeys())
                  // The app password worked: the account is saved.
                  flow.checkStep = "gmailPassword"
                  AccountSetup.saved(JSON.stringify({ ok: true, id: 7, name: "you@gmail.com", tone: 1 }))
              } },
            { what: "after a refusal: Gmail is connected, the calendar later", until: () => flow.settled && flow.step === "gmailCalendar",
              then: () => {
                  check(flow.sceneTitle.text === "Gmail is connected" && flow.primaryButton.text === "Go to your mail", "the words, Go to your mail")
                  check(!flow.secondaryButton.visible && !flow.backButton.visible && flow.keepOpen, "no Not now, no Back, the page stays")
                  check(test.linkKeys() === "ownapp", "the own app for the calendar (gmail.com, limit)")
                  key(Qt.Key_Escape)
                  check(flow.step === "gmailCalendar", "Esc does nothing after the save")
                  click(flow.quietLinks.link("ownapp"))
              } },
            { what: "the own app for the calendar only", until: () => flow.settled && flow.step === "ownApp",
              then: () => {
                  check(flow.ownForCalendar && flow.keepOpen, "the calendar of the saved account")
                  click(flow.backButton)
              } },
            { what: "Back: the calendar page again", until: () => flow.settled && flow.step === "gmailCalendar",
              then: () => {
                  // The app password was the first choice: the calendar sign-in is offered.
                  flow.refusedBy = "none"
              } },
            { what: "the calendar page with no refusal", until: () => flow.settled && flow.primaryButton.text === "Sign in for the calendar",
              then: () => {
                  check(flow.sceneTitle.text === "Add your calendar?" && flow.secondaryButton.text === "Not now", "Add your calendar?, Not now")
                  check(test.linkKeys() === "", "no link")
                  click(flow.secondaryButton)
              } },
            { what: "Not now: the account without its calendar", until: () => test.addedName === "you@gmail.com",
              then: () => {
                  test.waitForGoogle()
                  MailService.googleSignIn(-1, "denied", "Google did not give Hyperbox access to Gmail. Sign in again, and allow access to Gmail and your email address.", "", "")
              } },
            { what: "denied is not a refusal: Sign in again, and the app password", until: () => flow.settled && flow.googleState === "denied",
              then: () => {
                  check(flow.refusedBy === "none" && flow.sceneTitle.text === "Google did not give Hyperbox access", "denied, no refusal")
                  check(flow.primaryButton.text === "Sign in again" && test.linkKeys() === "password", "Sign in again, Use an app password")
                  click(flow.appPasswordButton)
              } },
            { what: "Back after denied: the Gmail page", until: () => flow.settled && flow.step === "gmailPassword",
              then: () => click(flow.backButton) },
            { what: "the Gmail page", until: () => flow.settled && flow.step === "gmail",
              then: () => {
                  // The 60 s banner, at 300 ms; a return counts after 200 ms.
                  flow.blockedAfter = 300
                  flow.returnAfter = 200
                  test.waitForGoogle()
                  flow.windowActive = false
              } },
            { what: "the wait: the steps, Cancel focused, no banner", until: () => flow.settled && flow.view === "waiting" && flow.blockDue,
              then: () => {
                  check(flow.waitSteps.visible && flow.waitSteps.steps.length === 2, "the warning steps")
                  check(!flow.googleBlocked && !flow.blockedBanner.shown, "a due banner waits for the active window")
                  flow.windowActive = true
              } },
            { what: "active again: the banner grows in", until: () => flow.blockedBanner.visible && flow.blockedBanner.implicitHeight > 40,
              then: () => {
                  check(flow.blockedBanner.stacked && flow.blockedBanner.action === "Use an app password", "the action under the text")
                  click(flow.sceneAppPasswordButton)
              } },
            { what: "the banner's action: the app password", until: () => flow.settled && flow.step === "gmailPassword",
              then: () => {
                  flow.blockedAfter = 60000
                  // A new sign-in starts with nothing due (startBrowserSignIn does it).
                  flow.blockDue = false
                  test.waitForGoogle()
                  // The browser opens now: a return before `returnAfter` shows nothing.
                  MailService.googleSignIn(-1, "browser", "", "https://accounts.example.com/consent", "")
                  flow.windowActive = false
                  flow.windowActive = true
              } },
            { what: "an early return: no banner", until: () => flow.settled && flow.view === "waiting" && test.opened === "https://accounts.example.com/consent",
              then: () => {
                  check(!flow.googleBlocked, "no banner before the browser was open long enough")
                  flow.windowActive = false
                  later.start()
              } },
            { what: "a return after the browser was open long enough: the banner", until: () => flow.googleBlocked,
              then: () => {
                  check(flow.view === "waiting" && flow.googleError === null, "still waiting")
                  MailService.googleSignIn(-1, "partial", "Google did not give Hyperbox access to mail. Sign in again, and check “Select all”.", "", "")
              } },
            { what: "partial: Sign in again, and the app password", until: () => flow.settled && flow.googleState === "partial",
              then: () => {
                  check(flow.sceneTitle.text === "Hyperbox needs access to mail" && flow.googleBannerItem.tone === "warning", "partial words")
                  check(flow.primaryButton.text === "Sign in again" && test.linkKeys() === "password", "Sign in again, the app password")
                  // Google ends the own app's sign-in in 7 days.
                  test.waitForGoogle()
                  MailService.googleSignIn(-1, "done", "you@gmail.com added.", "", JSON.stringify({ id: 9, ends: new Date(2026, 11, 9, 12).getTime() }))
              } },
            { what: "an own app in Testing", until: () => flow.settled && flow.step === "ownAppTesting",
              then: () => {
                  check(flow.sceneBody.text === "Google ends the sign-in of you@gmail.com on 9 December.", "the date from Google, got " + flow.sceneBody.text)
                  check(flow.primaryButton.text === "Sign in again" && flow.secondaryButton.text === "Continue for now" && flow.keepOpen, "Sign in again, Continue for now")
                  test.addedName = ""
                  click(flow.secondaryButton)
              } },
            { what: "Continue for now: the account", until: () => test.addedName === "you@gmail.com" },
        ]
    }
    // The browser has been open longer than `returnAfter` when the window is active again.
    Timer {
        id: later
        interval: 300
        onTriggered: flow.windowActive = true
    }
}
