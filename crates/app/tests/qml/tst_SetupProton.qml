import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Proton Mail native sign-in on the real AccountSetup in the demo. The demo never goes on the
// network, so the test sends AccountSetup's answers (`found`, `protonChecked`) and clicks the
// real buttons. The password, two-factor code and mailbox password go to `protonSignIn`.
Item {
    id: test
    readonly property bool busy: driver.busy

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

    AddAccount {
        id: flow
        anchors.fill: parent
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
            { what: "a Proton address", until: () => flow.settled && flow.step === "address" && flow.addressField.input.activeFocus,
              then: () => {
                  type("lina@pm.me")
                  click(flow.primaryButton)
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
                  check(flow.sceneBody.text === "lina@pm.me", "the address, got " + flow.sceneBody.text)
                  check(flow.protonHelp.visible && flow.protonHelp.steps.length === 3, "the direct sign-in how-to")
                  check(!flow.bridgeHelp.visible, "no Bridge how-to")
                  check(flow.protonTotpField.visible && flow.protonMailboxField.visible, "the two-factor and mailbox fields")
                  check(flow.primaryButton.text === "Sign in" && !flow.primaryButton.enabled, "Sign in waits for the password")
                  check(flow.sceneItem.width === 120, "a tall step: the compact scene, got " + flow.sceneItem.width)
                  type("proton-password")
                  click(flow.primaryButton)
              } },
            { what: "the sign-in runs", until: () => flow.busy === "proton",
              then: () => {
                  check(flow.primaryButton.loading, "the button shows Connecting…")
                  // Human verification is an error with the server's words.
                  AccountSetup.protonChecked(JSON.stringify({ ok: false, kind: "proton",
                      text: "Proton asked for human verification in a browser. Complete it and sign in again." }))
              } },
            { what: "a refused sign-in shows the banner", until: () => flow.settled && flow.busy === "" && flow.problemBanner.visible,
              then: () => {
                  check(flow.banner.text === "Proton asked for human verification in a browser. Complete it and sign in again.",
                        "the banner, got " + flow.banner.text)
                  click(flow.primaryButton)
              } },
            { what: "the sign-in runs again", until: () => flow.busy === "proton",
              then: () => AccountSetup.protonChecked(JSON.stringify({ ok: true,
                  primaryEmail: "lina@pm.me", addresses: ["lina@pm.me", "lina@pm.ch"] })) },
            // The demo refuses every save, so the step shows why.
            { what: "signed in, saved as native Proton", until: () => flow.settled && flow.problemKind === "failed",
              then: () => {
                  check(flow.protonPrimary === "lina@pm.me", "the primary address, got " + flow.protonPrimary)
                  check(flow.checkStep === "proton", "the Proton step")
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "Back leaves Proton sign-in", until: () => flow.settled && flow.step === "address" && flow.view === "found",
              then: () => {
                  check(flow.protonNativePending === false, "no pending secret after Back")
              } },
        ]
    }
}
