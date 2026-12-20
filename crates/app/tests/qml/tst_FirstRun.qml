import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. First-run setup (AddAccount.qml) on the real AccountSetup, in
// the demo service: no network and no keyring. Real clicks and keys move through Welcome, the
// address, a provider found, the server form, the limits notice and back. The test results (`checked`) are sent as the
// AccountSetup signal; saving runs for real and the demo refuses it. Google sign-in runs for
// real too: the demo refuses it before any browser opens.
Item {
    id: test
    readonly property bool busy: driver.busy
    property int closedCount: 0
    property string addedName: ""

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function click(item) {
        check(item.visible && item.enabled, "clickable: " + (item.text || item.label))
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function type(text) {
        for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1)
    }
    function key(k) { events.keyClick(k, Qt.NoModifier, -1) }

    TestEvent { id: events }

    AddAccount {
        id: flow
        anchors.fill: parent
        googleSignIn: true
        onClosed: test.closedCount += 1
        onAdded: name => test.addedName = name
    }

    readonly property string demoAddress: JSON.parse(MailService.accountsJson)[0].address

    // Each step waits until `until` holds (at most 3 s), then runs `then`.
    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "Welcome shows", until: () => flow.settled && flow.step === "welcome" && flow.googleButton.activeFocus,
              then: () => click(flow.otherButton) },
            { what: "Other provider asks for the address", until: () => flow.settled && flow.step === "address" && flow.addressField.input.activeFocus,
              then: () => {
                  check(!flow.primaryButton.enabled, "Continue is off with no address (" + flow.primaryButton.text + ", " + flow.primaryEnabled + ", address \"" + flow.address + "\", busy " + flow.busy + ")")
                  type("lina@fastmail.com")
                  check(flow.primaryButton.enabled && flow.primaryButton.text === "Continue", "Continue is on")
                  key(Qt.Key_Return)
              } },
            { what: "Fastmail is found from its profile", until: () => flow.settled && flow.result === "provider" && flow.passwordField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Sign in to Fastmail", "the words name Fastmail, got " + flow.sceneTitle.text)
                  check(flow.passwordField.label === "App password", "an app password")
                  check(flow.settingsLink.text === "Open Fastmail settings", "the Fastmail page")
                  check(!flow.primaryButton.enabled, "Continue is off with no password")
                  type("abcd")
                  check(flow.primaryButton.enabled && flow.primaryButton.text === "Continue", "Continue is on")
                  // While Hyperbox connects, the read-only fields lose focus; Esc still reaches the page.
                  flow.busy = "imap"
                  check(!flow.passwordField.input.activeFocus && flow.activeFocus, "the page has focus while connecting")
                  flow.busy = ""
                  // The test cannot find the server: the server form, with the field that says so.
                  AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "not_found" }))
              } },
            { what: "a server not found opens the server form, filled in", until: () => flow.settled && flow.step === "manual",
              then: () => {
                  check(flow.imapHostField.error === "Hyperbox cannot find imap.fastmail.com. Check the server name.", "the field says it, got " + flow.imapHostField.error)
                  check(flow.imapHostField.text === "imap.fastmail.com", "the IMAP host is filled in")
                  check(flow.imapPortField.text === "993", "port 993")
                  flow.imapSecurityField.activated("starttls")
                  check(flow.imapPortField.text === "143", "STARTTLS moves the port to 143, got " + flow.imapPortField.text)
                  flow.imapPortField.input.forceActiveFocus()
                  flow.imapPortField.input.selectAll()
                  type("1993")
                  flow.imapSecurityField.activated("tls")
                  check(flow.imapPort === 1993, "a typed port stays, got " + flow.imapPort)
                  click(flow.backButton)
              } },
            { what: "Back returns to the provider found", until: () => flow.settled && flow.step === "address" && flow.result === "provider",
              then: () => {
                  check(flow.imapPort === 1993 && flow.password === "abcd", "the corrections stay")
                  // The test fails at sign-in: the password field says so and takes focus.
                  AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "password" }))
              } },
            { what: "a refused Fastmail password shows on the field", until: () => flow.settled && flow.passwordField.error !== "",
              then: () => {
                  check(flow.passwordField.error === "Fastmail did not accept this app password. Your Fastmail password does not work here: make an app password in your Fastmail settings.", "MailOnboard wrong, got " + flow.passwordField.error)
                  check(flow.passwordField.input.selectedText === flow.passwordField.text, "the password is selected")
                  AccountSetup.checked(JSON.stringify({ ok: false, side: "smtp", kind: "connect" }))
              } },
            { what: "a sending problem is a banner with its next step", until: () => flow.settled && flow.problemBanner.visible,
              then: () => {
                  check(flow.problemBanner.text.startsWith("Reading mail works, but sending does not"), "the F10 words")
                  check(flow.problemBanner.action === "Edit sending settings", "the F10 action")
                  check(flow.primaryButton.text === "Try again", "Try again")
                  AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "certificate", reason: "expired" }))
              } },
            { what: "a certificate problem names its reason", until: () => flow.settled && flow.problemBanner.text.includes("has expired"),
              then: () => {
                  check(flow.problemBanner.icon === "shield-off", "the shield icon")
                  AccountSetup.checked(JSON.stringify({ ok: true, can_move: false, has_archive: true,
                      settings: flow.settings() }))
              } },
            { what: "a passed test with a limit shows the notice", until: () => flow.settled && flow.step === "limits",
              then: () => {
                  check(flow.sceneTitle.text === "Almost ready", "ImapLimits, got " + flow.sceneTitle.text)
                  check(flow.statusCard.title === "Connected to fastmail.com", "Connected to the domain")
                  check(flow.primaryButton.text === "Continue", "Continue")
                  click(flow.primaryButton)
              } },
            // Fastmail has a CalDAV calendar: setup looks for it before the save.
            { what: "the calendar check runs", until: () => flow.settled && flow.step === "limits" && flow.busy === "calendar",
              then: () => AccountSetup.calendarFound(JSON.stringify({ ok: false, kind: "not_found" })) },
            { what: "Skip saves the account without a calendar", until: () => flow.settled && flow.step === "calendar" && flow.backButton.text === "Skip the calendar",
              then: () => click(flow.backButton) },
            { what: "the demo refuses to save, and says so", until: () => flow.settled && flow.problemKind === "failed" && flow.busy === "",
              then: () => {
                  check(flow.step === "limits" && flow.problemBanner.visible, "the save failure is shown where the calendar check ran")
                  key(Qt.Key_Escape)
              } },
            { what: "Esc goes back", until: () => flow.settled && flow.step === "address" && flow.view === "password",
              then: () => key(Qt.Key_Escape) },
            { what: "Esc again: the address", until: () => flow.settled && flow.view === "address",
              then: () => {
                  flow.addressField.input.forceActiveFocus()
                  flow.addressField.input.selectAll()
                  type(test.demoAddress)
                  click(flow.primaryButton)
              } },
            { what: "an added address says so", until: () => flow.settled && flow.problemKind === "duplicate",
              then: () => {
                  check(flow.problemBanner.text === test.demoAddress + " is already in Hyperbox.", "the F13 words")
                  check(flow.primaryButton.text === "Open it", "Open it")
                  click(flow.primaryButton)
              } },
            { what: "Open it closes the flow", until: () => flow.settled && test.closedCount === 1,
              then: () => {
                  flow.addressField.input.forceActiveFocus()
                  flow.addressField.input.selectAll()
                  type("lina@outlook.com")
                  click(flow.primaryButton)
              } },
            { what: "an Outlook address signs in with Microsoft (SetupAddress microsoft)",
              until: () => flow.settled && flow.result === "microsoft",
              then: () => {
                  check(flow.found.profile === "microsoft", "the Microsoft profile, got " + flow.found.profile)
                  check(flow.sceneTitle.text === "Microsoft account found" && flow.foundCard.title === "From the known providers", "the card, got " + flow.foundCard.title)
                  check(flow.primaryButton.text === "Continue with Microsoft", "Continue with Microsoft")
                  check(!flow.editButton.visible, "no servers to edit")
                  key(Qt.Key_Escape)
              } },
            { what: "Esc: the address once more", until: () => flow.settled && flow.view === "address",
              then: () => {
                  flow.addressField.input.forceActiveFocus()
                  flow.addressField.input.selectAll()
                  type("lina@north.example")
                  key(Qt.Key_Return)
              } },
            { what: "no profile: No settings found (the demo does not look on the network)",
              until: () => flow.settled && flow.result === "notFound",
              then: () => click(flow.primaryButton) },
            { what: "Type settings: the suggested servers", until: () => flow.settled && flow.step === "manual",
              then: () => {
                  const s = flow.settings()
                  check(flow.imapHostField.text === "imap.north.example" && s.imap.port === 993 && s.imap.security === "tls",
                        "the manual form suggests an IMAP host and TLS port")
                  check(s.smtp.host === "smtp.north.example" && s.smtp.port === 465 && s.smtp.security === "tls",
                        "the manual form suggests an SMTP host and TLS port")
                  check(flow.sceneBody.text === "Hyperbox found no settings for north.example. Your provider’s help pages list them.", "the suggestions are not found settings, got " + flow.sceneBody.text)
                  check(flow.passwordField.label === "Password", "a plain password")
                  click(flow.backButton)
              } },
            { what: "Back from the form goes to what was found", until: () => flow.settled && flow.step === "address" && flow.view === "found",
              then: () => click(flow.backButton) },
            { what: "then to the address", until: () => flow.settled && flow.view === "address",
              then: () => click(flow.backButton) },
            { what: "Welcome again", until: () => flow.settled && flow.step === "welcome",
              then: () => click(flow.googleButton) },
            { what: "the Gmail page: the Google sign-in first", until: () => flow.settled && flow.step === "gmail" && flow.primaryButton.activeFocus,
              then: () => click(flow.primaryButton) },
            { what: "Google sign-in: the demo refuses before a browser opens",
              until: () => flow.settled && flow.step === "google" && flow.googleError !== null,
              then: () => {
                  check(flow.googleUrl === "", "no sign-in page")
                  check(flow.googleError.state === "failed", "failed, got " + flow.googleError.state)
                  check(flow.googleBannerItem.visible && flow.googleBannerItem.text === "Hyperbox could not finish the sign-in. Try again.",
                        "the failed words, got " + flow.googleBannerItem.text)
                  check(!flow.appPasswordButton, "no app password offer for a failure")
                  check(flow.primaryButton.visible && flow.primaryButton.text === "Try again", "Try again")
                  click(flow.detailsButton)
              } },
            { what: "Details shows the error behind it", until: () => flow.settled && flow.showDetails,
              then: () => {
                  check(flow.detailsButton.text === "Hide details", "Hide details")
                  check(flow.googleError.details.includes("demo"), "the error text, got " + flow.googleError.details)
                  // From here the test sends the sign-in signals (never `browser`: no browser opens).
                  MailService.googleSignIn(-1, "badClient", "Google does not accept the Hyperbox Google client.", "", "")
              } },
            { what: "a bad client file offers the app password, not a new try",
              until: () => flow.settled && flow.googleError && flow.googleError.state === "badClient",
              then: () => {
                  check(!flow.primaryButton.visible, "no Try again")
                  check(flow.backButton.text === "Cancel", "Cancel")
                  check(!flow.detailsButton.visible, "no details")
                  click(flow.appPasswordButton)
              } },
            { what: "Use an app password opens its page", until: () => flow.settled && flow.step === "gmailPassword",
              then: () => {
                  check(flow.addressField.visible && flow.passwordField.visible && flow.googleError === null, "the address and the app password, no error")
                  click(flow.backButton)
              } },
            { what: "Back: the Gmail page (no refusal)", until: () => flow.settled && flow.step === "gmail",
              then: () => click(flow.backButton) },
            { what: "Welcome once more", until: () => flow.settled && flow.step === "welcome",
              then: () => {
                  // A waiting sign-in that does not come back: the blocked notice (G2).
                  flow.blockedAfter = 100
                  flow.googleFrom = "welcome"
                  flow.step = "google"
              } },
            { what: "after the wait, the blocked notice", until: () => flow.settled && flow.googleBlocked && flow.blockedBanner.visible,
              then: () => {
                  check(flow.view === "waiting" && flow.blockedBanner.text.startsWith("If Google shows “Access blocked”"), "the words on the waiting page")
                  check(flow.sceneAppPasswordButton.visible && flow.cancelButton.visible, "Use an app password, Cancel")
                  check(flow.googleError === null, "still waiting")
                  MailService.googleSignIn(-1, "duplicate", "This account is already in Hyperbox.", "", "")
              } },
            { what: "an added Google account offers Open it", until: () => flow.settled && flow.googleError && flow.googleError.state === "duplicate",
              then: () => {
                  check(!flow.googleBlocked, "the notice goes")
                  check(flow.primaryButton.text === "Open it", "Open it")
                  click(flow.primaryButton)
              } },
            { what: "Open it closes the flow", until: () => flow.settled && test.closedCount === 2,
              then: () => {
                  MailService.googleSignIn(-1, "offline", "You are offline. Connect to the internet.", "", "")
              } },
            { what: "offline is a warning with Try again", until: () => flow.settled && flow.googleError && flow.googleError.state === "offline",
              then: () => {
                  check(flow.googleBannerItem.tone === "warning", "warning tone")
                  check(flow.primaryButton.text === "Try again", "Try again")
                  click(flow.backButton)
              } },
            { what: "Cancel after an error goes back, with no message", until: () => flow.settled && flow.step === "welcome",
              then: () => {
                  check(flow.googleError === null && flow.banner === null, "no message")
                  flow.step = "google"
              } },
            { what: "the waiting page", until: () => flow.settled && flow.view === "waiting" && flow.cancelButton.visible,
              then: () => click(flow.cancelButton) },
            { what: "Cancel waits for the sign-in to end", until: () => flow.settled && flow.busy === "cancelling",
              then: () => {
                  check(flow.step === "google" && !flow.cancelButton.enabled, "still waiting, Cancel is off")
                  flow.syncWaitMax = 0
                  // The save had started: the sign-in ends with `done`, not `cancelled`.
                  MailService.googleSignIn(-1, "done", "Gmail added", "", "")
              } },
            { what: "a sign-in that ends after Cancel still adds the account: the first sync", until: () => flow.settled && flow.view === "done" },
            { what: "then the inbox", until: () => flow.settled && test.addedName === "Gmail",
              then: () => check(flow.busy === "", "not busy") },
        ]
    }
}
