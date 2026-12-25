import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Compose windows, with real keys where a person uses keys:
// Ctrl Shift Enter pops the sheet out into a window with the same draft, which keeps saving there;
// a new message while the sheet holds one moves that one to a window too; a draft that is open in
// a window shows that window and never opens twice; the reply pops out the same way. Several
// windows, the sheet and the reply are open at once, each with its own draft. Text typed a moment
// before a workspace switch or a quit is saved in every window (the interrupted case). Esc closes
// a window and keeps its draft; Ctrl Enter sends from it, the window stays with its own "Sending"
// toast, and that toast's Undo opens the reply in the same window again.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var compose: shell.compose
    readonly property var sheet: compose.sheet
    readonly property var reply: compose.replyEditor
    readonly property var windows: compose.windows
    readonly property var drafts: JSON.parse(Composer.draftsJson || "[]")
    readonly property var outbox: JSON.parse(Composer.outboxJson)
    property string firstId
    property string secondId
    property string replyId
    property var first: null
    // The window that sent: it holds no composition, so it is not in `windows`.
    readonly property var sent: compose.windowPool.find(w => w.sentOutbox >= 0) ?? null

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }
    TestEvent { id: events }
    function key(k, modifiers = Qt.NoModifier) { events.keyClick(k, modifiers, -1) }
    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function text(editor) { return editor.getText(0, editor.length) }
    function draft(id) { return test.drafts.find(d => d.id === id) ?? null }
    function type(editor, words) { editor.insert(editor.length, words) }
    function find(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    // The saved draft `id` has `words` (its list snippet, whose spacing may differ).
    function saved(id, words) { return String(draft(id)?.snippet ?? "").replace(/\s/g, "").includes(words.replace(/\s/g, "")) }

    StepDriver {
        id: driver
        windows: test.windows
        timeout: 4000
        steps: [
            { what: "the first thread is open", until: () => shell.thread !== null && compose.message >= 0, then: () => key(Qt.Key_C) },
            { what: "C opens the sheet", until: () => sheet.opened, then: () => {
                test.firstId = compose.sheetState.draftId
                sheet.subject = "Window plan"
                sheet.recipientEditor.toInput.text = "lina@example.com"
                sheet.bodyEditor.forceActiveFocus()
                type(sheet.bodyEditor, "first")
                key(Qt.Key_Return, Qt.ControlModifier | Qt.ShiftModifier)
            } },
            { what: "Ctrl Shift Enter pops the sheet out into a window", until: () => windows.length === 1 && windows[0].visible && !sheet.visible, then: () => {
                const win = test.first = windows[0]
                check(compose.sheetState === null, "the sheet lets the composition go")
                check(win.state.draftId === test.firstId, "the window keeps the draft key")
                check(win.form.subject === "Window plan" && text(win.form.bodyEditor) === "first", "the window shows the subject and the text")
                check(win.form.recipientEditor.toInput.text === "lina@example.com", "an address being typed comes along")
                check(win.title === "Window plan", "the title is the subject: " + win.title)
                check(win.width === 720 && win.height === 640 && win.transientParent === null, "720 × 640, a top-level window")
                check(!win.form.canPopOut, "a window has no pop-out button")
                win.width = 1200
            } },
            { what: "the text uses the full width of a wide window", until: () => test.first.form.bodyEditor.width === test.first.form.width - 32 && test.first.form.width === 1200, then: () => test.first.width = 720 },
            { what: "the window is active", until: () => test.first.active, then: () => {
                const more = find(test.first.form, i => i.objectName === "composeMore")
                events.mouseClick(more, more.width / 2, more.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
            } },
            { what: "More opens its menu in the window", until: () => test.first.popups.bookingMenu()?.visibleMenu, then: () => {
                const menu = test.first.popups.bookingMenu()
                const open = menu.onMenu.visible ? menu.onMenu : menu.offMenu
                check(open.contentItem.Window.window === test.first, "the menu is in the compose window")
                key(Qt.Key_Escape)
            } },
            { what: "Esc closes the menu, not the window", until: () => !test.first.popups.bookingMenu().visibleMenu, then: () => {
                check(test.first.visible && windows.length === 1, "the window stays")
                test.first.form.subject = ""
                key(Qt.Key_Return, Qt.ControlModifier)
            } },
            { what: "a send with no subject asks in the window", until: () => test.first.popups.sendCheck.opened, then: () => {
                check(!compose.sendCheck.visible, "not in the main window")
                test.first.popups.sendCheck.reject()
            } },
            { what: "Go back keeps the message", until: () => !test.first.popups.sendCheck.visible, then: () => {
                check(test.outbox.length === 0 && windows.length === 1, "nothing sent")
                test.first.form.subject = "Window plan"
                type(test.first.form.bodyEditor, "-more")
            } },
            { what: "the window saves its draft under the same key", until: () => saved(test.firstId, "first-more"), then: () => {
                check(test.drafts.length === 1, "one draft, not a copy")
                compose.newMessage()
            } },
            { what: "a new message opens in the sheet beside the window", until: () => sheet.opened && compose.sheetState?.draftId !== test.firstId, then: () => {
                test.secondId = compose.sheetState.draftId
                check(windows.length === 1, "the window stays")
                sheet.bodyEditor.forceActiveFocus()
                type(sheet.bodyEditor, "second")
                // The tray's Compose while the sheet holds a message.
                compose.newMessage()
            } },
            { what: "the sheet's message moves to a window of its own", until: () => windows.length === 2 && windows[1].visible && compose.sheetState && compose.sheetState.draftId !== test.secondId, then: () => {
                check(windows[1].state.draftId === test.secondId && text(windows[1].form.bodyEditor) === "second", "the second message is in the second window")
                check(text(sheet.bodyEditor) === "" && sheet.opened, "the sheet shows the new, empty message")
                check(windows[0] === test.first && text(test.first.form.bodyEditor) === "first-more", "the first window keeps its own text: " + JSON.stringify(text(test.first.form.bodyEditor)))
                sheet.close()
            } },
            { what: "the empty sheet closes", until: () => !sheet.visible, then: () => test.Window.window.requestActivate() },
            { what: "the main window is active", until: () => test.Window.window.active, then: () => compose.resumeDraft(test.firstId) },
            // The draft store answers later: wait for a second copy that must not come.
            { what: "opening a draft open in a window shows that window", until: () => test.first.active && driver.waited >= 400, then: () => {
                check(windows.length === 2 && !sheet.visible && compose.sheetState === null, "no second copy")
                test.Window.window.requestActivate()
            } },
            { what: "the main window is active again", until: () => test.Window.window.active, then: () => compose.reply(false) },
            { what: "R opens the reply", until: () => compose.replying && reply.editor.activeFocus, then: () => {
                test.replyId = compose.replyState.draftId
                check(reply.editor.width === reply.width && reply.width > 560, "the reply's text uses the full width of its box: " + reply.editor.width + " of " + reply.width)
                type(reply.editor, "reply text")
                key(Qt.Key_Return, Qt.ControlModifier | Qt.ShiftModifier)
            } },
            { what: "Ctrl Shift Enter pops the reply out", until: () => windows.length === 3 && windows[2].visible && !compose.replying, then: () => {
                const win = windows[2]
                check(win.state.draftId === test.replyId && win.state.kind === "reply", "the reply keeps its draft key and kind")
                check(text(win.form.bodyEditor).startsWith("reply text") && win.state.recipients.length > 0, "with its text and recipients")
                check(win.title === win.state.subject && win.title !== "", "its title is the reply's subject")
            } },
            { what: "the reader shows no reply line for a draft open in a window", until: () => !!draft(test.replyId), then: () => {
                check(compose.replyLine === null, "no draft line under the message")
                compose.open("reply", compose.replyMessage >= 0 ? compose.replyMessage : windows[2].state.message)
            } },
            { what: "R on that message shows its window", until: () => windows[2].active, then: () => {
                check(windows.length === 3 && !compose.replying, "the reply did not open twice")
                // The interrupted case: typed now, a workspace switch at once.
                type(test.first.form.bodyEditor, "-moved")
                type(windows[1].form.bodyEditor, "-moved")
                check(compose.suspendWorkspace(), "the workspace can switch")
                check(windows.every(w => !w.writer.dirty && !w.writer.running), "the switch saved every window at once")
                compose.restoreWorkspace()
            } },
            { what: "a workspace switch saves every window", until: () => saved(test.firstId, "more-moved") && saved(test.secondId, "second-moved"), then: () => {
                type(test.first.form.bodyEditor, "-quit")
                type(windows[1].form.bodyEditor, "-quit")
                type(windows[2].form.bodyEditor, "-quit")
                check(compose.mayQuit(), "with nothing in the Outbox, Hyperbox may quit")
                check(windows.every(w => !w.writer.dirty && !w.writer.running), "the quit saved every window at once")
            } },
            { what: "a quit saves every window", until: () => saved(test.firstId, "moved-quit") && saved(test.secondId, "moved-quit") && saved(test.replyId, "reply text-quit"), then: () => {
                windows[1].requestActivate()
            } },
            { what: "the second window is active", until: () => windows[1].active, then: () => key(Qt.Key_Escape) },
            { what: "Esc closes the window and keeps the draft", until: () => windows.length === 2 && compose.toast.visible && compose.toast.action === "Open", then: () => {
                check(!windows.some(w => w.state.draftId === test.secondId), "the window let it go")
                check(!!draft(test.secondId), "the draft stays")
                windows[1].requestActivate()
            } },
            { what: "the reply window is active", until: () => windows[1].active && windows[1].state.draftId === test.replyId, then: () => key(Qt.Key_Return, Qt.ControlModifier) },
            { what: "Ctrl Enter sends from the window, which shows its toast", until: () => test.outbox.length === 1 && windows.length === 1 && !!test.sent?.toast.opened, then: () => {
                const win = test.sent
                check(win.visible && !win.form.enabled && win.sentOutbox === test.outbox[0].id, "the window stays, disabled, with the sent message")
                check(win.toast.message.startsWith("Sending") && win.toast.action === "Undo", "it says Sending with Undo: " + win.toast.message)
                check(!compose.toast.visible || compose.toast.action !== "Undo", "the main window shows no Sending toast")
                const undo = find(win.toast.contentItem, i => i.text === "Undo" && i.clicked !== undefined)
                events.mouseClick(undo, undo.width / 2, undo.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
            } },
            // The toast fades out after Undo: wait for it to go (on a loaded runner the fade outlasts
            // the outbox change).
            { what: "Undo in the window's toast opens the reply there again", until: () => windows.length === 2 && windows[1].visible && test.outbox.length === 0 && !windows[1].toast.visible, then: () => {
                check(windows[1].form.enabled && compose.windowPool.every(w => w.sentOutbox < 0), "the form is back")
                check(windows[1].state.draftId === test.replyId && text(windows[1].form.bodyEditor).startsWith("reply text-quit"), "the same draft with its text: " + JSON.stringify(text(windows[1].form.bodyEditor)))
                for (const win of windows.slice()) win.closeRequested()
            } },
            { what: "the windows close", until: () => windows.length === 0 && compose.windowPool.every(w => !w.visible), then: () => compose.toast.dismiss() },
            { what: "the toast is closed", until: () => !compose.toast.visible },
        ]
    }
}
