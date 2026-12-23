import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Proton Mail native sign-in on the real AccountSetup in the demo. The demo never goes on the
// network, so the test sends AccountSetup's answers (`found`, `protonVerification`,
// `protonChecked`) and clicks the real buttons. The human-verification web view loads a local
// page that posts the same message Proton's page does. The password, two-factor code and
// mailbox password go to `protonSignIn`.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property string verificationPage: String(Qt.resolvedUrl("../fixtures/proton-verification.html"))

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
    // The demo finds Proton by its own domains, so the test sends the profile answer for the
    // example.com address.
    function protonFound(address) {
        return JSON.stringify({
            address: address, duplicate: false, known: "proton", name: "Proton Mail",
            source: "preset", from: "profile", verified: true, profile: "proton",
            calendar: false, calendar_host: null, fallback_user: null,
            help: { app_password: null, settings: null, plans: null },
            settings: {
                imap: { host: "127.0.0.1", port: 1143, security: "starttls" },
                smtp: { host: "127.0.0.1", port: 1025, security: "starttls" },
                user: address, sent_copy: false
            }
        })
    }

    TestEvent { id: events }

    AddAccount {
        id: flow
        anchors.fill: parent
    }

    StepDriver {
        id: driver
        timeout: 10000
        steps: [
            { what: "the chooser shows", until: () => flow.settled && flow.step === "welcome",
              then: () => {
                  Theme.motionScale = 0
                  click(flow.otherButton)
              } },
            { what: "a Proton address", until: () => flow.settled && flow.step === "address" && flow.addressField.input.activeFocus,
              then: () => {
                  type("lina@example.com")
                  AccountSetup.found(test.protonFound("lina@example.com"))
              } },
            { what: "a Proton address: found with no question (SetupAddress proton)",
              until: () => flow.settled && flow.result === "proton" && flow.found.from === "profile",
              then: () => {
                  check(flow.sceneTitle.text === "Proton account found" && flow.foundCard.tone === "success"
                        && flow.foundCard.title === "From the known providers", "the found card")
                  check(flow.primaryButton.text === "Sign in", "Sign in, got " + flow.primaryButton.text)
                  click(flow.primaryButton)
              } },
            { what: "the native sign-in form", until: () => flow.settled && flow.step === "proton" && flow.bridge === "native"
                    && flow.bridgePasswordField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Sign in to Proton Mail", "the title, got " + flow.sceneTitle.text)
                  check(flow.sceneBody.text === "lina@example.com", "the address, got " + flow.sceneBody.text)
                  check(flow.protonHelp.visible && flow.protonHelp.steps.length === 3, "the direct sign-in how-to")
                  check(!flow.bridgeHelp.visible, "no Bridge how-to")
                  check(flow.protonTotpField.visible && flow.protonMailboxField.visible, "the two-factor and mailbox fields")
                  check(flow.primaryButton.text === "Sign in" && !flow.primaryButton.enabled, "Sign in waits for the password")
                  check(flow.sceneItem.width === 120, "a tall step: the compact scene, got " + flow.sceneItem.width)
                  type("proton-password")
                  flow.protonTotpField.input.forceActiveFocus()
                  type("123456")
                  flow.protonMailboxField.input.forceActiveFocus()
                  type("mailbox-password")
                  check(flow.protonTotp === "123456" && flow.protonMailbox === "mailbox-password",
                        "the two-factor and mailbox values, got " + flow.protonTotp + " / " + flow.protonMailbox)
                  click(flow.primaryButton)
              } },
            { what: "the sign-in waits for Proton's verification page", until: () => flow.busy === "proton",
              then: () => {
                  check(flow.protonLastSignIn && flow.protonLastSignIn.address === "lina@example.com"
                        && flow.protonLastSignIn.totp === "123456"
                        && flow.protonLastSignIn.mailboxPassword === "mailbox-password",
                        "the sign-in request, got " + JSON.stringify(flow.protonLastSignIn))
                  check(flow.primaryButton.loading, "the button shows Connecting…")
                  AccountSetup.protonVerification(JSON.stringify({
                      url: test.verificationPage,
                      methods: ["captcha"]
                  }))
              } },
            { what: "the verification page posts its token back",
              until: () => flow.protonLastVerification !== null && flow.protonChallenge === null,
              then: () => {
                  check(flow.protonLastVerification.token === "captured-captcha-token",
                        "the token, got " + JSON.stringify(flow.protonLastVerification))
                  check(flow.protonLastVerification.kind === "captcha",
                        "the method, got " + flow.protonLastVerification.kind)
                  check(flow.busy === "proton", "the sign-in resumes")
                  AccountSetup.protonVerification(JSON.stringify({
                      url: test.verificationPage,
                      methods: ["captcha"]
                  }))
              } },
            { what: "Cancel closes the verification and stops the sign-in",
              until: () => flow.protonVerification !== null && flow.protonVerification.titleLabel.text === "Verify it's you",
              then: () => {
                  check(flow.protonVerification.webView.url.toString() === test.verificationPage,
                        "the page URL, got " + flow.protonVerification.webView.url)
                  click(flow.protonVerification.cancelButton)
              } },
            { what: "the sign-in form is back", until: () => flow.settled && flow.protonChallenge === null
                    && flow.protonVerification === null && flow.busy === "" && flow.problem === null,
              then: () => {
                  check(flow.step === "proton" && flow.bridge === "native", "still on the Proton form")
                  click(flow.primaryButton)
              } },
            { what: "the sign-in runs again", until: () => flow.busy === "proton",
              then: () => AccountSetup.protonChecked(JSON.stringify({ ok: false, kind: "auth",
                  text: "Proton did not accept the password." })) },
            { what: "a refused sign-in shows the banner", until: () => flow.settled && flow.busy === "" && flow.problemBanner.visible,
              then: () => {
                  check(flow.banner.text === "Proton did not accept the password.",
                        "the banner, got " + flow.banner.text)
                  click(flow.primaryButton)
              } },
            { what: "the sign-in succeeds", until: () => flow.busy === "proton",
              then: () => AccountSetup.protonChecked(JSON.stringify({ ok: true,
                  primaryEmail: "lina@example.com", addresses: ["lina@example.com", "lina.alias@example.com"] })) },
            // The demo refuses every save, so the step shows why.
            { what: "signed in, saved as native Proton", until: () => flow.settled && flow.problemKind === "failed",
              then: () => {
                  check(flow.protonPrimary === "lina@example.com", "the primary address, got " + flow.protonPrimary)
                  check(flow.checkStep === "proton", "the Proton step")
                  const save = flow.protonLastSave
                  check(save && save.request.protonNative === true && save.request.address === "lina@example.com"
                        && save.request.profile === "proton" && save.request.certificate === null
                        && save.password === "",
                        "the native save request, got " + JSON.stringify(save))
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "Back leaves Proton sign-in", until: () => flow.settled && flow.step === "address" && flow.view === "found",
              then: () => {
                  check(flow.protonNativePending === false, "no pending secret after Back")
                  click(flow.primaryButton)
              } },
            { what: "Proton sign-in opens again", until: () => flow.settled && flow.step === "proton" && flow.bridge === "native",
              then: () => {
                  const link = flow.quietLinks.link("bridge")
                  check(link && link.visible, "the Bridge alternative link")
                  click(link)
              } },
            { what: "Bridge setup is reachable", until: () => flow.settled && flow.step === "proton" && flow.bridge === "looking",
              then: () => {
                  check(flow.bridgeHelp.visible && !flow.protonHelp.visible, "the Bridge how-to")
                  check(!flow.protonTotpField.visible && !flow.protonMailboxField.visible, "no native-only fields")
                  check(flow.sceneTitle.text === "Add Proton Mail", "the Bridge title, got " + flow.sceneTitle.text)
                  AccountSetup.bridgeFound(JSON.stringify({ ok: true,
                      fingerprint: "B42E917C0A5FD3681EC24B9077AF13E56D08F13A9C52BE0427D96A81F03CE722",
                      valid_from: "2026-11-01T09:00:00Z" }))
              } },
            { what: "Bridge asks for its password", until: () => flow.settled && flow.bridge === "password" && flow.bridgePasswordField.visible,
              then: () => {
                  check(flow.bridgePasswordField.label === "Bridge password", "the Bridge password field, got " + flow.bridgePasswordField.label)
                  check(flow.primaryButton.text === "Connect", "Connect, got " + flow.primaryButton.text)
                  click(flow.quietLinks.link("native"))
              } },
            { what: "direct sign-in is back", until: () => flow.settled && flow.bridge === "native" && flow.protonHelp.visible,
              then: () => {
                  check(flow.protonTotpField.visible && flow.protonMailboxField.visible, "the native fields")
                  check(flow.sceneTitle.text === "Sign in to Proton Mail", "the native title, got " + flow.sceneTitle.text)
              } },
        ]
    }
}
