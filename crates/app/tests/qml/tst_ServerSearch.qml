// env: HYPERBOX_DEMO_STATE=search
import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// The fake server holds a second copy of the receipt outside the local sync window.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real localReceipt: -1
    property real importedReceipt: -1
    property real previousThread: -1
    AppShell { id: shell; anchors.fill: parent }
    function expect(condition, message) { if (!condition) console.error("FAIL: " + message) }
    Timer { id: deadline; interval: 1250 }
    StepDriver {
        id: driver
        interval: 25
        timeout: 12000
        steps: [
            { what: "the inbox loads with an open thread", until: () => shell.threads.threadCount >= 14 && shell.currentThread >= 0,
              then: () => {
                  test.previousThread = shell.currentThread
                  shell.listPane.search.text = "receipt"
              } },
            { what: "the local match shows", until: () => shell.threads.searching && shell.threads.threadCount === 1,
              then: () => {
                  test.expect(!shell.searchState.started && shell.currentThread < 0, "local matches appear without opening mail or waiting for the server")
                  test.localReceipt = shell.threads.threadId(0)
              } },
            { what: "the server search starts", until: () => shell.searchState.busy && shell.searchState.accounts.length,
              then: () => {
                  test.expect(shell.threads.threadId(0) === test.localReceipt, "local match stays available during the request")
                  shell.listPane.currentIndex = 0
              } },
            { what: "the server match arrives", until: () => !shell.searchState.busy && shell.searchState.remote === 1 && shell.threads.threadCount === 2,
              then: () => {
                  test.expect(shell.threads.threadId(0) === test.localReceipt && shell.threads.threadId(1) !== test.localReceipt && shell.currentThread === test.localReceipt,
                      "the remote-only match appends once without changing selection")
                  test.importedReceipt = shell.threads.threadId(1)
                  shell.listPane.currentIndex = 1
              } },
            { what: "the remote match opens", until: () => shell.thread && shell.threadShown === shell.threads.threadId(1) && shell.messages.length,
              then: () => shell.listPane.search.text = "a" },
            { what: "a one-letter query is not sent to the server", until: () => !shell.searchState.eligible && shell.threads.searching,
              then: () => {
                  shell.listPane.search.text = "new-request"
                  shell.applySearch()
                  shell.threads.searchServer()
              } },
            { what: "the new request starts", until: () => shell.searchState.busy && shell.searchState.accounts.length,
              then: () => shell.listPane.search.text = "missing-word" },
            { what: "the search for the new query ends empty", until: () => shell.searchState.started && !shell.searchState.busy && shell.threads.threadCount === 0 && shell.searchState.accounts.length,
              then: () => {
                  test.expect(shell.searchState.remote === 0, "a reply for the previous query cannot add a match")
                  shell.listPane.search.clearQuery()
              } },
            { what: "clearing the search opens the previous thread again", until: () => !shell.threads.searching && shell.threads.threadCount >= 14 && shell.currentThread === test.previousThread },
            { what: "another request starts", until: () => {
                  if (!shell.threads.searching) {
                      shell.listPane.search.text = "another-request"
                      shell.listPane.search.input.accepted()
                  }
                  return shell.searchState.busy && shell.searchState.accounts.length
              }, then: () => {
                  shell.searchOnServer = false
                  shell.listPane.search.input.accepted()
                  shell.threads.searchServer()
                  shell.threads.moreServerResults()
                  test.expect(!shell.searchState.started && !shell.searchState.busy, "Enter and retry stay local")
                  deadline.restart()
              } },
            { what: "late replies stay cancelled", until: () => !deadline.running,
              then: () => {
                  test.expect(!shell.searchState.started && !shell.searchState.accounts.length, "no late reply")
                  shell.listPane.search.text = "receipt"
                  deadline.restart()
              } },
            // The imported subject now matches local FTS, independently of saved server hits.
            { what: "the debounce stays local", until: () => !deadline.running && shell.threads.threadCount === 2,
              then: () => {
                  const state = shell.searchState
                  test.expect(shell.threads.rowOf(test.localReceipt) >= 0 && shell.threads.rowOf(test.importedReceipt) >= 0,
                      "both indexed receipts match locally")
                  test.expect(!state.eligible && !state.started && !state.busy && !state.accounts.length && state.remote === 0,
                      "no server request or cached server hit after debounce")
              } },
        ]
    }
    // The whole journey has 12 s, not each step.
    Timer {
        interval: 12000
        running: driver.busy
        onTriggered: driver.fail("server search timed out: " + JSON.stringify(shell.searchState))
    }
}
