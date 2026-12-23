// env: HYPERBOX_DEMO_STATE=search
import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// The fixture server finds the word in a receipt body. Its saved header cannot match local FTS.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real savedHit: -1
    property bool requestedAgain: false
    AppShell { id: shell; anchors.fill: parent }
    // The whole journey must end in 12 s, not each step.
    Timer {
        interval: 12000
        running: true
        onTriggered: if (driver.busy) driver.fail("cached server search timed out: " + shell.threads.threadCount + " " + JSON.stringify(shell.searchState))
    }
    function noteRequest() {
        if (shell.searchState.accounts.some(a => a.state === "busy")) test.requestedAgain = true
    }
    // The driver skips until() while a polish is pending; this samples every tick of the repeated search.
    Timer {
        interval: 15
        repeat: true
        running: driver.busy && driver.step === 4
        onTriggered: test.noteRequest()
    }
    Timer { id: deadline; interval: 1250 }
    StepDriver {
        id: driver
        interval: 15
        timeout: 12000
        steps: [
            { what: "the inbox loads", until: () => shell.threads.threadCount >= 14,
              then: () => shell.listPane.search.text = "paid" },
            { what: "the server search ends", until: () => { const state = shell.searchState; return !state.busy && state.remote },
              then: () => {
                  const model = shell.threads
                  test.savedHit = model.threadId(model.threadCount - 1)
                  shell.listPane.search.text = "q"
              } },
            { what: "a short query searches only local mail", until: () => !shell.searchState.eligible && shell.threads.searching,
              then: () => shell.listPane.search.text = "paid" },
            { what: "the saved hit shows again", until: () => shell.searchState.remote && shell.threads.rowOf(test.savedHit) >= 0,
              then: () => {
                  const state = shell.searchState
                  if (state.started || state.busy) console.error("FAIL: the persisted hit must appear before the server debounce")
              } },
            { what: "the repeated server search ends",
              until: () => {
                  test.noteRequest()
                  const state = shell.searchState
                  return state.started && !state.busy
              },
              then: () => {
                  const model = shell.threads, state = shell.searchState
                  if (test.requestedAgain || model.rowOf(test.savedHit) < 0 || !state.remote)
                      console.error("FAIL: fresh query membership should satisfy the repeated search")
                  shell.listPane.search.text = "unmatchedbodyword"
              } },
            { what: "the server finds nothing", until: () => {
                  const state = shell.searchState
                  return state.started && state.settled && !state.busy && shell.threads.threadCount === 0
              },
              then: () => shell.listPane.search.text = "q" },
            { what: "a short query searches only local mail", until: () => !shell.searchState.eligible && shell.threads.searching,
              then: () => shell.listPane.search.text = "unmatchedbodyword" },
            { what: "the cached empty result shows",
              until: () => shell.searchState.settled && shell.listPane.listView.children.some(c => c.item && c.item.title === "No mail matches"),
              then: () => {
                  const state = shell.searchState
                  if (state.started || state.busy) console.error("FAIL: a cached empty result should show the empty state before the debounce")
              } },
            { what: "disable server search", until: () => true, then: () => {
                  shell.searchOnServer = false
                  shell.listPane.search.text = "paid"
                  deadline.restart()
              } },
            { what: "saved hit stays hidden", until: () => !deadline.running, then: () => {
                  if (shell.searchState.started || shell.searchState.remote || shell.threads.rowOf(test.savedHit) >= 0)
                      console.error("FAIL: local mode restored a saved hit")
                  shell.searchOnServer = true
              } },
            { what: "enabling restores cached membership", until: () => shell.threads.rowOf(test.savedHit) >= 0,
              then: () => shell.searchOnServer = false },
            { what: "disabling removes an existing hit", until: () => shell.threads.rowOf(test.savedHit) < 0 && !shell.searchState.remote },
        ]
    }
}
