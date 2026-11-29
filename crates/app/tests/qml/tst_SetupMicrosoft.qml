import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. "Continue with Microsoft" (HB-225; artboards SetupChooser,
// SetupMicrosoft waiting and done, AccountProvider microsoft and signIn) on the real MailService
// in the demo service: no browser, no keyring, no network. Real clicks on "Continue with
// Microsoft", "Add account" and "Use another account" reach the Rust service, which answers that
// the demo cannot add accounts. The steps it would report after the browser (waiting, signedIn,
// done) are sent as MailService's signals, never `browser`, so no browser opens. Escape on "Add
// this account?" goes back to the chooser and starts no sign-in. The account
// page of a Microsoft account shows its Sign-in row; its "Sign in again" asks to sign in again.
// The fake token server flows (sign-in, Add account, sign in again) are the Rust tests in
// crates/app/src/service/microsoft/tests.rs.
Item {
    id: test
    readonly property bool busy: driver.busy
    property string addedName: ""
    property int signInAgainClicks: 0
    readonly property string address: "you@work.example.com"
    readonly property string signedIn: JSON.stringify({
        address: test.address, mail: "outlook.office365.com", sending: "smtp.office365.com"
    })

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function click(item) {
        check(item && item.visible && item.enabled, "clickable: " + (item ? item.text || item.label : "null"))
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function signal(state, json) {
        MailService.microsoftSignIn(-1, state, json)
    }

    TestEvent { id: events }

    AddAccount {
        id: flow
        anchors.fill: parent
        onAdded: name => test.addedName = name
    }

    // A Microsoft account's page, shown after the setup steps.
    Rectangle {
        id: settings
        anchors.fill: parent
        visible: false
        color: Theme.canvas
        AccountPage {
            id: accountPage
            anchors { left: parent.left; right: parent.right; top: parent.top; margins: 28 }
            account: ({ id: 7, tone: 3, name: "Work", address: test.address, provider: "microsoft",
                        providerName: "Microsoft 365", signIn: "microsoft", server: "", calendar: true })
            accounts: [account]
            onSignInAgain: test.signInAgainClicks += 1
        }
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the chooser shows", until: () => flow.step === "welcome" && flow.googleButton.activeFocus,
              then: () => {
                  Theme.motionScale = 0
                  click(flow.microsoftButton)
              } },
            { what: "Continue with Microsoft reaches the service, which refuses in the demo",
              until: () => flow.step === "microsoft" && flow.googleError !== null,
              then: () => {
                  check(flow.profile === "microsoft", "the Microsoft profile")
                  check(flow.googleUrl === "", "no sign-in page")
                  check(flow.googleError.state === "failed", "failed, got " + flow.googleError.state)
                  check(flow.googleError.details.includes("demo cannot add accounts"), "the service's answer, got " + flow.googleError.details)
                  check(!flow.appPasswordButton.visible, "no app password offer: Microsoft has none")
                  check(flow.primaryButton.visible && flow.primaryButton.text === "Try again", "Try again")
                  // The browser has opened (the test never opens one): waiting.
                  flow.googleError = null
                  signal("waiting", JSON.stringify({ text: "Waiting for Microsoft…", url: "", details: "" }))
              } },
            { what: "waiting for Microsoft (SetupMicrosoft waiting)", until: () => flow.openAgainButton.visible,
              then: () => {
                  check(flow.card.title === "Continue in your browser", "the title, got " + flow.card.title)
                  check(flow.card.body === "Microsoft’s sign-in page is open. Sign in there and you will come straight back here.",
                        "the body, got " + flow.card.body)
                  check(flow.openAgainButton.text === "Open the browser again", "Open the browser again")
                  check(!flow.primaryButton.visible, "no primary action while waiting")
                  check(flow.backButton.visible && flow.backButton.text === "Cancel", "Cancel")
                  signal("signedIn", test.signedIn)
              } },
            { what: "Add this account? (SetupMicrosoft done)", until: () => flow.step === "microsoftConfirm" && flow.primaryButton.activeFocus,
              then: () => {
                  check(flow.card.title === "Add this account?", "the title")
                  check(flow.card.body.includes("Microsoft signed you in as ") && flow.card.body.includes(test.address),
                        "the address, got " + flow.card.body)
                  check(flow.card.bodyFormat === Text.RichText, "the address is styled")
                  const steps = flow.microsoftSteps.steps
                  check(steps.length === 3 && steps[0].label === "Mail" && steps[0].meta === "outlook.office365.com"
                        && steps[1].label === "Sending" && steps[1].meta === "smtp.office365.com"
                        && steps[2].label === "Calendar" && steps[2].meta === "1 calendar"
                        && steps.every(s => s.state === "done"),
                        "mail and sending with their servers, and the calendar, got " + JSON.stringify(steps))
                  check(!flow.backButton.visible && flow.anotherAccountButton.visible, "Use another account, no Back")
                  check(flow.primaryButton.text === "Add account", "Add account, got " + flow.primaryButton.text)
                  click(flow.primaryButton)
              } },
            { what: "Add account reaches the service, which cannot save in the demo",
              until: () => flow.step === "microsoft" && flow.googleError !== null,
              then: () => {
                  check(flow.googleError.details.includes("demo cannot add accounts"), "the service's answer, got " + flow.googleError.details)
                  check(flow.busy === "", "not busy")
                  signal("signedIn", test.signedIn)
              } },
            { what: "Add this account? again", until: () => flow.step === "microsoftConfirm",
              then: () => click(flow.anotherAccountButton) },
            { what: "Use another account starts a new sign-in at the service",
              until: () => flow.step === "microsoft" && flow.googleError !== null,
              then: () => {
                  check(flow.microsoftSignedIn === null, "the old sign-in is gone")
                  check(flow.googleFrom === "welcome", "Cancel still goes back to the chooser")
                  // A name in the address is text, never markup.
                  signal("signedIn", JSON.stringify({ address: "<b>x</b>@example.com", mail: "outlook.office365.com", sending: "smtp-mail.outlook.com" }))
              } },
            { what: "markup in an address is escaped", until: () => flow.step === "microsoftConfirm",
              then: () => {
                  check(flow.card.body.includes("&lt;b&gt;x&lt;/b&gt;@example.com"), "escaped, got " + flow.card.body)
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "Escape on Add this account? goes back to the chooser", until: () => flow.step === "welcome",
              then: () => {
                  check(flow.microsoftSignedIn === null, "the sign-in is dropped")
                  check(flow.busy === "" && flow.googleError === null && flow.googleUrl === "",
                        "no new sign-in starts, busy " + flow.busy)
                  click(flow.microsoftButton)
              } },
            { what: "Continue with Microsoft again", until: () => flow.step === "microsoft" && flow.googleError !== null,
              then: () => signal("done", JSON.stringify({ text: "Microsoft 365 added.", url: "", details: "" })) },
            { what: "done adds the account", until: () => test.addedName === "Microsoft 365",
              then: () => {
                  flow.visible = false
                  settings.visible = true
              } },
            { what: "the account page has a Microsoft Sign-in row", until: () => accountPage.signInButton.visible,
              then: () => {
                  check(accountPage.signInButton.text === "Sign in again", "Sign in again")
                  check(accountPage.signInButton.variant === "secondary", "a quiet button while signed in")
                  check(accountPage.providerName === "Microsoft 365", "Microsoft 365")
                  click(accountPage.signInButton)
              } },
            { what: "Sign in again asks to sign in again", until: () => test.signInAgainClicks === 1,
              then: () => {
                  accountPage.signInExpired = true
                  accountPage.signingIn = true
              } },
            { what: "an ended sign-in makes Sign in again the main action", until: () => accountPage.signInButton.variant === "primary",
              then: () => {
                  check(accountPage.signInButton.loading, "Signing in… while it runs")
                  check(accountPage.microsoftSignInRow.description === "Microsoft ended the sign-in. Mail, sending and calendar are paused until you sign in again.",
                        "one sign-in pauses the calendar too, got " + accountPage.microsoftSignInRow.description)
                  accountPage.account = Object.assign({}, accountPage.account, { calendar: false })
              } },
            { what: "an account added before the Graph calendar pauses mail and sending",
              until: () => accountPage.microsoftSignInRow.description.startsWith("Microsoft ended the sign-in. Mail and sending") },
        ]
    }
}
