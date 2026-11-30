import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Proton Mail Bridge setup (artboard MailOnboard proton, with
// the states of SetupProton: looking, notRunning, password, trust, trustDetails) on the real AccountSetup in
// the demo. The demo never connects to Bridge, so the test sends AccountSetup's answers
// (`found` for a custom domain, `bridgeFound`, `checked`) and clicks the real buttons. A custom
// domain found by its MX records asks for a yes to Bridge on this computer (re-review L6), and
// nothing reads Bridge before the yes (review UI 1, finding 3); a known
// Proton address does not. The password is checked only after the trust, and the check and the
// saved account carry exactly the certificate the person saw.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property string fingerprint: "b42e917c0a5fd3681ec24b9077af13e56d08f13a9c52be0427d96a81f03ce722"
    property real asked: 0
    readonly property string reinstalled: "1ac7309ef4620bd855e17a2c943fb608e9417dc312a658fb0e932d74c861bf35"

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
    function bridgeFound(fingerprint) {
        AccountSetup.bridgeFound(JSON.stringify(fingerprint ? { ok: true, fingerprint: fingerprint, valid_from: "2026-11-18" } : { ok: false }))
    }
    function settings() {
        return { imap: flow.settings().imap, smtp: flow.settings().smtp, user: "lina@pm.me", sent_copy: false }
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
            { what: "a custom domain", until: () => flow.settled && flow.step === "address" && flow.addressField.input.activeFocus,
              then: () => {
                  type("lina@north.example")
                  click(flow.primaryButton)
              } },
            { what: "the demo finds nothing for it", until: () => flow.settled && flow.result === "notFound",
              then: () => {
                  // findBridge sets "looking": a value it never sets shows that nothing read Bridge.
                  flow.bridge = "unasked"
                  // The real lookup: north.example's MX records name Proton's mail servers.
                  AccountSetup.found(JSON.stringify({ duplicate: false, known: "proton", name: "Proton Mail", profile: "proton",
                      calendar: false, calendar_host: null, help: flow.found.help, address: "lina@north.example", source: "preset", from: "mx",
                      settings: { imap: { host: "127.0.0.1", port: 1143, security: "starttls" }, smtp: { host: "127.0.0.1", port: 1025, security: "starttls" },
                                  user: "lina@north.example", sent_copy: false },
                      fallback_user: null, verified: true }))
              } },
            { what: "MX: a yes to Bridge on this computer first", until: () => flow.settled && flow.result === "proton",
              then: () => {
                  check(flow.sceneTitle.text === "Proton account found", "the title, got " + flow.sceneTitle.text)
                  check(flow.foundCard.tone === "warning" && flow.foundCard.title === "From the mail server records of north.example",
                        "a warning that names the records, got " + flow.foundCard.tone + " " + flow.foundCard.title)
                  check(flow.foundCard.facts.length === 1 && flow.foundCard.facts[0].value === "Proton Mail Bridge on this computer", "the fact")
                  check(flow.primaryButton.text === "Use Bridge on this computer", "the yes, got " + flow.primaryButton.text)
                  test.asked = Date.now()
              } },
            { what: "MX: nothing reads Bridge before the yes", until: () => flow.settled && Date.now() - test.asked > 300,
              then: () => {
                  check(flow.step === "address" && flow.bridge === "unasked", "no Bridge read before the yes, got " + flow.step + " " + flow.bridge)
                  click(flow.primaryButton)
              } },
            { what: "MX: the yes reads Bridge", until: () => flow.settled && flow.step === "proton" && flow.bridge === "looking",
              then: () => click(flow.backButton) },
            { what: "MX: Back to what was found", until: () => flow.settled && flow.step === "address" && flow.view === "found",
              then: () => click(flow.backButton) },
            { what: "MX: Back to the address", until: () => flow.settled && flow.view === "address" && flow.addressField.visible,
              then: () => {
                  flow.addressField.input.forceActiveFocus()
                  flow.addressField.input.selectAll()
                  type("lina@pm.me")
                  click(flow.primaryButton)
              } },
            { what: "a Proton address: found with no question (SetupAddress proton)", until: () => flow.settled && flow.result === "proton" && flow.found.from === "profile",
              then: () => {
                  check(flow.sceneTitle.text === "Proton account found" && flow.foundCard.tone === "success"
                        && flow.foundCard.title === "From the known providers", "the found card")
                  check(flow.primaryButton.text === "Set up Bridge", "Set up Bridge, got " + flow.primaryButton.text)
                  click(flow.primaryButton)
              } },
            { what: "looking for Bridge", until: () => flow.settled && flow.step === "proton" && flow.bridge === "looking" && flow.bridgeHelp.visible,
              then: () => {
                  check(flow.sceneTitle.text === "Add Proton Mail", "the title, got " + flow.sceneTitle.text)
                  check(flow.bridgeHelp.title === "Set up Bridge first" && flow.bridgeHelp.headAction === "Get Bridge" && flow.bridgeHelp.steps.length === 3, "the how-to")
                  check(flow.bridgeSteps.visible && flow.bridgeSteps.steps[0].state === "run", "the look runs")
                  check(flow.primaryButton.loading && flow.backButton.visible && flow.backButton.activeFocus, "Looking… and Back, with focus on Back")
                  check(flow.sceneItem.width === 120, "a tall step: the compact scene, got " + flow.sceneItem.width)
                  bridgeFound(null)
              } },
            { what: "Bridge is not running", until: () => flow.settled && flow.bridge === "notRunning" && flow.primaryButton.activeFocus,
              then: () => {
                  check(flow.bridgeSteps.visible && flow.bridgeSteps.steps[0].state === "warn"
                        && flow.bridgeSteps.steps[0].label === "Bridge is not running on this computer", "the warning step")
                  check(flow.primaryButton.text === "Try again", "Try again, got " + flow.primaryButton.text)
                  click(flow.primaryButton)
              } },
            { what: "Try again looks again", until: () => flow.settled && flow.bridge === "looking",
              then: () => bridgeFound(test.fingerprint) },
            { what: "Bridge found: the Bridge password", until: () => flow.settled && flow.bridge === "password" && flow.bridgePasswordField.input.activeFocus,
              then: () => {
                  check(flow.sceneBody.text === "Proton encrypts your mail, so mail apps read it through Proton Mail Bridge, an app from Proton on this computer.",
                        "the body, got " + flow.sceneBody.text)
                  check(flow.bridgeHelp.visible && !flow.bridgeSteps.visible, "the how-to, no check")
                  check(flow.primaryButton.text === "Connect" && !flow.primaryButton.enabled, "Connect waits for the password")
                  type("bridge-password")
                  click(flow.primaryButton)
              } },
            { what: "the trust comes before any check", until: () => flow.settled && flow.bridge === "trust" && flow.primaryButton.activeFocus,
              then: () => {
                  check(flow.busy === "", "nothing is checked yet: the password has not gone out")
                  check(flow.sceneTitle.text === "Trust the Bridge certificate", "the title, got " + flow.sceneTitle.text)
                  check(flow.primaryButton.text === "Trust and connect", "the primary, got " + flow.primaryButton.text)
                  const facts = flow.bridgeCard.facts
                  check(facts.length === 2 && facts[0].value === "127.0.0.1" && facts[1].label === "Valid from"
                        && facts[1].value === "18 Nov 2026", "the facts, got " + JSON.stringify(facts))
                  check(!flow.bridgeCard.detailsOpen, "the fingerprint is under Details")
                  click(flow.bridgeCard.detailsButton)
              } },
            { what: "Details shows the fingerprint", until: () => flow.settled && flow.bridgeCard.detailsOpen,
              then: () => {
                  check(flow.bridgeCard.details[0].label === "SHA-256" && flow.bridgeCard.details[0].mono
                        && flow.bridgeCard.details[0].value === "B4:2E:91:7C:0A:5F:D3:68\n1E:C2:4B:90:77:AF:13:E5\n6D:08:F1:3A:9C:52:BE:04\n27:D9:6A:81:F0:3C:E7:22",
                        "the fingerprint, got " + JSON.stringify(flow.bridgeCard.details))
                  click(flow.primaryButton)
              } },
            { what: "Trust and connect checks with that certificate only", until: () => flow.settled && flow.busy === "imap",
              then: () => {
                  const request = flow.checkRequest()
                  check(request.certificate && request.certificate.fingerprint === test.fingerprint, "the trusted certificate, got " + JSON.stringify(request.certificate))
                  check(request.settings.imap.host === "127.0.0.1" && request.settings.smtp.port === 1025 && request.settings.user === "lina@pm.me",
                        "Bridge's servers, got " + JSON.stringify(request.settings))
                  // Bridge was reinstalled since: the check refuses its certificate before the sign-in.
                  AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "certificate", reason: "changed" }))
              } },
            { what: "a changed certificate is read again, never trusted by itself", until: () => flow.settled && flow.bridge === "looking" && flow.bridgeCertificate === null,
              then: () => bridgeFound(test.reinstalled) },
            { what: "the new certificate: the person trusts it again", until: () => flow.settled && flow.bridge === "password",
              then: () => {
                  check(flow.password === "bridge-password", "the password stays")
                  click(flow.primaryButton)
              } },
            { what: "the new fingerprint shows", until: () => flow.settled && flow.bridge === "trust",
              then: () => {
                  check(flow.bridgeDetails[0].value.startsWith("1A:C7:30:9E"), "the reinstalled fingerprint, got " + flow.bridgeDetails[0].value)
                  click(flow.primaryButton)
              } },
            { what: "connecting with the new one", until: () => flow.settled && flow.busy === "imap" && flow.checkRequest().certificate.fingerprint === test.reinstalled,
              then: () => AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "password" })) },
            { what: "a wrong Bridge password: the field says so", until: () => flow.settled && flow.bridge === "password" && flow.bridgePasswordField.input.activeFocus,
              then: () => {
                  check(flow.bridgePasswordField.error === "Bridge did not accept this password. In Bridge, open Mailbox details and copy it again.",
                        "the error, got " + flow.bridgePasswordField.error)
                  check(!flow.problemBanner.visible, "no banner as well")
                  type("x")
                  check(flow.bridgePasswordField.error === "", "typing clears it")
                  click(flow.primaryButton)
              } },
            { what: "trust again", until: () => flow.settled && flow.bridge === "trust", then: () => click(flow.primaryButton) },
            { what: "the check passes", until: () => flow.settled && flow.busy === "imap",
              then: () => AccountSetup.checked(JSON.stringify({ ok: true, can_move: true, has_archive: true, settings: test.settings() })) },
            // The demo refuses every save, so the step shows why.
            { what: "saved as Proton with the trusted certificate", until: () => flow.settled && flow.problemKind === "failed",
              then: () => {
                  const record = flow.saveRequest()
                  check(record.profile === "proton" && record.address === "lina@pm.me", "the account, got " + JSON.stringify(record))
                  check(record.certificate && record.certificate.fingerprint === test.reinstalled && record.certificate.valid_from === "2026-11-18",
                        "the certificate the person trusted, got " + JSON.stringify(record.certificate))
                  check(record.calendar === null, "Proton shares no calendar")
                  click(flow.backButton)
              } },
            { what: "Back leaves Bridge setup", until: () => flow.settled && flow.step === "address" && flow.bridgeCertificate === null, then: () => {} },
        ]
    }
}
