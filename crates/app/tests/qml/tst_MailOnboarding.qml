import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. First-run setup on the full window (artboard MailOnboard), in
// the demo service with motion on: the chooser with the scene and three buttons, the address in
// place under the same scene and back, a browser sign-in that fails in place, the waiting page
// with only Cancel, the first sync and done, and the hand-off to the inbox after the done
// sequence. Real clicks on Other provider, Back, Continue with Google and Cancel.
Item {
    id: test
    readonly property bool busy: driver.busy
    property string addedName: ""
    property real doneAt: 0
    property real addedAt: 0
    // The scene of the first step: the same object to the end.
    property Item scene: null

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function click(item) {
        check(item && item.visible && item.enabled, "clickable: " + (item ? item.text : "null"))
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function find(item, test) {
        for (const c of item.children) {
            if (test(c)) return c
            const found = find(c, test)
            if (found) return found
        }
        return null
    }
    // The scene on the full-window page.
    function art() { return find(flow, c => c.kind === "mail" && c.mode !== undefined) }

    TestEvent { id: events }

    AddAccount {
        id: flow
        anchors.fill: parent
        onAdded: name => {
            test.addedName = name
            test.addedAt = Date.now()
        }
        onViewChanged: if (view === "done") test.doneAt = Date.now()
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the chooser on the full window", until: () => flow.settled && flow.view === "welcome" && flow.googleButton.activeFocus && test.art() !== null,
              then: () => {
                  Theme.motionScale = 1
                  check(flow.sceneTitle.text === "Add your first account", "the title, got " + flow.sceneTitle.text)
                  check(flow.sceneBody.text === "Read Gmail, Outlook, iCloud and all your other mail in one fast inbox.", "the body, got " + flow.sceneBody.text)
                  const a = test.art()
                  check(a.mode === "idle" && a.cards && a.width === 200, "the scene streams mail cards, 200 px, got " + a.mode + " " + a.width)
                  check(flow.googleButton.variant === "primary" && flow.googleButton.icon.name === "google"
                        && flow.microsoftButton.variant === "secondary" && flow.microsoftButton.icon.name === "microsoft"
                        && flow.otherButton.variant === "ghost" && flow.otherButton.icon.name === "mail", "Google filled, Microsoft, Other provider as a ghost")
                  check([flow.googleButton, flow.microsoftButton, flow.otherButton].every(b => b.width === 300 && b.size === "lg"), "three large buttons, 300 px, got " + flow.googleButton.width)
                  check(!flow.cancelButton.visible, "no Cancel")
                  test.scene = flow.sceneItem
                  check(test.scene === a, "the page's scene")
                  click(flow.otherButton)
              } },
            { what: "Other provider: the address in place, under the same scene", until: () => flow.settled && flow.step === "address" && flow.addressField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Your email address", "the words, got " + flow.sceneTitle.text)
                  check(flow.sceneItem === test.scene && test.scene.mode === "rest" && test.scene.width === 200, "the same scene, at rest")
                  check(!flow.googleButton.visible, "the chooser is gone")
                  click(flow.backButton)
              } },
            { what: "Back: the chooser again", until: () => flow.settled && flow.view === "welcome",
              then: () => {
                  check(flow.sceneItem === test.scene && test.scene.mode === "idle", "the same scene streams again")
                  click(flow.googleButton)
              } },
            { what: "the Gmail page: the Google sign-in first", until: () => flow.settled && flow.step === "gmail" && flow.primaryButton.activeFocus,
              then: () => click(flow.primaryButton) },

            { what: "Google: the demo refuses, the page shows why", until: () => flow.settled && flow.step === "google" && flow.googleError !== null,
              then: () => {
                  check(flow.view === "browserError" && flow.googleBannerItem.visible, "the error in the slot")
                  check(flow.sceneItem === test.scene, "the same scene")
                  click(flow.backButton)
              } },
            { what: "Back from the error: the Gmail page", until: () => flow.settled && flow.step === "gmail",
              then: () => click(flow.backButton) },
            { what: "the chooser after the error", until: () => flow.settled && flow.view === "welcome",
              then: () => {
                  // The browser is open (the test never opens one): waiting.
                  flow.browserIssuer = "microsoft"
                  flow.googleFrom = "welcome"
                  flow.step = "microsoft"
              } },
            { what: "waiting for Microsoft: the scene waits, only Cancel", until: () => flow.settled && flow.view === "waiting" && test.art()?.mode === "waiting", layout: false,
              then: () => {
                  check(flow.sceneTitle.text === "Continue in your browser" && flow.sceneBody.text === "Sign in to Microsoft, then come back.", "the Microsoft words, got " + flow.sceneBody.text)
                  check(!flow.googleButton.visible && flow.cancelButton.visible && !flow.sceneAppPasswordButton.visible && !flow.primaryButton.visible, "only Cancel")
                  check(flow.keepOpen, "Main keeps the page while the browser is open")
                  flow.browserIssuer = "google"
                  flow.step = "google"
              } },
            { what: "waiting for Google", until: () => flow.settled && flow.sceneBody.text === "Sign in to Google, then come back.", layout: false,
              then: () => click(flow.cancelButton) },
            { what: "Cancel waits for the sign-in to end", until: () => flow.settled && flow.busy === "cancelling", layout: false,
              then: () => {
                  check(!flow.cancelButton.enabled, "Cancel is off")
                  // The save had started: the sign-in ends with `done`.
                  MailService.googleSignIn(-1, "done", "you@example.com added.", "", "")
              } },
            { what: "the first sync: Getting your mail", until: () => flow.settled && flow.view === "syncing" && test.art()?.mode === "syncing", layout: false,
              then: () => {
                  check(flow.sceneTitle.text === "Getting your mail" && flow.sceneBody.text === "Your newest mail comes first.", "the syncing words")
                  check(!flow.cancelButton.visible && test.addedName === "", "no button, not added yet")
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
                  check(flow.hold === "syncing" && flow.busy === "", "Esc does not stop the first sync")
                  flow.syncWaitMax = 0
              } },
            { what: "done: the inbox is ready", until: () => flow.settled && flow.view === "done" && test.art()?.mode === "done", layout: false,
              then: () => {
                  check(flow.sceneTitle.text === "Your inbox is ready" && flow.sceneBody.text === "you@example.com is on this computer.", "the done words, got " + flow.sceneBody.text)
                  check(test.addedName === "", "the done sequence plays first")
              } },
            { what: "the hand-off after the done sequence", until: () => flow.settled && test.addedName === "you@example.com", layout: false,
              // The offscreen test window's animation clock runs a little ahead of the wall clock.
              then: () => check(flow.sceneItem === test.scene && test.addedAt - test.doneAt >= 1500, "the inbox comes after the done sequence (2 s), got " + (test.addedAt - test.doneAt)) },
        ]
    }
}
