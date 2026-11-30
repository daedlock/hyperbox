import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. First-run setup when the first sync cannot run: the account is
// saved ("Getting your mail"), then its sync fails or goes offline. The page goes to the inbox at
// once, with no done sequence (the inbox banner says why), and only once. The demo service: the
// browser sign-in ends with `done` and the test sets the account's sync state.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var added: []

    function check(ok, what) {
        if (!ok) driver.fail(what)
    }
    // The browser sign-in of `address` saves the account.
    function signIn(flow, address) {
        flow.browserIssuer = "google"
        flow.step = "google"
        MailService.googleSignIn(-1, "done", address + " added.", "", "")
    }

    AddAccount {
        id: flow
        anchors.fill: parent
        syncWaitMax: 600000
        onAdded: name => test.added = test.added.concat([name])
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the chooser", until: () => flow.settled && flow.view === "welcome",
              then: () => {
                  Theme.motionScale = 1
                  test.signIn(flow, "you@example.com")
              } },
            { what: "Getting your mail", until: () => flow.settled && flow.view === "syncing", layout: false,
              then: () => {
                  check(flow.sceneTitle.text === "Getting your mail", "the syncing words, got " + flow.sceneTitle.text)
                  check(test.added.length === 0, "not in the inbox yet")
                  flow.accountStates = [{ name: "you@example.com", state: "syncing" }]
                  check(flow.hold === "syncing" && test.added.length === 0, "a running sync holds the page")
                  flow.accountStates = [{ name: "other@example.com", state: "failed" }]
                  check(flow.hold === "syncing" && test.added.length === 0, "another account's failure does not end it")
                  flow.accountStates = [{ name: "you@example.com", state: "failed" }]
              } },
            { what: "a failed first sync goes to the inbox at once", until: () => test.added.length > 0, layout: false,
              then: () => {
                  check(test.added.join() === "you@example.com", "added once, got " + test.added)
                  check(flow.view === "syncing", "no done sequence, got " + flow.view)
                  flow.accountStates = [{ name: "you@example.com", state: "offline" }]
              } },
            { what: "a later state change does not hand off again", layout: false,
              then: () => check(test.added.length === 1, "added once, got " + test.added.length) },
        ]
    }
}
