import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Enter through Settings in a populated demo. Both discovery and Google sign-in stay offline.
Item {
    id: test
    readonly property bool busy: driver.busy
    property int existingAccounts
    readonly property string address: "onboarding@fastmail.com"
    readonly property var shell: main.contentItem.children[0].children.find(c => c.item?.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item?.removeDialog)?.item ?? null
    readonly property var pages: settings?.pages ?? null
    readonly property var flow: pages?.children.find(c => c.item?.otherButton)?.item ?? null

    Main { id: main }
    TestEvent { id: events }

    function check(ok, message) {
        if (!ok) console.error("FAIL: " + message)
    }
    function button(parent, name) {
        for (const item of parent.children) {
            if (!item.visible) continue
            if (item.clicked !== undefined && (item.text === name || item.Accessible.name === name)) return item
            const match = button(item, name)
            if (match) return match
        }
        return null
    }
    function click(item) {
        if (!item?.visible || !item.enabled) {
            check(false, "expected a visible enabled button")
            return
        }
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function accountCount() { return JSON.parse(MailService.accountsJson).length }

    StepDriver {
        id: driver
        windows: [main]
        interval: 35
        timeout: 3000
        steps: [
            { what: "the demo inbox has existing accounts", until: () => main.visible && shell && accountCount() > 1,
              then: () => {
                  test.existingAccounts = accountCount()
                  Theme.motionScale = 0
                  click(button(main.contentItem, "Settings"))
              } },
            { what: "Settings opens", until: () => settings?.visible,
              then: () => click(button(settings.nav, "Accounts")) },
            { what: "Accounts opens", until: () => pages.accountList.visible,
              then: () => click(button(pages, "Add account")) },
            { what: "adding another account offers the chooser", until: () => flow?.settled && flow.step === "welcome",
              then: () => {
                  check(flow.googleButton.text === "Continue with Google" && flow.googleButton.visible, "Google is offered")
                  check(flow.microsoftButton.text === "Continue with Microsoft" && flow.microsoftButton.visible, "Microsoft is offered")
                  check(flow.otherButton.text === "Other provider" && flow.otherButton.visible, "Other provider is offered")
                  click(flow.googleButton)
              } },
            { what: "the Gmail page: the Google sign-in first", until: () => flow.settled && flow.step === "gmail" && flow.primaryButton.activeFocus,
              then: () => click(flow.primaryButton) },
            { what: "the Google sign-in reaches the demo service", until: () => flow.settled && flow.step === "google" && flow.googleError,
              then: () => {
                  check(flow.googleError.state === "failed" && flow.googleError.details.includes("demo cannot add accounts"),
                        "the demo refused sign-in before opening a browser")
                  click(flow.backButton)
              } },
            { what: "cancelling Google returns to the Gmail page", until: () => flow.settled && flow.step === "gmail",
              then: () => click(flow.backButton) },
            { what: "cancelling Google returns to the provider choices", until: () => flow.settled && flow.step === "welcome",
              then: () => click(flow.otherButton) },
            { what: "Other provider asks for an address", until: () => flow.settled && flow.step === "address" && flow.addressField.input.activeFocus,
              then: () => {
                  for (const c of test.address) events.keyClickChar(c, Qt.NoModifier, -1)
                  click(flow.primaryButton)
              } },
            { what: "Fastmail discovery completes", until: () => flow.result === "provider",
              then: () => {
                  const s = flow.settings()
                  check(s.imap.host === "imap.fastmail.com" && s.imap.port === 993 && s.imap.security === "tls", "Fastmail IMAP")
                  check(s.smtp.host === "smtp.fastmail.com" && s.smtp.port === 465 && s.smtp.security === "tls", "Fastmail SMTP")
                  check(s.user === test.address, "Fastmail uses the full address")
                  // Another address: supply the discovery callback for a provider whose
                  // STARTTLS ports differ from the defaults.
                  flow.addressField.input.text = "someone@example.test"
                  AccountSetup.found(JSON.stringify({ source: "autoconfig", address: flow.address, name: "Example", settings: {
                      imap: { host: "in.example.test", security: "starttls", port: 1143 },
                      smtp: { host: "out.example.test", security: "starttls", port: 1587 },
                      user: "someone", sent_copy: true
                  }}))
              } },
            { what: "discovery populated both servers", until: () => flow.result === "settings",
              then: () => {
                  const s = flow.settings()
                  check(s.imap.security === "starttls" && s.imap.port === 1143, "kept the discovered IMAP port")
                  check(s.smtp.security === "starttls" && s.smtp.port === 1587, "kept the discovered SMTP port")
                  check(s.user === "someone", "kept the discovered login")
                  click(flow.backButton)
              } },
            { what: "Back forgets what was found: the address again", until: () => flow.settled && flow.view === "address" && flow.found === null,
              then: () => click(flow.backButton) },
            { what: "Back from address returns to the chooser", until: () => flow.settled && flow.step === "welcome",
              then: () => click(flow.cancelButton) },
            { what: "Cancel returns to the same Accounts page", until: () => !pages.adding && pages.accountList.visible,
              then: () => check(accountCount() === test.existingAccounts, "the demo accounts are intact") }
        ]
    }
}
