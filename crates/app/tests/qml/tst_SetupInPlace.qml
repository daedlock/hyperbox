import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The whole setup on one page (artboard MailOnboard), with motion
// on, in the demo service: the scene stays the same object from the chooser to the inbox, and only
// the words and the slot under it cross-fade. First run walks Other provider, the address, the
// checks, the password (its provider link and Back), a refused password, the checks again and the
// first sync. "Add another account" walks the server settings (the compact scene, a short window
// that scrolls), Proton Mail Bridge, the Microsoft browser sign-in (open the browser again), "Add
// this account?" and Cancel. Real clicks and keys on each primary
// action; the demo's answers are sent as AccountSetup's and MailService's signals.
Item {
    id: test
    readonly property bool busy: driver.busy
    // The host's time limit: about 16 s on the CI runner's cores, past the default 15 s.
    readonly property int timeout: 45000
    property string addedName: ""
    property int closedCount: 0
    // Each flow's scene at its first step, and where it sat.
    property Item scene: null
    property real sceneY: 0
    property Item anotherScene: null
    // The pages the flows opened in the browser.
    property var opened: []
    function open(url) {
        opened = opened.concat([url])
    }
    function below(upper, lower) {
        return lower.mapToItem(test, 0, 0).y >= upper.mapToItem(test, 0, upper.height).y
    }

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
    function key(k) {
        events.keyClick(k, Qt.NoModifier, -1)
    }
    function sceneTop(flow) {
        return flow.sceneItem.mapToItem(test, 0, 0).y
    }
    // The flow on show has the same scene as at its start.
    function same(flow) {
        return flow.sceneItem === (flow === first ? test.scene : test.anotherScene)
    }

    TestEvent { id: events }

    AddAccount {
        id: first
        anchors.fill: parent
        openUrl: url => test.open(url)
        onAdded: name => test.addedName = name
    }
    // Opened from the app as Main does: made when it shows.
    property AddAccount another: anotherLoader.item
    Loader {
        id: anotherLoader
        active: false
        sourceComponent: AddAccount {
            width: test.width
            height: test.height
            firstRun: false
            openUrl: url => test.open(url)
            onClosed: test.closedCount += 1
        }
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            // ---- First run: Other provider to the inbox ----
            { what: "the chooser", until: () => first.settled && first.view === "welcome" && first.googleButton.activeFocus,
              then: () => {
                  Theme.motionScale = 1
                  first.syncWaitMax = 0
                  test.scene = first.sceneItem
                  test.sceneY = test.sceneTop(first)
                  check(test.scene.mode === "idle", "the stream")
                  click(first.otherButton)
                  // The words and the slot fade; the scene stays.
                  check(!first.settled && test.same(first), "a cross-fade under the same scene")
              } },
            { what: "the address in place", until: () => first.settled && first.view === "address" && first.addressField.input.activeFocus,
              then: () => {
                  check(test.same(first) && test.scene.mode === "rest", "the same scene, at rest")
                  check(Math.abs(test.sceneTop(first) - test.sceneY) < 1, "the scene did not move, " + test.sceneTop(first) + " vs " + test.sceneY)
                  check(first.sceneTitle.text === "Your email address", "the words")
                  type("lina@fastmail.com")
                  key(Qt.Key_Return)
              } },
            { what: "Fastmail found: the password", until: () => first.settled && first.view === "password" && first.passwordField.input.activeFocus,
              then: () => {
                  check(test.same(first) && first.sceneTitle.text === "Sign in to Fastmail", "the same scene, Sign in to Fastmail")
                  // The provider page is a small link under the field; Back is the second action.
                  check(first.settingsLink.text === "Open Fastmail settings" && first.settingsLink.icon.name === "external", "the Fastmail link")
                  check(test.below(first.passwordField, first.settingsLink) && test.below(first.settingsLink, first.primaryButton), "the link is under the field")
                  check(first.backButton.visible && first.backButton.text === "Back", "Back")
                  click(first.settingsLink)
                  check(test.opened.length === 1 && test.opened[0] === first.helpPage("app_password") && test.opened[0] !== "",
                        "the Fastmail page opens, got " + JSON.stringify(test.opened))
                  click(first.backButton)
              } },
            { what: "Back: the address, on the same page", until: () => first.settled && first.view === "address" && first.addressField.input.activeFocus,
              then: () => {
                  check(test.same(first) && Math.abs(test.sceneTop(first) - test.sceneY) < 1, "the same scene, in its place")
                  check(first.address === "lina@fastmail.com" && first.found === null, "the address stays, what was found goes")
                  key(Qt.Key_Return)
              } },
            { what: "the password again", until: () => first.settled && first.view === "password" && first.passwordField.input.activeFocus,
              then: () => {
                  type("wrong-password")
                  key(Qt.Key_Return)
                  // The demo would connect to Fastmail: its answer is dropped, the test sends one.
                  AccountSetup.cancel()
              } },
            { what: "checking: the checks, the scene waits", layout: false, until: () => first.settled && first.view === "checking",
              then: () => {
                  check(test.same(first) && test.scene.mode === "waiting", "the dashes march")
                  check(first.connectSteps.visible && first.primaryButton.loading, "the checks run")
                  AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "password" }))
              } },
            { what: "a refused password", until: () => first.settled && first.view === "password" && first.passwordField.error !== "",
              then: () => {
                  check(test.same(first) && test.scene.mode === "rest", "the same scene, at rest")
                  check(first.primaryButton.text === "Try again" && first.passwordField.input.selectedText === "wrong-password", "Try again, the password selected")
                  check(first.settingsLink.visible && test.below(first.passwordField, first.settingsLink), "the Fastmail link under the error")
                  check(first.backButton.visible && first.backButton.text === "Back", "Back")
                  type("abcdabcdabcdabcd")
                  click(first.primaryButton)
                  AccountSetup.cancel()
              } },
            { what: "the checks again", layout: false, until: () => first.settled && first.view === "checking",
              then: () => AccountSetup.checked(JSON.stringify({ ok: true, can_move: true, has_archive: true, settings: first.settings() })) },
            { what: "the calendar check", layout: false, until: () => first.settled && first.busy === "calendar",
              then: () => AccountSetup.calendarFound(JSON.stringify({ ok: true, home_set: "https://caldav.fastmail.com/home/", host: "caldav.fastmail.com",
                  discovered: {}, calendars: [{ name: "Personal", color: null }] })) },
            // The demo refuses every save: the account is saved by the test's answer.
            { what: "the save", layout: false, until: () => first.settled && first.problemKind === "failed",
              then: () => AccountSetup.saved(JSON.stringify({ ok: true, name: "Fastmail", tone: 1 })) },
            { what: "connected", layout: false, until: () => first.connected,
              then: () => check(test.same(first) && first.primaryButton.text === "Connected", "Connected under the same scene") },
            { what: "the first sync and done", until: () => first.view === "done", layout: false,
              then: () => check(test.same(first), "the same scene to the end") },
            { what: "the inbox", until: () => test.addedName === "Fastmail", layout: false,
              then: () => {
                  check(test.same(first), "the same scene after the hand-off")
                  first.visible = false
                  anotherLoader.active = true
              } },

            // ---- Another account: the server settings ----
            { what: "Add another account", until: () => another !== null && another.settled && another.view === "welcome" && another.googleButton.activeFocus,
              then: () => {
                  test.anotherScene = another.sceneItem
                  check(another.sceneTitle.text === "Add another account" && another.cancelButton.visible, "the title and Cancel")
                  click(another.otherButton)
              } },
            { what: "the address", until: () => another.settled && another.view === "address" && another.addressField.input.activeFocus,
              then: () => {
                  type("lina@north.example")
                  click(another.primaryButton)
              } },
            { what: "nothing found", until: () => another.settled && another.result === "notFound",
              then: () => click(another.primaryButton) },
            { what: "server settings: the compact scene", until: () => another.settled && another.view === "manual" && another.sceneItem.width === 120,
              then: () => {
                  check(test.same(another) && another.sceneItem.height === 137, "the same scene, 120 × 137")
                  check(another.imapHostField.input.activeFocus, "the incoming server has focus")
                  // A short window: the page scrolls to the field with focus.
                  another.height = 480
              } },
            { what: "a short window scrolls", until: () => another.scenePage.contentHeight > another.scenePage.height,
              then: () => {
                  another.passwordField.input.forceActiveFocus()
                  type("secret")
              } },
            { what: "the field with focus comes into view", until: () => another.scenePage.contentY > 0,
              then: () => {
                  const p = another.passwordField.mapToItem(another.scenePage, 0, 0)
                  check(p.y >= 0 && p.y + another.passwordField.height <= another.scenePage.height, "the password field is on screen, at " + p.y)
                  another.height = test.height
                  click(another.primaryButton)
                  AccountSetup.cancel()
              } },
            { what: "server settings: the checks keep the compact scene", layout: false, until: () => another.settled && another.view === "checking",
              then: () => {
                  check(another.sceneItem.width === 120, "still compact")
                  AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "connect" }))
              } },
            { what: "a failed connection: the form with its banner", until: () => another.settled && another.view === "manual" && another.problemBanner.visible,
              then: () => {
                  check(another.primaryButton.text === "Try again", "Try again")
                  key(Qt.Key_Escape)
              } },
            // The scene resizes at the swap, with the new step: while the form fades out it keeps its
            // size, so the column does not slide up and back down.
            { what: "Back: the scene keeps its size while the form fades out", layout: false,
              until: () => another.scenePage.stepFading && another.shownView === "manual",
              then: () => check(another.sceneItem.width === 120, "compact during the exit, got " + another.sceneItem.width) },
            { what: "Back: what was found, the full scene", until: () => another.settled && another.view === "found" && another.sceneItem.width === 200,
              then: () => key(Qt.Key_Escape) },

            // ---- Proton Mail Bridge ----
            { what: "the address again", until: () => another.settled && another.view === "address" && another.addressField.input.activeFocus,
              then: () => {
                  another.addressField.input.selectAll()
                  type("lina@pm.me")
                  key(Qt.Key_Return)
              } },
            { what: "Proton found", until: () => another.settled && another.result === "proton",
              then: () => click(another.primaryButton) },
            { what: "Bridge setup: the compact scene", layout: false, until: () => another.settled && another.view === "proton" && another.sceneItem.width === 120,
              then: () => {
                  check(test.same(another) && another.bridgeHelp.visible, "the same scene, the Bridge how-to")
                  AccountSetup.bridgeFound(JSON.stringify({ ok: true, fingerprint: "b42e917c0a5fd3681ec24b9077af13e56d08f13a9c52be0427d96a81f03ce722", valid_from: "2026-11-18" }))
              } },
            { what: "the Bridge password", until: () => another.settled && another.bridgePasswordField.input.activeFocus,
              then: () => {
                  type("bridge-password")
                  key(Qt.Key_Return)
              } },
            { what: "the trust", until: () => another.settled && another.view === "trust" && another.primaryButton.activeFocus,
              then: () => {
                  check(test.same(another), "the same scene")
                  click(another.primaryButton)
                  AccountSetup.cancel()
              } },
            { what: "the trusted check runs", layout: false, until: () => another.settled && another.view === "checking",
              then: () => {
                  check(another.checkRequest().certificate !== null, "with the certificate")
                  AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "password" }))
              } },
            { what: "a refused Bridge password", until: () => another.settled && another.bridgePasswordField.error !== "",
              then: () => key(Qt.Key_Escape) },
            { what: "Esc leaves Bridge", until: () => another.settled && another.view === "found", then: () => key(Qt.Key_Escape) },
            { what: "Esc: the address", until: () => another.settled && another.view === "address", then: () => key(Qt.Key_Escape) },

            // ---- Microsoft: Add this account? ----
            { what: "the chooser", until: () => another.settled && another.view === "welcome",
              then: () => click(another.microsoftButton) },
            { what: "the demo refuses the sign-in", until: () => another.settled && another.view === "browserError",
              then: () => {
                  check(!another.openAgainLink.visible, "no link after an error")
                  // The sign-in opens the browser (the test's function): waiting.
                  test.opened = []
                  another.googleError = null
                  MailService.microsoftSignIn(-1, "browser", JSON.stringify({ url: "https://login.example.com/authorize?state=1" }))
              } },
            { what: "the browser sign-in waits", layout: false, until: () => another.settled && another.view === "waiting",
              then: () => {
                  check(JSON.stringify(test.opened) === JSON.stringify(["https://login.example.com/authorize?state=1"]), "the sign-in page, got " + JSON.stringify(test.opened))
                  check(another.cancelButton.visible && test.below(another.cancelButton, another.openAgainLink), "the link is under Cancel")
                  check(another.openAgainLink.icon.name === "external", "the external icon")
                  click(another.openAgainLink)
                  check(JSON.stringify(test.opened) === JSON.stringify(["https://login.example.com/authorize?state=1", "https://login.example.com/authorize?state=1"]),
                        "the same page again, got " + JSON.stringify(test.opened))
                  MailService.microsoftSignIn(-1, "signedIn", JSON.stringify({ address: "you@outlook.com", mail: "outlook.office365.com", sending: "smtp.office365.com" }))
              } },
            { what: "Add this account?", until: () => another.settled && another.view === "confirm" && another.primaryButton.activeFocus,
              then: () => {
                  check(test.same(another) && another.sceneItem.mode === "rest", "the same scene, at rest")
                  check(another.sceneBody.text === "Microsoft signed you in as you@outlook.com.", "the words, got " + another.sceneBody.text)
                  check(another.primaryButton.text === "Add account" && another.anotherAccountButton.visible && !another.backButton.visible,
                        "Add account, Use another account")
                  click(another.primaryButton)
              } },
            { what: "Add account reaches the service, which cannot save in the demo", until: () => another.settled && another.view === "browserError",
              then: () => key(Qt.Key_Escape) },
            { what: "Cancel: the chooser", until: () => another.settled && another.view === "welcome",
              then: () => {
                  check(test.same(another), "the same scene to the end")
                  click(another.cancelButton)
              } },
            { what: "Cancel closes Add account", until: () => test.closedCount === 1 },
        ]
    }
}
