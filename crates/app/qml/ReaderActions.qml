import QtCore
import QtQuick
import QtQuick.Dialogs
import Hyperbox
import Hyperbox.Ui

// Thread actions address the row that opened the menu. Reading its metadata never opens it
// in the reader. Message actions keep their own message ID, including on collapsed cards.
Item {
    id: actions
    required property var shell
    required property var stack
    // The actions of a thread's own window (ReaderWindow): no list there to select in, and no
    // second window.
    property bool windowed: false
    readonly property bool inDrafts: !windowed && shell.draftsView
    // Archive, Delete, a move or a spam mark took these threads from where they were.
    signal moved(var ids)
    readonly property alias menu: menu
    readonly property alias picker: picker
    readonly property alias pdfDialog: pdfDialog
    readonly property alias foreverDialog: foreverDialog
    readonly property bool menusOpen: menu.visible || picker.visible || foreverDialog.visible
    readonly property real outlinedThread: menu.visible && !messageTarget && !fromBar && menuDraft === "" ? menuThread : -1
    // The checked threads, in check order (ThreadListModel selection).
    readonly property var selected: shell.selection.ids ?? []
    // A whole folder is selected (WholeSelection.qml): `selected` has only some of its threads.
    readonly property var wholeSelection: windowed ? null : shell.wholeSelection
    readonly property var whole: wholeSelection?.whole ?? null
    // The open menu, the picker and their action are for the whole folder.
    property bool forWhole: false
    function inSelection(id) { return whole ? shell.threads.isChecked(id) : selected.includes(id) }
    // The checked drafts are what the keys, the palette and the bar act on. A draft is not a
    // thread: only Delete, which discards them, and Clear selection apply.
    readonly property bool onDrafts: inDrafts && shell.selecting && !shell.readerPaged
    // The Drafts row whose menu is open (DraftListModel entryKey).
    property string menuDraft: ""
    readonly property string outlinedDraft: menu.visible && !fromBar ? menuDraft : ""
    // The open menu is the selection menu of the ActionBar's More button.
    property bool fromBar: false
    // The open menu and its action are for one thread, whatever is checked (the reader's toolbar).
    property bool alone: false
    // The path of the open menu, for the counts (docs/adr/0026).
    property string menuVia: "context_menu"
    property var current: null
    property var paletteItems: []
    property var pending: null
    // The threads that the actions are for, as MailService.requestThreadMenu gives each one.
    property var targets: []
    // The same for the threads of a selection: { ids, facts, rows }. `facts` is what is true of all
    // of them (MailService.requestSelectionMenu), with the names of one thread's facts, and `rows`
    // the text with the facts of each one, for the actions that need it (rowsOf).
    property var many: null
    property var messageTarget: null
    // A right-click in a mail page: its selection, its link and selectAll() (HtmlBody).
    property var pageTarget: null
    property real messageThread: -1
    property real menuThread: -1

    // A command that runs whichever of its two actions the threads offer (the keys and the swipes).
    readonly property var eitherOf: ({ archiveKey: ["archive", "inbox"], delete: ["delete", "deleteForever"], starKey: ["star", "unstar"], readKey: ["read", "unread"] })
    function action(id, label, icon, kbd = "", reason = "", danger = false) {
        return {id, label, icon, kbd, reason, danger}
    }
    // `forwardReason`: why Forward is disabled ("" when it works). R is the default reply
    // (Settings › Compose), Shift R the other one; `list`: the message came through a mailing
    // list. Forward as attachment sends the message as the server has it, so it needs the network.
    function replies(all, forwardReason = "", list = false) {
        const allFirst = all && shell.compose.defaultReplyAll
        const entries = [action("reply", qsTr("Reply"), "reply", Keymap.hint(allFirst ? "mail.replyAll" : "mail.reply"))]
        if (all) entries.push(action("replyAll", qsTr("Reply all"), "reply-all", Keymap.hint(allFirst ? "mail.reply" : "mail.replyAll")))
        if (list) entries.push(action("replyList", qsTr("Reply to list"), "people", Keymap.hint("mail.replyList")))
        entries.push(action("forward", qsTr("Forward"), "forward", Keymap.hint("mail.forward"), forwardReason))
        entries.push(action("forwardAttached", qsTr("Forward as attachment"), "paperclip", "",
                            shell.compose.offline ? qsTr("Connect to the internet to forward this message as an attachment.") : ""))
        return entries
    }
    function fromSender(name, address) {
        return action("fromSender", qsTr("All mail from %1").arg(Format.firstName(name) || address), "search")
    }
    function openWindow() { return action("openWindow", qsTr("Open in new window"), "external") }
    // Why Archive is off: the folder the person chose left the server, or the account has none.
    // Both point to the choice in Settings › Accounts.
    function archiveReason(c) {
        if (!c.canArchive && c.archiveGone) return qsTr("The archive folder you chose is not on the server. Choose another in Settings › Accounts.")
        if (!c.canArchive) return qsTr("This account has no Archive folder. Choose one in Settings › Accounts.")
        return ""
    }
    // The folders of a thread that "Delete forever" empties of its messages (Trash, Spam, or one in
    // Trash: menu_actions.rs says which): those of the open mailbox. A search finds the thread, not a folder, so there each message has to be in
    // one of them and nowhere else.
    function binsOf(c) {
        const bins = c.bins ?? []
        if (shell.folderId >= 0) return bins.filter(b => b.id === shell.folderId)
        if (shell.threads.searching) return c.onlyInBins ? bins : []
        return bins.filter(b => b.role === shell.mailbox)
    }
    // Why "Delete forever" is off: the copy at the provider goes with it, and nothing can come back.
    function offlineReason(addresses) {
        const offline = JSON.parse(MailService.offlineJson || "[]")
        return addresses.some(a => offline.includes(a)) ? qsTr("Connect to the internet to delete forever.") : ""
    }
    // Delete, or "Delete forever" where each of the threads has mail that it can take. In a search
    // these are the threads with no other mail.
    function deletion(c) {
        if (shell.threads.searching && shell.folderId < 0 ? c.onlyInBins : binsOf(c).length > 0)
            return action("deleteForever", qsTr("Delete forever"), "trash", Keymap.hint("mail.delete"), offlineReason(c.accountAddresses ?? [c.accountAddress]), true)
        return c.canDelete ? action("delete", qsTr("Delete"), "trash", Keymap.hint("mail.delete"), "", true) : null
    }
    // What the bar's Delete does with the checked threads. A search has to ask about each of them.
    readonly property bool checkedForever: shell.threads.searching && shell.folderId < 0
        ? selected.length > 0 && selected.every(id => searchBins[id] === true)
        : shell.folderId < 0 ? ["trash", "spam"].includes(shell.mailbox) : shell.folderRow?.inTrash === true
    property var searchBins: ({})
    readonly property var askedBins: shell.threads.searching && shell.folderId < 0 && !windowed ? selected : []
    onAskedBinsChanged: {
        const known = {}, unknown = []
        for (const id of askedBins) {
            if (searchBins[id] === undefined) unknown.push(id)
            known[id] = searchBins[id] ?? null
        }
        searchBins = known
        if (unknown.length) MailService.requestOnlyInBins(JSON.stringify(unknown))
    }
    // The verification code the thread's row shows, or "".
    function codeOf(c) { return windowed || inDrafts ? "" : shell.threads.codeOf(c.id) }
    // The menu of one thread, or of the `count` threads of a selection (`bulk`): `c` is then what is
    // true of all of them.
    function threadItems(c, count = 1, bulk = false) {
        const entries = bulk ? [{title: qsTr("%n selected", "", count)}] : replies(c.canReplyAll, "", c.canReplyList).concat([{separator:true}])
        if (!bulk && codeOf(c) !== "") entries.unshift(action("copyCode", qsTr("Copy code"), "copy"), {separator:true})
        const gone = deletion(c)
        const moveReason = c.accountId < 0 ? qsTr("Pick threads from one account to move them.") : ""
        entries.push(c.inInbox
            ? action("archive", qsTr("Archive"), "archive", Keymap.hint("mail.archive"), archiveReason(c))
            : action("inbox", qsTr("Move to Inbox"), "inbox", Keymap.hint("mail.archive"), c.inboxId < 0 ? qsTr("This account has no Inbox folder.") : ""))
        entries.push(action("move", qsTr("Move to folder…"), "move", Keymap.hint("mail.move"), moveReason))
        if (c.canAdd) entries.push(action("add", qsTr("Add to folder…"), "plus"))
        entries.push(c.starred ? action("unstar", qsTr("Unstar"), "star-fill", Keymap.hint("mail.star")) : action("star", qsTr("Star"), "star", Keymap.hint("mail.star")))
        entries.push(c.unread ? action("read", qsTr("Mark as read"), "mark-read", Keymap.hint("mail.toggleRead")) : action("unread", qsTr("Mark as unread"), "mark-unread", Keymap.hint("mail.toggleRead")))
        if (bulk) {
            if (count === 1) entries.push(openWindow())
            // The selection menu (artboard MenuSelection): Clear selection, then Delete. Select
            // unread replaces the selection.
            if (shell.canSelectUnread) entries.push(action("selectUnread", qsTr("Select unread"), "check-square"))
            entries.push(action("clear", qsTr("Clear selection"), "x", "Esc"))
            if (gone) entries.push({separator:true}, gone)
            return entries
        } else {
            entries.push({separator:true})
            if (!windowed) entries.push(openWindow())
            if (c.fromAddress) entries.push(fromSender(c.fromName, c.fromAddress))
            entries.push(action("savePdf", qsTr("Save as PDF"), "download"))
            // In Drafts the list's rows are drafts, so the open thread is not one of them.
            if (!windowed && !inDrafts) entries.push(action("select", qsTr("Select"), "check-square", Keymap.hint("mail.select")))
        }
        entries.push({separator:true})
        entries.push(c.inSpam
            ? action("notSpam", qsTr("Not spam"), "inbox", "", c.inboxId < 0 ? qsTr("This account has no Inbox folder.") : "")
            // Plain text: spam can be undone ("Not spam"), so only Delete is red (artboard MenuThread).
            : action("spam", qsTr("Mark as spam"), "spam", "", c.spamId < 0 ? qsTr("This account has no Spam folder.") : ""))
        // In Drafts the row is the draft: nothing here deletes the thread it answers.
        if (inDrafts) {
            if (shell.threadHasDraft) entries.push(action("discardDraft", qsTr("Discard draft"), "trash", Keymap.hint("mail.delete"), "", true))
            return entries
        }
        if (gone) entries.push(gone)
        return entries
    }
    // The menu of a whole folder: `c` is what is true of the loaded threads, and so are the marks. The
    // server has one folder for all of the mail, so it says what Archive does.
    function wholeItems(c) {
        const off = wholeSelection.blocked, gone = deletion(c)
        const entries = [{title: qsTr("%1 selected").arg(whole.count.toLocaleString(Format.locale, "f", 0))}]
        entries.push(shell.mailbox === "inbox" && shell.folderId < 0
            ? action("archive", qsTr("Archive"), "archive", Keymap.hint("mail.archive"), off || archiveReason(c))
            : action("inbox", qsTr("Move to Inbox"), "inbox", Keymap.hint("mail.archive"), off || (c.inboxId < 0 ? qsTr("This account has no Inbox folder.") : "")))
        entries.push(action("move", qsTr("Move to folder…"), "move", Keymap.hint("mail.move"),
                            off || (whole.accounts.length > 1 ? qsTr("Pick threads from one account to move them.") : "")))
        if (c.canAdd) entries.push(action("add", qsTr("Add to folder…"), "plus", "", qsTr("Pick threads in view to add them to a folder.")))
        entries.push(shell.selection.starred ? action("unstar", qsTr("Unstar"), "star-fill", Keymap.hint("mail.star"), off)
                                             : action("star", qsTr("Star"), "star", Keymap.hint("mail.star"), off))
        entries.push(shell.selection.unread ? action("read", qsTr("Mark as read"), "mark-read", Keymap.hint("mail.toggleRead"), off)
                                            : action("unread", qsTr("Mark as unread"), "mark-unread", Keymap.hint("mail.toggleRead"), off))
        if (shell.canSelectUnread) entries.push(action("selectUnread", qsTr("Select unread"), "check-square"))
        entries.push(action("clear", qsTr("Clear selection"), "x", "Esc"))
        if (gone) entries.push({separator:true}, Object.assign(gone, { reason: off || gone.reason }))
        return entries
    }
    // A label stays on mail that moves, and some servers keep sent mail in Sent: those rows go only
    // when the store has the move.
    function moveWhole(c, folder, name, picked) {
        const stays = shell.mailbox === "sent" || c.folders.some(f => f.label && f.id === shell.folderId)
        wholeSelection.run("move", { folder, name, stays, picked })
    }
    function runWhole(id, c, via) {
        if (["read", "unread"].includes(id) && inSelection(shell.currentThread)) shell.stopAutoRead(shell.currentThread)
        switch (id) {
        case "inbox": moveWhole(c, c.inboxId, qsTr("Inbox"), false); return
        case "move": picker.show([], c, true, [wholeSelection.row.reads.folders[0]], shell.recentFolders.of(c.accountId)); return
        case "delete": wholeSelection.run("trash"); return
        case "deleteForever": wholeSelection.askForever(via); return
        default: wholeSelection.run(id)
        }
    }
    // The menu of the checked drafts, and of one draft's row.
    function draftSelectionItems(open = false) {
        const n = shell.checks.checkedCount
        return [{title: qsTr("%n selected", "", n)}].concat(open && n === 1 ? [action("openDraft", qsTr("Open"), "pencil", Keymap.hint("mail.open"))] : [])
            .concat([action("clear", qsTr("Clear selection"), "x", "Esc"), {separator:true},
                     action("discardDrafts", n === 1 ? qsTr("Discard draft") : qsTr("Discard drafts"), "trash", Keymap.hint("mail.delete"), "", true)])
    }
    function showDraft(row, anchor, x, y, keyboard) {
        const items = shell.checks.marks.has(row.entryKey) ? draftSelectionItems(true)
            : [action("openDraft", qsTr("Open"), "pencil", Keymap.hint("mail.open")),
               action("selectDraft", qsTr("Select"), "check-square", Keymap.hint("mail.select")), {separator:true},
               action("discardRow", qsTr("Discard draft"), "trash", Keymap.hint("mail.delete"), "", true)]
        showDraftItems(items, row.entryKey, anchor.mapToItem(actions, x, y), keyboard, "context_menu")
    }
    function showDraftItems(items, key, point, keyboard, via) {
        pending = null
        messageTarget = null
        targets = []
        many = null
        forWhole = false
        menuDraft = key
        fromBar = via === "selection_bar"
        menuVia = via
        show(items, point, keyboard, fromBar)
    }
    // The page's part of a right-click in a mail: Copy for a selection, Copy link address on a
    // link, Select all; then the message's actions.
    function pageItems(page) {
        if (!page) return []
        const entries = []
        if (page.text) entries.push(action("copy", qsTr("Copy"), "copy", "Ctrl C"))
        if (page.link) entries.push(action("copyLink", qsTr("Copy link address"), "link"))
        entries.push(action("selectAll", qsTr("Select all"), "", "Ctrl A"))
        return entries.concat([{separator:true}])
    }
    function messageItems(m) {
        const entries = replies(m.can_reply_all, stack.forwardBlocked(m.id), m.can_reply_list)
        entries.push({separator:true}, action("unreadFrom", qsTr("Mark as unread from here"), "mark-unread"))
        if (m.sender.email) entries.push(fromSender(m.sender.name, m.sender.email))
        entries.push({separator:true},
                     action("details", stack.detailsVisible(m.id) ? qsTr("Hide details") : qsTr("Show details"), "info", Keymap.hint("mail.details")))
        // Only a mail with a design of its own: a plain-text page always has the card's colors
        // (docs/adr/0015), and a formatted mail that paints no ground reads in the theme too.
        if (m.html && !m.plain && stack.reader?.hasDesign(m.id))
            entries.push(action("mailColors", stack.themedFor(m.id) ? qsTr("Show as sent") : qsTr("Match theme"), "image"))
        entries.push(action("savePdf", qsTr("Save as PDF"), "download"))
        if (m.id > 0) entries.push(action("viewOriginal", qsTr("View original"), "code", Keymap.hint("mail.viewOriginal")))
        if (m.message_id) entries.push(action("copyId", qsTr("Copy message ID"), "copy"))
        return entries
    }
    // Save as PDF: the thread, or one of its messages, with the reader's look and image rule.
    function savePdf(thread, message, subject) {
        if (thread < 0 || !stack.reader) return
        const folder = StandardPaths.writableLocation(StandardPaths.DownloadLocation)
        pdfDialog.request = { thread, message, look: stack.look, font: Theme.text.body.font.family,
                              size: Theme.text.body.font.pixelSize, blockRemote: stack.blockRemoteImages,
                              allowed: stack.imagesFrom, once: Object.keys(stack.loadOnce).filter(id => stack.loadOnce[id]).map(Number) }
        pdfDialog.currentFolder = folder
        pdfDialog.selectedFile = stack.reader.pdfSuggestedFileUrl(folder, subject)
        pdfDialog.open()
    }
    function toggleSelection(id) {
        if (id >= 0) shell.threads.toggleChecked(shell.threads.rowOf(id))
    }
    function refreshCurrent() {
        if (current?.id !== shell.currentThread) current = null
        if (shell.currentThread >= 0) MailService.requestThreadMenu(shell.currentThread)
    }
    function dismiss() {
        pending = null
        menu.close()
        picker.close()
    }
    // `bulk`: act on the selection whatever `id` is (the bar, its keys, the palette).
    // `alone`: act on `id` only, also while it is checked.
    // `via`: the path the person took, for the usage count ("shortcut", "toolbar", "palette", "row_swipe"…).
    function request(id, kind, anchor, x, y, keyboard, command, bulk = false, above = false, via = "shortcut", alone = false) {
        // At once: the answer about the thread could come after another mailbox opened.
        if (command === "delete" && inDrafts) {
            shell.discardDraft(via)
            return
        }
        if (id < 0) return
        const checked = !alone && (bulk || inSelection(id))
        const ids = checked ? selected.slice() : [id]
        // A selection is one question, whatever its size.
        const question = ids.length > 1 ? MailService.requestSelectionMenu(JSON.stringify(ids)) : -1
        pending = { id, ids, question, kind, point: anchor ? anchor.mapToItem(actions, x, y) : Qt.point(0, 0),
                    keyboard, command, above, via, alone, checked, whole: checked && whole !== null }
        if (question < 0) MailService.requestThreadMenu(ids[0])
    }
    function showThread(id, anchor, x, y, keyboard, via = "context_menu") {
        request(id, "menu", anchor, x, y, keyboard, "", false, false, via)
    }
    // The keys and the palette act on the selection, but on the thread itself where it is the page.
    readonly property bool onSelection: selected.length > 0 && !shell.readerPaged
    // The thread an action without a target acts on: the last checked one stands for the selection.
    readonly property real target: onSelection ? selected[selected.length - 1] : shell.currentThread
    function preparePalette() {
        dismiss()
        paletteItems = onDrafts ? draftSelectionItems().filter(item => item.id) : []
        if (onDrafts) return
        request(target, "palette", null, 0, 0, false, "", onSelection, false, "palette", !onSelection)
    }
    function runCurrent(id, via = "shortcut") {
        if (via === "shortcut" && (onSelection || onDrafts) && shell.pageJustLeft) return
        if (onDrafts) {
            if (id === "delete" || id === "discardDrafts") shell.discardChecked()
            else if (id === "clear") shell.checks.clearChecked()
            return
        }
        request(target, "action", null, 0, 0, false, id, onSelection, false, via, !onSelection)
    }
    // The reader's toolbar: the thread it shows, never the selection.
    function runOpen(thread, id) { request(thread, "action", null, 0, 0, false, id, false, false, "toolbar", true) }
    function showOpen(thread, button) { request(thread, "menu", button, 0, button.height, false, "", false, false, "toolbar", true) }
    // The ActionBar's More: the selection menu above the bar, at its right edge.
    function showSelection(bar) {
        if (onDrafts) {
            showDraftItems(draftSelectionItems(), "", bar.mapToItem(actions, bar.width, 0), false, "selection_bar")
            return
        }
        request(target, "menu", bar, bar.width, 0, false, "", true, true, "selection_bar")
    }
    Connections {
        target: MailService
        function onThreadMenuReady(id, json) {
            const value = JSON.parse(json)
            const row = value ? Object.assign({}, value, {id}) : null
            if (id === actions.shell.currentThread) actions.current = row
            const req = actions.pending
            if (req && req.question < 0 && req.ids[0] === id) actions.answer(req, row, null)
        }
        function onSelectionMenuReady(question, json, rows) {
            const req = actions.pending, facts = JSON.parse(json)
            if (req && req.question === question) actions.answer(req, facts, { ids: req.ids, facts, rows })
        }
        function onOnlyInBinsReady(json) {
            const known = Object.assign({}, actions.searchBins), answer = JSON.parse(json) ?? {}
            for (const id in answer)
                if (known[id] !== undefined) known[id] = answer[id]
            actions.searchBins = known
        }
    }
    // The answer to a question of request(): `c` is null when the threads are gone.
    function answer(req, c, selection) {
        pending = null
        // The person cleared the selection, or selected the whole folder, after the question.
        if (!c || req.checked && req.whole !== (whole !== null)) return
        const items = req.whole ? wholeItems(c) : threadItems(c, c.count, !req.alone && (selection !== null || selected.includes(req.id)))
        if (req.kind === "palette") {
            paletteItems = items.filter(item => item.id && !item.reason && item.id !== "openWindow")
            return
        }
        messageTarget = null
        menuDraft = ""
        targets = selection ? [] : [c]
        many = selection
        forWhole = req.whole
        alone = req.alone
        if (req.kind === "menu") {
            menuThread = req.id
            fromBar = req.above
            menuVia = req.via
            show(items, req.point, req.keyboard, req.above)
        } else {
            const match = items.find(a => a.id === req.command || (eitherOf[req.command] ?? []).includes(a.id))
            if (match?.reason) shell.refuse(match)
            else if (match) run(match.id, req.via)
        }
    }
    // The facts of each target. A selection reads its text only here, for the actions that need it.
    function rowsOf() {
        if (!many) return targets
        const { accounts, rows } = JSON.parse(many.rows)
        return rows.map(row => Object.assign({}, accounts[row.accountId], row))
    }
    function showMessage(m, anchor, x, y, keyboard, page) {
        pending = null
        fromBar = false
        menuVia = "context_menu"
        messageTarget = m
        menuDraft = ""
        pageTarget = page
        messageThread = shell.currentThread
        targets = []
        many = null
        forWhole = false
        show(pageItems(page).concat(messageItems(m)), anchor.mapToItem(actions, x, y), keyboard)
    }
    function show(items, point, keyboard, above = false) {
        while (menu.count) menu.removeItem(menu.itemAt(menu.count - 1))
        for (const entry of items) {
            const item = entry.separator ? divider.createObject(menu.contentItem)
                : entry.title ? heading.createObject(menu.contentItem, {text: entry.title})
                : choice.createObject(menu.contentItem, {entry})
            menu.addItem(item)
        }
        menu.popup(actions, point.x, point.y)
        if (above) {
            menu.x = point.x - menu.width
            menu.y = point.y - menu.height - Theme.space2
        }
        if (keyboard && menu.navigable().length) menu.makeCurrent(menu.navigable()[0])
    }
    // The folder that the person looks at, or -1 where the list is not one folder: the engine then
    // finds what each message leaves. A search in an open folder lists only that folder. A label is
    // no such folder: mail moves out of its real folder and keeps the label.
    function viewFolder(c) {
        const holds = f => c.in.includes(f.id)
        if (c.folders.some(f => f.label && f.id === shell.folderId)) return -1
        // The reader can keep a thread that left the open folder (KeptThread).
        if (shell.folderId >= 0) return c.in.includes(shell.folderId) ? shell.folderId : -1
        if (shell.threads.searching) return -1
        if (shell.mailbox === "archive") return shell.scope < 0 ? -1 : c.archiveId
        return c.folders.find(f => f.role === shell.mailbox && holds(f))?.id ?? -1
    }
    // Whether the thread leaves the list on screen: only then its row goes at once.
    function leaves(c, to, from) {
        if (windowed || from !== viewFolder(c)) return false
        if (from >= 0) return from !== to
        // An Archive that is not one folder lists the mail outside these.
        return shell.mailbox === "archive" && !shell.threads.searching && [c.inboxId, c.spamId, c.trashId].includes(to)
    }
    // A move, for the list's moveThreads. The person can open another folder before it runs, so it
    // holds the one on screen now.
    // A move to the folder on screen brings the rest of the thread there.
    function move(c, to, from = viewFolder(c)) { return { id: c.id, to, from: from === to ? -1 : from, leaves: leaves(c, to, from) } }
    // The folders where a move of these threads changes nothing: they hold all that would move.
    function presentIn(rows) {
        const common = lists => lists.length === 0 ? [] : lists.reduce((all, list) => all.filter(id => list.includes(id)))
        return common(rows.map(c => {
            const from = viewFolder(c)
            const held = messages => common(messages.map(m => m.in))
            const newest = c.mail.filter(m => m.first)
            const here = c.mail.filter(m => m.in.includes(from))
            const places = held(here.length > 0 ? here : newest).filter(id => id !== from)
            return held(newest).includes(from) ? places.concat(from) : places
        }))
    }
    // `name`: the new folder's. `bulk`: the moves are the selection's, so its rows leave together.
    function runMoves(moves, name, bulk) {
        if (bulk) { shell.removeTogether(moves, "move", { name }); return }
        shell.threads.moveThreads(JSON.stringify(moves), name)
        moved(moves.map(m => m.id))
    }
    // The remove button of `folder` in the head of the reader (view.rs, Chip).
    function leaveFolder(thread, folder) {
        const open = !windowed && (shell.folderId >= 0 ? shell.folderId === folder.id
            : !shell.threads.searching && folder.role !== "" && folder.role === shell.mailbox && (folder.role !== "archive" || shell.scope >= 0))
        if (open) shell.keepOpen(thread)
        // `name` is the own name, or the whole path when another folder has that name.
        const last = folder.path[folder.path.length - 1]
        const name = folder.name !== last && folder.path.length > 3 ? [folder.path[0], "…", last].join(" › ") : folder.name
        file([thread], shell.thread.account.id, folder.id, name, false, open)
    }
    function file(threads, account, folder, name, added, leaves = false) {
        shell.threads.fileThreads(JSON.stringify({ threads, account, folder, name, added, leaves }))
    }
    // The action is the selection's: its rows leave together.
    function onChecked(ids) {
        if (alone || selected.length === 0) return false
        const checked = new Set(selected)
        return ids.every(id => checked.has(id))
    }
    // The usage count of each action (docs/adr/0026); the others count nothing.
    readonly property var features: ({reply: "reply", replyAll: "reply_all", replyList: "reply_all", forward: "forward",
        forwardAttached: "forward", archive: "archive", delete: "delete", inbox: "move", move: "move", add: "move", spam: "spam",
        notSpam: "spam", star: "star", unstar: "star", read: "mark_read", unread: "mark_read", fromSender: "search"})
    function run(id, via = "context_menu") {
        const m = messageTarget, c = many ? many.facts : targets[0], ids = many ? many.ids : targets.map(row => row.id)
        if (m && messageThread !== shell.currentThread) return
        if (forWhole && !["clear", "selectUnread"].includes(id)) {
            if (features[id]) Analytics.count(features[id], via)
            return runWhole(id, c, via)
        }
        // An action uses the thread; a menu that closes with no choice does not.
        if (m || ids.includes(shell.currentThread)) shell.readerUsed()
        if (features[id]) Analytics.count(features[id], via)
        switch (id) {
        case "reply": case "replyAll": case "replyList": case "forward": shell.compose.open(id, m ? m.id : c.newest); return
        case "forwardAttached": shell.compose.forwardAsAttachment(m ? m.id : c.newest); return
        case "mailColors": stack.toggleMailColors(m.id); return
        case "details": stack.toggleDetails(m.id); return
        case "savePdf": savePdf(m ? messageThread : c.id, m ? m.id : -1, m ? shell.thread?.subject ?? "" : c.subject); return
        case "viewOriginal": stack.originalRequested(m.id); return
        case "copyId": stack.copyMessageId(m.id); return
        case "copy": stack.copyText(pageTarget.text); return
        case "copyLink": stack.copyText(pageTarget.link); return
        case "selectAll": pageTarget.selectAll(); return
        case "unreadFrom": shell.stopAutoRead(messageThread); MailService.markUnreadFrom(messageThread, m.id); return
        case "fromSender": shell.searchSender(m ? m.sender.email : c.fromAddress); return
        case "move": {
            const rows = rowsOf()
            picker.show(rows, c, onChecked(ids), presentIn(rows), shell.recentFolders.of(c.accountId))
            return
        }
        case "add": picker.show(rowsOf(), c, onChecked(ids), c.filed, shell.recentFolders.of(c.accountId), true); return
        case "inbox": runMoves(rowsOf().map(row => move(row, row.inboxId)), qsTr("Inbox"), onChecked(ids)); return
        case "spam": runMoves(rowsOf().map(row => move(row, row.spamId)), qsTr("Spam"), onChecked(ids)); return
        case "notSpam": runMoves(rowsOf().map(row => move(row, row.inboxId, row.spamId)), qsTr("Inbox"), onChecked(ids)); return
        case "openWindow": shell.openThreadWindow(c.id); return
        case "deleteForever": foreverDialog.ask(rowsOf(), onChecked(ids), via); return
        case "copyCode": {
            // The code can expire while the menu is open.
            const code = codeOf(c)
            if (code === "") return
            stack.copyText(code)
            stack.copied(qsTr("Code copied"))
            return
        }
        case "select": toggleSelection(c.id); return
        case "selectUnread": shell.selectUnread(); return
        case "clear": shell.checks.clearChecked(); return
        case "openDraft": shell.openDraftRow(menuDraft); return
        case "selectDraft": shell.checks.toggleChecked(shell.checks.rowOf(menuDraft)); return
        case "discardRow": shell.discardDraftRow(menuDraft); return
        case "discardDrafts": shell.discardChecked(); return
        case "discardDraft": shell.discardDraft(via); return
        }
        if (["star", "unstar", "read", "unread"].includes(id)) {
            // The person chose the read state, so the open thread keeps it.
            if (["read", "unread"].includes(id)) shell.stopAutoRead(ids.includes(shell.currentThread) ? shell.currentThread : ids[0])
            MailService.markThreads(JSON.stringify(ids), id)
            return
        }
        // On the selection, the rows that leave go together (ActionBar README "Motion").
        if (onChecked(ids) && ["archive", "delete"].includes(id)) {
            shell.removeTogether(ids.map(id => ({ id })), id)
            return
        }
        if (id === "archive") shell.threads.archiveThreads(JSON.stringify(ids))
        else if (id === "delete") shell.threads.trashThreads(JSON.stringify(ids))
        else return
        moved(ids)
    }
    // "Delete forever" (artboards DeleteForever, DeleteForeverMany). The question holds the messages
    // that go: one that comes to a thread later stays.
    Dialog {
        id: foreverDialog
        objectName: "deleteForeverDialog"
        property var rows: []
        property bool bulk: false
        property string via
        confirmText: qsTr("Delete forever")
        danger: true
        function ask(threads, checked, path) {
            const bins = threads.map(c => actions.binsOf(c))
            rows = threads.map((c, i) => ({ id: c.id, messages: [...new Set([].concat(...bins[i].map(b => b.messages)))] }))
            bulk = checked
            via = path
            const one = threads.length === 1
            title = one ? qsTr("Delete this thread forever?")
                : qsTr("Delete %1 threads forever?").arg(threads.length.toLocaleString(Format.locale, "f", 0))
            const from = named([...new Set(threads.map(c => c.provider))])
            // Messages of these threads in other folders stay.
            const parted = !actions.shell.threads.searching && bins.some(list => list.some(b => b.others))
            const place = bins[0][0].role === "spam" ? qsTr("Spam") : bins[0][0].role === "trash" ? qsTr("Trash") : bins[0][0].name
            body = !parted ? (one ? qsTr("It will be removed from %1 and cannot be restored.") : qsTr("They will be removed from %1 and cannot be restored.")).arg(from)
                : (one ? qsTr("This thread also has messages in other folders. Only its messages in %1 will be removed from %2, and they cannot be restored.")
                       : qsTr("Some of these threads also have messages in other folders. Only the messages in %1 will be removed from %2, and they cannot be restored.")).arg(place).arg(from)
            open()
        }
        // "Gmail", "Gmail and Fastmail", "Gmail, Outlook and Fastmail".
        function named(names) {
            return names.length < 2 ? names.join("") : qsTr("%1 and %2").arg(names.slice(0, -1).join(", ")).arg(names[names.length - 1])
        }
        onAccepted: {
            Analytics.count("delete", via)
            const ids = rows.map(row => row.id)
            // The list can have changed under the question; the rows still in it leave together.
            if (bulk && ids.some(id => actions.shell.checks.rowOf(id) >= 0)) {
                actions.shell.removeTogether(rows, "forever")
                return
            }
            actions.shell.threads.deleteForever(JSON.stringify(rows))
            actions.shell.showDeletedForever(ids)
            actions.moved(ids)
        }
    }
    Menu {
        id: menu
        objectName: "readerContextMenu"
    }
    FileDialog {
        id: pdfDialog
        objectName: "pdfDialog"
        property var request: null
        title: qsTr("Save as PDF")
        fileMode: FileDialog.SaveFile
        defaultSuffix: "pdf"
        nameFilters: [qsTr("PDF documents (*.pdf)")]
        onAccepted: {
            if (request && stack.reader) stack.reader.savePdf(JSON.stringify(Object.assign({ file: selectedFile.toString() }, request)))
        }
    }
    Connections {
        target: actions.stack?.reader ?? null
        function onPdfSaved(ok, detail) {
            if (ok) {
                actions.stack.toast({ message: qsTr("Saved as PDF"), action: qsTr("Show in folder") },
                                    () => actions.stack.folderRequested(detail))
            } else if (detail === "notDownloaded") {
                actions.stack.toast({ message: qsTr("Hyperbox has not downloaded every message yet, try again in a moment"), tone: "error" }, null)
            } else {
                actions.stack.toast({ message: qsTr("Hyperbox could not save the PDF"), tone: "error" }, null)
            }
        }
    }
    Component { id: divider; MenuSeparator {} }
    Component { id: heading; MenuText {} }
    Component {
        id: choice
        MenuItem {
            required property var entry
            text: entry.label
            icon.name: entry.icon
            kbd: entry.kbd
            reason: entry.reason
            enabled: !reason
            danger: entry.danger
            onTriggered: actions.run(entry.id, actions.menuVia)
        }
    }
    MovePicker {
        id: picker
        objectName: "movePicker"
        onShortcutsRequested: { close(); shell.openShortcutSheet("palette") }
        creation: shell.folderCreation ?? null
        onChosen: (folder, name) => {
            if (actions.forWhole) return actions.moveWhole(facts, folder, name, true)
            const picked = facts.accountId
            if (adding) {
                actions.file(rows.map(c => c.id), picked, folder, name, true)
                return
            }
            actions.runMoves(rows.map(c => Object.assign(actions.move(c, folder), { picked })), name, bulk)
        }
    }
}
