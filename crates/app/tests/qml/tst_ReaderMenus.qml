import QtQuick
import QtTest
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The merged shell, demo engine and actual popup controls. A context click must never
// open another row or retarget Reply, and multi-account selections cannot be moved.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real initialThread: -1
    property real newest: -1
    property real otherThread: -1
    property real otherMessage: -1
    property real initialAccount: -1
    property string destination: ""
    readonly property var overlay: T.Overlay.overlay
    readonly property var actions: shell.readerActions
    readonly property var view: shell.listPane.listView
    TestEvent { id: input }
    QtObject { id: fakeWindow; signal closing(var event); function close() {} }
    Component.onCompleted: shell.compose.window = fakeWindow
    AppShell { id: shell; anchors.fill: parent; commandCenter: commands }
    CommandCenter { id: commands; sources: shell.commandSources; keysEnabled: shell.paletteKeys }

    function find(item, predicate) {
        if (!item || !item.visible) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const result = find(child, predicate)
            if (result) return result
        }
        return null
    }
    function button(item, name) {
        return find(item, c => c.clicked !== undefined && (c.text === name || c.Accessible.name === name))
    }
    function row(id) { return find(view, c => c.model?.threadId === id && c.subject !== undefined) }
    function otherRow() {
        return find(view, c => c.model?.threadId !== undefined && c.subject !== undefined && c.account !== view.currentItem.account)
    }
    function card() { return find(shell.messageStack, c => c.messageId === newest) }
    function page() { return find(card(), c => c.fitScale !== undefined) }
    function item(id) {
        if (!actions.menu.visible) return null
        for (let i = 0; i < actions.menu.count; i++) {
            const choice = actions.menu.itemAt(i)
            if (choice.entry?.id === id) return choice
        }
        return null
    }
    function click(c, which = Qt.LeftButton) {
        input.mouseClick(c, c.width / 2, c.height / 2, which, Qt.NoModifier, -1)
    }
    function key(value, modifiers = Qt.NoModifier) { input.keyClick(value, modifiers, -1) }
    // The palette's key. On macOS the menu bar's Command Palette item takes its first key and opens
    // it as Main.openPalette does; a synthetic key never reaches the system's menu.
    function paletteKey() {
        if (!Platform.nativeMenuBar) key(Qt.Key_K, Qt.ControlModifier)
        else if (commands.keysEnabled && !commands.commandPalette.visible) commands.open()
    }
    function check(ok, detail) { if (!ok) console.error("FAIL: " + detail) }

    StepDriver {
        id: driver
        interval: 40
        timeout: 2800
        steps: [
            { what: "toolbar More", until: () => shell.messages.length && otherRow() && shell.readerPane.toolbar.moreButton.visible,
              then: () => {
                  initialThread = shell.currentThread
                  newest = shell.messages[shell.messages.length - 1].id
                  otherThread = otherRow().model.threadId
                  click(shell.readerPane.toolbar.moreButton)
              } },
            { what: "Reply from thread menu", until: () => item("reply"), then: () => { initialAccount = actions.targets[0].accountId; click(item("reply")) } },
            { what: "reply targets newest message", until: () => shell.compose.replyState?.message === newest,
              then: () => {
                  shell.compose.replyEditor.editor.load("", "Keep my draft")
                  shell.compose.editRecipients(true, [{name:"Manual", email:"manual@example.com",invalid:false}], "cc")
                  shell.compose.closeReply()
              } },
            { what: "group header Reply all", until: () => !shell.compose.replying && button(card(), "Reply all")?.visible,
              then: () => click(button(card(), "Reply all")) },
            { what: "header replies to all on the selected message", until: () => shell.compose.replyState?.kind === "replyAll", then: () => {
                check(shell.compose.replyState.message === newest, "direct Reply all targets its message")
                check(shell.compose.replyEditor.editor.content().text === "Keep my draft" &&
                      shell.compose.replyState.recipients.some(r => r.email === "manual@example.com"), "mode change keeps the draft and manually added recipients")
                check(shell.compose.replyState.recipients.some(r => r.field === "cc" && r.name === "Omar Farouk"), "direct Reply all includes Omar")
                shell.compose.closeReply()
            } },
            { what: "message More", until: () => !shell.compose.replying && button(card(), "More actions"),
              then: () => click(button(card(), "More actions")) },
            { what: "message menu orders Reply all immediately after Reply", until: () => item("replyAll"), then: () => {
                check(actions.menu.itemAt(0) === item("reply") && actions.menu.itemAt(1) === item("replyAll"), "Reply all directly follows Reply")
            } },
            { what: "message details", until: () => item("details"), then: () => click(item("details")) },
            { what: "I closes details", until: () => !actions.menusOpen && shell.messageStack.detailsVisible(newest),
              then: () => { view.forceActiveFocus(); key(Qt.Key_I) } },
            { what: "message right click", until: () => !shell.messageStack.detailsVisible(newest),
              then: () => input.mouseClick(card(), card().width - 10, 12, Qt.RightButton, Qt.NoModifier, -1) },
            { what: "right click resolves the message", until: () => item("unreadFrom") && actions.messageTarget.id === newest,
              then: () => key(Qt.Key_Escape) },
            { what: "message keyboard menu", until: () => !actions.menu.visible,
              then: () => { button(card(), "More actions").forceActiveFocus(); key(Qt.Key_F10, Qt.ShiftModifier) } },
            { what: "message keyboard target", until: () => item("unreadFrom") && actions.menu.keyboardCurrent,
              then: () => { check(actions.messageTarget.id === newest, "message keyboard target"); key(Qt.Key_Escape) } },
            // A right-click in the mail page: the page's items first (Copy only with a selection).
            { what: "right click in the page", until: () => !actions.menu.visible && !!page(),
              then: () => input.mouseClick(page(), 40, 10, Qt.RightButton, Qt.NoModifier, -1) },
            { what: "the page's items", until: () => item("selectAll"), then: () => {
                check(actions.menu.itemAt(0) === item("selectAll") && !item("copy"), "Select all first, no Copy without a selection")
                check(!!item("reply") && actions.messageTarget.id === newest, "then the message's actions")
                click(item("selectAll"))
            } },
            { what: "right click on the selection", until: () => !actions.menu.visible,
              then: () => input.mouseClick(page(), 40, 10, Qt.RightButton, Qt.NoModifier, -1) },
            { what: "Copy for the selection", until: () => item("copy"), then: () => {
                check(actions.pageTarget.text.length > 0 && actions.menu.itemAt(0) === item("copy"), "Copy first, for the selected text")
                key(Qt.Key_Escape)
            } },
            { what: "row right click", until: () => !actions.menu.visible, then: () => click(row(otherThread), Qt.RightButton) },
            { what: "target row alone", until: () => item("select"), then: () => {
                check(actions.outlinedThread === otherThread && shell.currentThread === initialThread, "context click preserves open thread")
                otherMessage = actions.targets[0].newest
                click(item("reply"))
            } },
            { what: "reply to another row opens its message", until: () => shell.compose.sheet.visible && shell.compose.sheetState?.message === otherMessage,
              then: () => {
                  check(shell.currentThread === initialThread, "background reply leaves the reader alone")
                  shell.compose.sheet.close()
              } },
            { what: "right click to select", until: () => !shell.compose.sheet.visible,
              then: () => click(row(otherThread), Qt.RightButton) },
            { what: "select context row", until: () => item("select"), then: () => {
                click(item("select"))
            } },
            { what: "add current row to selection", until: () => actions.selected.includes(otherThread),
              then: () => input.mouseClick(row(initialThread), 20, row(initialThread).height / 2, Qt.LeftButton, Qt.ControlModifier, -1) },
            { what: "bulk context", until: () => actions.selected.length === 2, then: () => click(row(initialThread), Qt.RightButton) },
            { what: "mixed account selection", until: () => item("clear"), then: () => {
                check(actions.outlinedThread === initialThread, "outline follows the clicked selected row")
                check(!item("reply") && !item("move").enabled && !!item("move").reason, "bulk context eligibility")
                key(Qt.Key_Escape)
            } },
            { what: "selection palette", until: () => !actions.menu.visible, then: () => paletteKey() },
            { what: "palette actions match the selection", until: () => actions.paletteItems.some(i => i.id === "clear"), then: () => {
                check(actions.paletteItems.every(i => i.label && i.id !== "move" && i.id !== "reply"), "palette omits unavailable bulk actions")
                const box = commands.commandPalette
                check(box.prefix === "2 selected", "the palette acts on the selection, got " + box.prefix)
                check(box.groups.map(g => g.title).join() === "Actions,Mail,Folders", "the selection's actions first, got " + box.groups.map(g => g.title))
                check(box.items[box.activeIndex].id === box.groups[0].items[0].id, "the selection's first action is active")
                check(find(box.contentItem, c => c.visible && c.text === "Search" && c.kbd === "/"), "Mail's Search shows its key")
                for (const c of "clear selection") input.keyClickChar(c, Qt.NoModifier, -1)
                key(Qt.Key_Return)
            } },
            { what: "row keyboard menu", until: () => !actions.selected.length && !actions.menu.visible,
              then: () => { view.forceActiveFocus(); key(Qt.Key_F10, Qt.ShiftModifier) } },
            { what: "row keyboard focus", until: () => item("reply") && actions.menu.keyboardCurrent, then: () => {
                check(actions.menu.itemAt(actions.menu.currentIndex) === item("reply"), "first keyboard menu action")
                input.keyClickChar("R", Qt.ShiftModifier, -1)
            } },
            { what: "Shift R runs Reply all", until: () => shell.compose.replyState?.kind === "replyAll",
              then: () => { shell.compose.closeReply(); view.forceActiveFocus() } },
            { what: "toolbar Move", until: () => !actions.menu.visible, then: () => click(button(shell.readerPane.toolbar, "Move")) },
            { what: "picker", until: () => actions.picker.visible && actions.picker.items.length, then: () => {
                check(actions.picker.items.some(f => f.current), "checks source folder")
                key(Qt.Key_Escape)
            } },
            { what: "V opens Move", until: () => !actions.picker.visible, then: () => { view.forceActiveFocus(); key(Qt.Key_V) } },
            { what: "choose another folder", until: () => actions.picker.visible, then: () => {
                destination = actions.picker.items.find(f => f.label === "Legal").label
                for (const c of destination) input.keyClickChar(c.toLowerCase(), Qt.NoModifier, -1)
                key(Qt.Key_Return)
            } },
            { what: "Move removes the thread from Inbox", until: () => !actions.picker.visible && shell.currentThread !== initialThread && !row(initialThread),
              then: () => shell.go(initialAccount, "", destination) },
            { what: "moved thread appears in the destination", until: () => !!row(initialThread),
              then: () => paletteKey() },
            { what: "palette opens", until: () => find(overlay, c => c.Accessible.name === "Command palette"), then: () => key(Qt.Key_Escape) },
            // The toast would stay open past the end of the test.
            { what: "dismiss the toast", then: () => shell.toast.dismiss() },
            { what: "the toast is gone", until: () => !shell.toast.visible }
        ]
    }
}
