import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

Item {
    id: test
    readonly property bool busy: driver.busy
    property var opened: []
    readonly property string mid: "draft-example@example.invalid"
    function check(ok, why) { if (!ok) console.error("FAIL: " + why) }
    function server(id, account, remote, updated) {
        return {id, account, messageId: mid, remote, updated, subject: "Reply " + id, to:["Lina"], snippet:""}
    }
    TestEvent { id: events }
    DraftListModel {
        id: drafts
        active: true
        local: [{id: "example", account: 1, thread: 9, kind:"reply", updated: 11, to: [], subject:"", snippet:"local"}]
        owned: [{account:1, messageId: test.mid, location:"copy-1"}, {account:2, messageId: null, location:"imported"}]
        server: [test.server(5,1,"copy-1",15), test.server(6,1,"other-copy",14), test.server(7,2,"copy-1",10), test.server(8,2,"imported",20)]
    }
    // Account 2 is not in the unified mailboxes.
    DraftListModel {
        id: unified
        active: true
        accounts: [{id: 1, tone: 1, unified: true}, {id: 2, tone: 2, unified: false}]
        local: [{id: "in", account: 1, thread: -1, kind: "new", updated: 2, to: [], subject: "", snippet: ""},
                {id: "out", account: 2, thread: -1, kind: "new", updated: 1, to: [], subject: "", snippet: ""}]
    }
    ListPane {
        id: list
        width: 380
        height: 480
        plainRows: true
        model: drafts
        onRowActivated: i => test.opened = test.opened.concat([drafts.get(i).entryKey])
    }
    StepDriver {
        id: driver
        interval: 50
        steps: [
            { what: "the first draft row shows", until: () => list.listView.itemAtIndex(0) !== null,
              then: () => {
                  const row = list.listView.itemAtIndex(0)
                  check(drafts.count === 3, "hide only the proven server mirror")
                  check(drafts.get(0).serverMessage === 6 && drafts.get(2).accountId === 2,
                        "keep the foreign revision and the matching id from the other account")
                  check(drafts.replyThreads[9] === true && row.status === "draft", "draft status on the list and reply thread")
                  check(drafts.get(1).from === "No recipients" && drafts.get(1).subject === "No subject", "empty fields")
                  check(unified.count === 1 && unified.get(0).draftId === "in", "Drafts of all accounts leaves account 2 out, as its number does: " + unified.count)
                  unified.scope = 2
                  check(unified.count === 1 && unified.get(0).draftId === "out", "its own Drafts has it")
                  check(test.opened.length === 0, "an initial selection did not open a draft")
                  events.mouseClick(row, row.width / 2, row.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                  list.currentIndex = 1
                  list.listView.forceActiveFocus()
                  events.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
                  check(test.opened.join() === "server/1/6,local/1/example", "click and Enter open the intended drafts")
                  drafts.scope = 2
                  check(drafts.count === 1 && drafts.get(0).serverMessage === 7, "scope of the Drafts mailbox")
                  check(test.opened.length === 2, "reloading did not open the selected item")
                  drafts.owned = []
                  check(drafts.count === 2 && drafts.get(0).serverMessage === 8, "discarding the local edit reveals the foreign original")
                  drafts.scope = 1
                  drafts.server = [test.server(6,1,"other-copy",14)]
                  drafts.hasOlderServerDrafts = true
                  check(drafts.count === 1, "wait for the rest of the server page before displaying older local drafts")
                  drafts.hasOlderServerDrafts = false
                  check(drafts.count === 2 && drafts.get(1).draftId === "example", "the local draft follows its newer server draft")
              } },
        ]
    }
}
