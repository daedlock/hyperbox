import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Reply to list on the demo engine, with real clicks and keys.
// The first thread came through no list: its menu has no Reply to list and Ctrl Shift L does
// nothing. The long thread in Travel came through a list (List-Post): "Reply to list" in the
// thread's More menu opens the reply box to the list only, with "Re:" and the Reply to list
// mode; Reply all keeps the list in To; the command palette offers it; and Ctrl Shift L in the
// reader opens it; a pop out keeps the mode, in the window's title and switch.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property string list: "offsite@lists.example.com"
    readonly property string subject: "Q4 offsite: venue and agenda"
    readonly property var compose: shell.compose
    readonly property var reply: compose.replyEditor
    readonly property var actions: shell.readerActions
    readonly property var view: shell.listPane.listView

    TestEvent { id: input }
    QtObject { id: fakeWindow; signal closing(var event); function close() {} }
    Component.onCompleted: shell.compose.window = fakeWindow
    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent; commandCenter: commands }
    }
    CommandCenter { id: commands; sources: shell.commandSources; keysEnabled: shell.paletteKeys }

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function find(item, predicate) {
        if (!item || !item.visible) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const result = find(child, predicate)
            if (result) return result
        }
        return null
    }
    function click(c) { input.mouseClick(c, c.width / 2, c.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function key(value, modifiers = Qt.NoModifier) { input.keyClick(value, modifiers, -1) }
    function item(id) {
        if (!actions.menu.visible) return null
        for (let i = 0; i < actions.menu.count; i++) {
            const choice = actions.menu.itemAt(i)
            if (choice.entry?.id === id) return choice
        }
        return null
    }
    function row(title) { return find(view, c => c.model?.threadId !== undefined && c.subject === title) }
    function emails(list, field) { return list.filter(r => r.field === field).map(r => r.email).join() }
    readonly property bool listOpen: shell.thread?.subject === subject && shell.messages.length > 20
    readonly property bool menuReady: shell.readerPane.toolbar.moreButton.visible && !actions.menusOpen

    StepDriver {
        id: driver
        windows: compose.windowPool
        interval: 40
        timeout: 4000
        steps: [
            { what: "the first thread opens", until: () => shell.thread?.subject === "Flight change for Friday" && test.menuReady,
              then: () => click(shell.readerPane.toolbar.moreButton) },
            { what: "mail from no list has no Reply to list", until: () => item("reply"),
              then: () => {
                  check(!item("replyList"), "no Reply to list for mail that came through no list")
                  key(Qt.Key_Escape)
              } },
            { what: "Ctrl Shift L does nothing there", until: () => !actions.menu.visible,
              then: () => {
                  shell.listPane.listView.forceActiveFocus()
                  key(Qt.Key_L, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "Travel opens", until: () => !compose.replying,
              then: () => shell.go(shell.nav.accounts.find(a => a.tone === 1).id, "", "Travel") },
            { what: "the list thread is in Travel", until: () => shell.folder === "Travel" && test.row(test.subject),
              then: () => click(test.row(test.subject)) },
            { what: "the list thread opens", until: () => test.listOpen && test.menuReady,
              then: () => click(shell.readerPane.toolbar.moreButton) },
            { what: "the thread menu offers Reply to list after Reply all", until: () => item("replyList"),
              then: () => {
                  const at = i => actions.menu.itemAt(i).entry?.id
                  check(at(1) === "replyAll" && at(2) === "replyList", "Reply, Reply all, Reply to list, got " + [at(0), at(1), at(2)])
                  check(item("replyList").kbd === "Ctrl Shift L", "its key, got " + item("replyList").kbd)
                  click(item("replyList"))
              } },
            { what: "Reply to list opens the box to the list only", until: () => compose.replyState?.kind === "replyList",
              then: () => {
                  const s = compose.replyState
                  check(s.message === shell.messages[shell.messages.length - 1].id, "it answers the newest message")
                  check(test.emails(s.recipients, "to") === test.list && s.recipients.length === 1, "to the list only, got " + JSON.stringify(s.recipients))
                  check(s.subject === "Re: " + test.subject, "Re: subject, got " + s.subject)
                  check(reply.mode === "replyList" && reply.canReplyList, "the box shows the Reply to list mode")
                  check(test.emails(s.replies.replyAll, "to") === "lina.haddad@example.com," + test.list,
                        "Reply all keeps the list in To, got " + JSON.stringify(s.replies.replyAll))
                  reply.mode = "replyAll"
              } },
            { what: "the Reply all mode sends to the sender and the list", until: () => compose.replyState?.kind === "replyAll",
              then: () => {
                  check(test.emails(compose.replyState.recipients, "to") === "lina.haddad@example.com," + test.list,
                        "Reply all: Lina and the list in To, got " + JSON.stringify(compose.replyState.recipients))
                  reply.mode = "replyList"
              } },
            { what: "back to the list", until: () => compose.replyState?.kind === "replyList",
              then: () => {
                  check(test.emails(compose.replyState.recipients, "to") === test.list, "the list again")
                  compose.closeReply()
              } },
            { what: "the palette offers Reply to list", until: () => !compose.replying && !actions.menusOpen,
              then: () => actions.preparePalette() },
            { what: "palette items", until: () => actions.paletteItems.length > 0,
              then: () => {
                  check(actions.paletteItems.some(i => i.id === "replyList" && i.label === "Reply to list"), "the palette has Reply to list")
                  shell.listPane.listView.forceActiveFocus()
                  key(Qt.Key_L, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "Ctrl Shift L in the reader opens Reply to list", until: () => compose.replyState?.kind === "replyList",
              then: () => {
                  check(test.emails(compose.replyState.recipients, "to") === test.list, "to the list")
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Return, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "a pop out keeps Reply to list", until: () => compose.windows.length === 1 && compose.windows[0].visible,
              then: () => {
                  const form = compose.windows[0].form
                  check(form.title === "Reply to list", "the window's title, got " + form.title)
                  check(form.mode === "replyList" && form.modeSwitch.visible
                        && form.modes.map(m => m.value).join() === "reply,replyAll,replyList,forward",
                        "its switch has Reply to list on, got " + form.mode + " / " + form.modes.map(m => m.value))
                  check(test.emails(compose.windows[0].state.recipients, "to") === test.list, "to the list")
                  form.discardClicked()
              } },
            { what: "closed", until: () => !compose.replying && compose.windows.length === 0,
              then: () => compose.toast.close() }
        ]
    }
}
