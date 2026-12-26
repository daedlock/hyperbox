import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Native Proton sign-in again from the account page: the expired row, its password, two-factor
// and mailbox fields, the verification modal, and the error and success answers.
Item {
    id: test
    width: 1000
    height: 760
    property bool expired: true
    property string signedInName: ""
    readonly property var account: ({
        id: 7, tone: 1, name: "Me", address: "lina@example.com", provider: "proton",
        protonNative: true, signIn: "password", providerName: "Proton Mail",
        mailHost: "Proton API", sendHost: "Proton API", calendar: true, help: {}
    })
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

    TestEvent { id: events }

    AccountPage {
        id: page
        anchors.fill: parent
        account: test.account
        accounts: [test.account]
        signInExpired: test.expired
        onProtonSignedIn: name => test.signedInName = name
    }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the expired Proton row offers Sign in again", until: () => page.signInButton
                    && page.signInButton.visible && page.signInButton.text === "Sign in again",
              then: () => {
                  check(page.protonSignInRow.visible, "the Proton row")
                  check(page.protonSignInRow.status === "danger", "the expired status, got " + page.protonSignInRow.status)
                  click(page.signInButton)
              } },
            { what: "the sign-in form opens", until: () => page.protonFormOpen && page.protonPasswordField.input.activeFocus,
              then: () => {
                  check(page.protonForm.visible, "the modal")
                  check(!page.protonSubmitButton.enabled, "Sign in waits for the password")
                  type("proton-password")
                  page.protonTotpField.input.forceActiveFocus()
                  type("123456")
                  page.protonMailboxField.input.forceActiveFocus()
                  type("mailbox-password")
                  check(page.protonTotp === "123456" && page.protonMailbox === "mailbox-password",
                        "the fields, got " + page.protonTotp + " / " + page.protonMailbox)
                  click(page.protonSubmitButton)
              } },
            { what: "the form waits for the answer", until: () => page.protonSigningIn,
              then: () => {
                  check(page.protonSubmitButton.loading, "the button loading")
                  AccountSetup.protonReconnected(99, JSON.stringify({ ok: true, name: "Other" }))
                  check(page.protonSigningIn && page.protonFormOpen, "another account's answer is ignored")
                  AccountSetup.protonReconnected(7, JSON.stringify({ ok: false, kind: "auth",
                      text: "Proton did not accept the password." }))
              } },
            { what: "a refused sign-in shows the problem", until: () => !page.protonSigningIn && page.protonProblem !== "",
              then: () => {
                  check(page.protonProblem === "Proton did not accept the password.", "the problem, got " + page.protonProblem)
                  check(page.protonFormOpen, "the form stays open")
                  click(page.protonSubmitButton)
              } },
            { what: "the verification page opens", until: () => page.protonSigningIn,
              then: () => AccountSetup.protonVerification(JSON.stringify({
                  url: test.verificationPage, methods: ["captcha"]
              })) },
            { what: "the verification modal shows", until: () => page.protonVerification !== null
                    && page.protonVerification.titleLabel.text === "Verify it's you",
              then: () => {
                  check(page.protonVerification.webView.url.toString() === test.verificationPage,
                        "the verification page URL")
                  click(page.protonVerification.cancelButton)
              } },
            { what: "Cancel leaves the Proton form", until: () => !page.protonFormOpen && !page.protonSigningIn,
              then: () => {
                  check(page.protonChallenge === "" && page.protonVerification === null, "the verification modal goes")
                  click(page.signInButton)
              } },
            { what: "the form opens again", until: () => page.protonFormOpen && page.protonPasswordField.input.activeFocus,
              then: () => {
                  type("proton-password")
                  click(page.protonSubmitButton)
              } },
            { what: "a successful sign-in closes the form", until: () => page.protonSigningIn,
              then: () => {
                  AccountSetup.protonReconnected(7, JSON.stringify({ ok: true, id: 7, name: "Me" }))
                  check(!page.protonFormOpen && test.signedInName === "Me",
                        "after reconnect: form=" + page.protonFormOpen + " signing=" + page.protonSigningIn
                        + " name=" + test.signedInName + " problem=" + page.protonProblem)
              } },
            { what: "the account is signed in again", until: () => !page.protonFormOpen && test.signedInName === "Me",
              then: () => check(!page.protonSigningIn && page.protonProblem === "", "the form closed cleanly") },
        ]
    }
}
