import QtCore
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui

// The Inbox screen: the mail panel, the Unified Inbox and the reader, from the Hyperbox.Ui screen
// kit, on the mail engine (MailService, ThreadListModel, ThreadReader). Main.qml puts it in a window
// beside the app rail (AppRail, sidebar.md direction B); hyperbox-capture renders it alone.
AppFrame {
    id: root

    // Islands: the list and the reader are islands on the chrome, beside the sidebar.
    islands: Theme.islands && !compact
    island: [pane, addedPane, summaryPane].find(p => p.visible) ?? null
    islandShift: docked ? dockMotion.offset : 0

    readonly property alias readerActions: actions
    readonly property alias messageStack: stack
    readonly property alias listPane: list
    // compact | comfortable (Appearance, product/journeys/settings.md). Kept between runs.
    // compact | comfortable (Settings › Appearance).
    property alias density: list.density
    // Previews: the snippet line (Settings › Appearance). View options asks for a change of
    // these app-wide values; Main.qml keeps them.
    property alias previews: list.previews
    signal densityRequested(string value)
    signal previewsRequested(bool on)
    readonly property alias listOptions: listOptions
    property bool matchHtmlMail: true
    property alias dimReadThreads: list.dimReadThreads
    // Remote images wait until the user allows them (Settings › Accounts).
    property bool blockRemoteImages: false
    property bool gravatar: false
    property bool companyLogos: false
    readonly property alias threads: inbox
    readonly property alias toast: toast
    readonly property alias actionBar: actionBar
    readonly property alias summaryPane: summaryPane
    property alias windowHandlesClose: compose.windowHandlesClose
    property bool readingVisible: true
    property bool workspaceActive: true
    property bool calendarPending: false
    readonly property bool mailContentActive: workspaceActive && !calendarPending
    property Item previousWorkspaceFocus
    // The app rail in Main.qml: the shell moves the focus to it (F6, L, back from Settings).
    property Item appRail: null
    // The rail shows beside the shell, except on a narrow window's list and thread pages (S10).
    readonly property bool railShown: !compact || page === 0
    // The rail's sidebar button: "Collapse sidebar" while the panel shows.
    readonly property bool panelShown: docked ? sidebarExpanded : overlay.visible
    property int lastMailPage: 1
    // Settings opened from the rail give the focus back to the rail (Main.qml); from the mail,
    // to where it was.
    function restoreAfterSettings(reason = Qt.TabFocusReason) {
        if (!mailContentActive || !visible) return
        restoreWorkspaceFocus(reason)
    }
    function prepareWorkspaceLeave(reason = Qt.TabFocusReason) {
        if (!compose.suspendWorkspace()) {
            draftRetention.requestReason = reason
            draftRetention.open()
            return false
        }
        const current = Window.window?.activeFocusItem
        if (current && (inside(current, list) || inside(current, pane)))
            previousWorkspaceFocus = current
        if (overlay.visible) overlay.close()
        return true
    }
    function inside(item, ancestor) {
        for (let child = item; child; child = child.parent)
            if (child === ancestor) return true
        return false
    }
    function restoreWorkspaceFocus(reason = Qt.TabFocusReason) {
        if (!mailContentActive || !visible) return
        if (compose.restoreWorkspace()) return
        if (compact && page === 0) showPage(lastMailPage, reason)
        if (previousWorkspaceFocus?.visible && previousWorkspaceFocus.enabled)
            previousWorkspaceFocus.forceActiveFocus(reason)
        else focusPage(reason)
    }
    function chooseMail(reason) {
        if (calendarPending) mailRequested(reason)
        else if (compact && page === 0) showPage(lastMailPage, reason)
        else if (overlay.visible) overlay.close()
    }
    Dialog {
        id: draftRetention
        objectName: "mailWorkspaceDraftError"
        property int requestReason: Qt.TabFocusReason
        title: qsTr("Couldn’t keep this draft")
        body: qsTr("Your draft is still open. Check the sending account and available storage, then try again.")
        cancelText: qsTr("Keep editing")
        confirmText: qsTr("Retry and switch")
        enterConfirms: false
        onAccepted: Qt.callLater(() => root.calendarRequested(requestReason))
    }
    readonly property alias workspaceDraftError: draftRetention
    readonly property alias compose: compose
    readonly property alias readerPane: pane
    readonly property alias outboxReader: outboxReader
    readonly property alias banner: offline
    readonly property alias pickPane: addedPane
    readonly property alias sidebarOverlay: overlay
    // For tst_Sidebar.qml: the marks of notifications.md C2, by markKey().
    property alias countMarks: lookMarks.marks
    readonly property var accounts: JSON.parse(MailService.accountsJson)
    // The thread of the current row. From the row itself, not from currentIndex: when the
    // current row leaves the list (archive, trash, a change from another device), the list makes
    // the next row current at the same index, and only the current item tells.
    readonly property real currentThread: draftsView ? draftReaderThread : !restoringMailbox && list.listView.currentItem ? (list.listView.currentItem.model.threadId ?? -1) : -1
    // The thread the reader shows. While the current thread loads, the reader shows nothing,
    // never a thread that is no longer current (triage.md T1).
    readonly property real threadShown: reader.shown
    readonly property var thread: reader.json.length > 0 && reader.shown === currentThread ? JSON.parse(reader.json) : null
    readonly property var messages: thread ? thread.messages : []
    readonly property bool newestCanReplyAll: messages[messages.length - 1]?.can_reply_all === true

    // Multi-select (Hyperbox UI ActionBar README): the checked threads (see
    // ThreadListModel selectionJson). While some are checked, J and K move only the keyboard
    // cursor and the reader shows the summary; Enter opens the cursor's thread (`openedThread`).
    readonly property var selection: JSON.parse(inbox.selectionJson || "{}")
    readonly property bool selecting: inbox.checkedCount > 0 && !draftsView
    property real openedThread: -1
    readonly property bool showSummary: selecting && openedThread !== currentThread
    onSelectingChanged: {
        openedThread = -1
        if (!selecting && readerOnScreen) markRead.restart()
    }

    // HB-058: the account just added (its name), until the app restarts. The newest thread does
    // not open by itself then: the reader says what happens (artboards ImapFirstSync, ImapDone).
    property string addedAccount: ""
    // The calendars it connected ([{ name, color }]), listed under "… is ready"
    // (CalendarConnected).
    property var addedCalendars: []
    // The accounts in their first sync: [{ name, tone, messages }].
    readonly property var accountSyncs: JSON.parse(AccountSetup.syncing)
    property var firstSyncs: accountSyncs.filter(a => scope < 0 || a.id === scope)
    readonly property bool showAdded: addedAccount !== "" && thread === null
    // HB-079. Each account's sync state: [{ id, name, tone, state, reason, retryAt, retryEvery }].
    readonly property var syncStates: JSON.parse(MailService.accountStatesJson)
    readonly property var scopeState: scope < 0 ? null : syncStates.find(a => a.id === scope) ?? null
    readonly property string viewStatus: scopeState === null ? MailService.status
        : ({ idle: qsTr("Synced just now"), syncing: qsTr("Syncing…"), offline: qsTr("Offline"),
             busy: qsTr("Waiting for the server"), failed: qsTr("Sync failed"), signIn: qsTr("Sign in needed"),
             blocked: qsTr("Mail paused") })[scopeState.state] ?? ""
    // The account problem the banner shows: one at a time, the one that matters most first (no
    // network, then a server that fails or asks to wait, then a failed sync; docs/research/geary.md).
    readonly property var problem: ["offline", "signIn", "blocked", "busy", "failed"].map(k => syncStates.find(a => a.state === k && (scope < 0 || a.id === scope))).find(a => a !== undefined) ?? null
    // HB-238: a problem the account page's card fixes, in the footer: the account and the short cause.
    readonly property string fixStatus: !problem || !problem.fix ? ""
        : ({ outlookImap: qsTr("%1: IMAP is off"), fastmailPlan: qsTr("%1: password not accepted"),
             adminConsent: qsTr("%1: mail paused"),
             bridgeCert: problem.declined ? qsTr("%1: paused") : qsTr("%1: Bridge certificate changed") })[problem.fix].arg(problem.name)
    // Account sync and selected-folder pages can be active independently.
    readonly property var folderRequests: JSON.parse(inbox.folderRequestsJson || "{}")
    readonly property var syncActivities: {
        if (inbox.searching || problem) return []
        const rows = []
        const place = folder || (mailbox === "inbox" ? qsTr("Inbox") : mailboxTitle)
        for (const account of syncStates) {
            if (scope >= 0 && account.id !== scope) continue
            const page = folderRequests[account.id]
            const progress = firstSyncs.find(s => s.id === account.id)
            if (page === undefined && account.state !== "syncing") continue
            let details = []
            if (page !== undefined)
                details.push(page ? qsTr("Fetching older messages in %1").arg(place) : qsTr("Refreshing %1").arg(place))
            if (account.state === "syncing") {
                if (account.phase === "folders") details.push(qsTr("Checking the folder list"))
                else if (account.phase === "headers" || progress) details.push(qsTr("Fetching message headers"))
                else if (account.phase === "changes") details.push(qsTr("Checking for mailbox changes"))
                else if (!details.length) details.push(qsTr("Preparing to sync"))
                if (progress) {
                    const n = progress.messages.toLocaleString(Format.locale, "f", 0)
                    details.push(progress.total > 0
                        ? qsTr("%1 of about %2 messages synced").arg(n).arg(progress.total.toLocaleString(Format.locale, "f", 0))
                        : (progress.messages === 1 ? qsTr("1 message synced") : qsTr("%1 messages synced").arg(n)))
                }
            }
            rows.push({ name: account.name, tone: account.tone, detail: details.join("\n") })
        }
        return rows
    }
    readonly property bool listEmpty: draftsView ? draftRows.count === 0 : outboxView ? outboxRows.count === 0 : inbox.threadCount === 0
    readonly property bool firstLoad: listEmpty && !inbox.searching && inbox.folderLoading && !problem && !inbox.folderError
    // In a first load the reader says mail is on its way (artboard ImapFirstSync). With no
    // thread at all it stays empty (artboards InboxClear, SearchEmpty).
    readonly property bool showPick: !showAdded && firstLoad
    // No thread, and an account cannot sync: the reader says why the list is empty and what
    // happens next (LoadingEmptyKit, offline pane).
    readonly property bool showWaiting: !showAdded && !showPick && problem !== null
        && listEmpty && !inbox.searching
    // When the last sync of every account finished (ms), for "Nothing new since 09:41".
    property real syncedAt: MailService.status === "Synced just now" ? Date.now() : 0
    Connections {
        target: MailService
        function onStatusChanged() { if (MailService.status === "Synced just now") root.syncedAt = Date.now() }
        function onAccountRemoved(account, error) {
            if (!error) navigation.clear()
            if (!error && account === root.scope) {
                const remaining = root.accounts.filter(a => a.id !== account)
                root.setMailbox(remaining.length === 1 ? remaining[0].id : -1, "inbox", "")
            }
        }
    }
    // Opens "add account" (Main.qml).
    signal calendarRequested(int reason)
    // A booking page in Calendar ("setup", "new", "bookings", "et:<id>"), from the palette.
    signal bookingRequested(string view)
    // "Set up booking…" in a draft's More menu: `reply` is its first recipient's first name.
    signal bookingSetupFromReply(string reply)
    signal mailRequested(int reason)
    signal addAccount()
    // Opens Settings (Main.qml): the rail's settings button.
    signal openSettings(int reason)
    // The update journey (UpdateFlow in Main.qml): More's update item and the palette's commands.
    property QtObject updates: null
    signal openAccountSettings(real account)

    onAddedAccountChanged: announceAdded()
    function announceAdded() {
        if (addedAccount === "") return
        compose.showToast({ message: qsTr("%1 added.").arg(addedAccount) })
    }

    // The demo shows its mail at the demo's "now", as the approved screens do.
    Component.onCompleted: {
        if (MailService.nowMs > 0) Format.now = MailService.nowMs
        announceAdded()
        boxes.setMarks(markIds)
        Qt.callLater(restoreMailbox)
    }

    ThreadListModel {
        id: inbox
        // The first rows arrive after the first sync: open the newest Thread.
        onThreadCountChanged: if (!root.draftsView && !root.restoringMailbox && root.pendingThread < 0 && !searching && !root.searchReturn && list.currentIndex < 0 && threadCount > 0 && root.addedAccount === "") list.currentIndex = 0
    }

    ThreadReader {
        id: reader
    }

    ListViewOptions {
        id: listOptions
        shell: root
        model: inbox
        pane: list
        density: root.density
        previews: root.previews
        onDensityRequested: v => root.densityRequested(v)
        onPreviewsRequested: on => root.previewsRequested(on)
    }

    // Open the current Thread; an unread one is read once it has been open for a moment. Its
    // neighbors are read ahead, so J, K and the next thread after archive open at once.
    onCurrentThreadChanged: {
        // The reader shows no thread: the visit ends, also when the same thread opens next.
        if (currentThread < 0) reading.observed = -1
        actions.dismiss()
        reader.open(currentThread)
        pane.follow()
        if (readerOnScreen) markRead.restart()
        const i = list.currentIndex
        if (!draftsView) {
            reader.prefetch(inbox.threadId(i + 1))
            reader.prefetch(inbox.threadId(i - 1))
        }
        followThread()
    }

    ReaderState {
        id: reading
        threadId: root.currentThread
        draft: compose.replyLine?.message ?? -1
    }
    readonly property var openMessages: reading.current?.open ?? ({})
    onMessagesChanged: {
        actions.refreshCurrent()
        if (!thread || threadShown !== currentThread) return
        // New mail in the thread you read adds its card at the end; the reader does not move to
        // it (ThreadFold README "The rule is frozen while the thread is open").
        const visit = reading.observed === currentThread ? reading.recent.find(entry => entry.id === currentThread) : null
        if (visit && !(messages[messages.length - 1].id in visit.open)) pane.stay()
        reading.observe(currentThread, messages)
    }
    function openMessage(id) {
        reading.setChoice("open", id, true)
    }
    // A background delivery can populate an empty list and select its first row.
    // Give the reader its normal read delay only while the person can see it.
    onReaderOnScreenChanged: {
        if (readerOnScreen) markRead.restart()
        else markRead.stop()
    }
    Timer {
        id: markRead
        interval: 600
        onTriggered: if (root.readerOnScreen && !root.showSummary && root.messages.some(m => m.unread)) MailService.setUnread(root.currentThread, false)
    }

    // Thread actions, from the toolbar and the keyboard (the Hyperbox UI README "Keyboard").
    // Archive and trash take the row out at once; the next older thread opens (triage.md T1).
    // The keyboard focus stays in the list, also after a click on the toolbar.
    function stopAutoRead() { markRead.stop() }
    function archive() { actions.runCurrent("archiveKey") }
    function trash() { actions.runCurrent("delete") }
    function toggleStar() { actions.runCurrent("starKey") }
    function markUnread() { actions.runCurrent("readKey") }
    // An action that cannot run: Move across accounts shows its reason above Move at once, any
    // other reason is an error toast.
    function refuse(entry) {
        if (selecting && entry.id === "move") actionBar.showMoveReason()
        else compose.notify(entry.reason)
    }
    // A bulk Archive, Delete, Move to Inbox or Move (ActionBar README "Motion"): the rows fade
    // together over duration-exit, then leave together and the rows below close the gap over
    // duration-base. The cursor goes to the first row after them; the toast names the count.
    property var removal: null
    function removeTogether(rows, kind, destination = -1, name = "") {
        if (removal) return
        const ids = rows.map(r => r.id)
        const at = ids.map(id => inbox.rowOf(id)).filter(i => i >= 0)
        let next = -1
        for (let i = Math.max(...at) + 1; i < list.listView.count && next < 0; i++)
            if (!ids.includes(inbox.threadId(i))) next = inbox.threadId(i)
        for (let i = Math.min(...at) - 1; i >= 0 && next < 0; i--)
            if (!ids.includes(inbox.threadId(i))) next = inbox.threadId(i)
        removal = { rows, kind, destination, name, next }
        list.leavingThreads = ids
        fadeRows.restart()
    }
    Timer {
        id: fadeRows
        interval: Theme.fade(Theme.duration.exit)
        onTriggered: root.finishRemoval()
    }
    Timer {
        id: collapseRows
        interval: Theme.duration.base * Theme.motionScale
        onTriggered: list.collapsing = false
    }
    function finishRemoval() {
        const r = removal
        removal = null
        list.collapsing = Theme.motionScale > 0
        for (const row of r.rows) {
            if (r.kind === "archive") inbox.archive(row.id)
            else if (r.kind === "delete") inbox.trash(row.id)
            else if (r.kind === "inbox") inbox.moveTo(row.id, row.inboxId, row.inSpam ? row.spamId : row.inTrash ? row.trashId : actions.sourceFolder(row))
            else inbox.moveTo(row.id, r.destination, actions.sourceFolder(row))
        }
        list.leavingThreads = []
        inbox.clearChecked()
        if (r.next >= 0) list.currentIndex = inbox.rowOf(r.next)
        collapseRows.restart()
        const n = r.rows.length
        const threads = n === 1 ? qsTr("1 thread") : qsTr("%1 threads").arg(n.toLocaleString(Format.locale, "f", 0))
        // Undo for these actions comes with the engine's undo call (HB-063 undo slice).
        compose.showToast({ message: ({ archive: qsTr("Archived %1").arg(threads), delete: qsTr("Moved %1 to Trash").arg(threads),
                                        inbox: qsTr("Moved %1 to Inbox").arg(threads),
                                        move: qsTr("Moved %1 to %2").arg(threads).arg(r.name) })[r.kind],
                            icon: r.kind === "delete" ? "trash" : "check" })
    }
    function searchSender(address) {
        if (!address) return
        list.search.text = ""
        list.search.chips = ['from:"' + address.replace(/"/g, "") + '"']
        list.search.input.forceActiveFocus()
    }

    ReaderActions {
        id: actions
        parent: root
        shell: root
        stack: stack
    }
    readonly property bool mailKeys: visible && mailContentActive && !overlay.visible && !actions.menusOpen && !globalMenusOpen
        && !compose.sheet.visible && !compose.inlineEditing && !list.search.input.activeFocus
        && !stack.senderOpen
    Shortcut { sequence: "E"; enabled: root.mailKeys && root.currentThread >= 0; onActivated: root.archive() }
    Shortcut { sequence: "#"; enabled: root.mailKeys && root.currentThread >= 0; onActivated: root.trash() }
    Shortcut { sequence: "S"; enabled: root.mailKeys && root.currentThread >= 0; onActivated: root.toggleStar() }
    Shortcut { sequence: "U"; enabled: root.mailKeys && root.currentThread >= 0; onActivated: root.markUnread() }
    Shortcut { sequence: "V"; enabled: root.mailKeys && root.currentThread >= 0; onActivated: actions.runCurrent("move") }
    Shortcut { sequence: "X"; enabled: root.mailKeys && !root.draftsView && list.currentIndex >= 0; onActivated: inbox.toggleChecked(list.currentIndex) }
    Shortcut { sequence: "Shift+J"; enabled: root.mailKeys && !root.draftsView && list.currentIndex >= 0; onActivated: root.extendSelection(1) }
    Shortcut { sequence: "Shift+K"; enabled: root.mailKeys && !root.draftsView && list.currentIndex >= 0; onActivated: root.extendSelection(-1) }
    Shortcut { sequence: "Ctrl+A"; enabled: root.mailKeys && !root.draftsView; onActivated: inbox.checkAll() }
    // Enter opens the cursor's thread; the checks and the bar stay.
    Shortcut {
        sequences: ["Return", "Enter"]
        enabled: root.mailKeys && root.showSummary && root.currentThread >= 0
        onActivated: {
            root.openedThread = root.currentThread
            if (root.readerOnScreen) markRead.restart()
        }
    }
    // Shift J, Shift K: the cursor moves and the range runs from the anchor to it.
    function extendSelection(by) {
        const from = list.currentIndex
        const to = Math.max(0, Math.min(list.listView.count - 1, from + by))
        list.currentIndex = to
        inbox.checkRange(from, to)
    }
    Shortcut { sequence: "/"; enabled: root.mailKeys; onActivated: list.search.input.forceActiveFocus() }
    Shortcut { sequence: "J"; enabled: root.mailKeys; onActivated: root.next() }
    Shortcut { sequence: "K"; enabled: root.mailKeys; onActivated: list.listView.decrementCurrentIndex() }

    // A refused action, from the engine: the error toast.
    Connections {
        target: MailService
        function onNotice(text) { compose.notify(text) }
        function onAccountsJsonChanged() { reader.refreshAccounts() }
        function onActionCompleted(text) { compose.showToast({message: text, icon: "check"}) }
    }
    Connections {
        target: inbox
        function onNotice(text) { compose.notify(text) }
    }
    // Over the reader, 24 px above its bottom (.hb-toast; artboards Offline and ImapFirstSync).
    Toast {
        id: toast
        parent: root.readerArea
    }
    // The pane in the reader's place now: the bar and the toast sit over it.
    // In a compact window the list page holds them too (artboard MultiSelectNarrow).
    readonly property Item readerArea: compact && page === 1 ? list : compact && page === 0 ? navColumn
        : addedPane.visible ? addedPane : summaryPane.visible ? summaryPane : pane
    // The reader's place shows: always beside the list, or as the compact reader page.
    readonly property bool readerSlot: !compact || page === 2
    readonly property bool addedWanted: showAdded || showPick || showWaiting
    ActionBar {
        id: actionBar
        parent: root.readerArea
        visible: root.selecting && !commands.opened && root.removal === null
        count: inbox.checkedCount
        place: root.mailbox === "trash" && root.folder === "" ? "trash"
            : root.mailbox === "inbox" && root.folder === "" && !inbox.searching ? "inbox" : "folder"
        markLabel: root.selection.unread ? qsTr("Mark as read") : qsTr("Mark as unread")
        starLabel: root.selection.starred ? qsTr("Unstar") : qsTr("Star")
        moveBlocked: (root.selection.accounts?.length ?? 0) > 1 ? qsTr("Pick threads from one account to move them.") : ""
        // Delete forever needs the engine's call (HB-063 notes, CTO).
        deleteBlocked: place === "trash" ? qsTr("Delete forever is not available yet.") : ""
        menuOpen: actions.menu.visible && actions.fromBar
        onClearClicked: inbox.clearChecked()
        onArchiveClicked: root.archive()
        onMoveClicked: actions.runCurrent("move")
        onStarClicked: root.toggleStar()
        onMarkClicked: root.markUnread()
        onDeleteClicked: root.trash()
        onMenuRequested: actions.showSelection(contentItem)
    }

    // Compose, reply and forward (HB-061): the sheet, the reply in the reader, the undo toast and
    // the quit warning. It has no pane, so it sits outside the frame's row.
    ComposeFlow {
        id: compose
        onBookingSetupRequested: reply => root.bookingSetupFromReply(reply)
        outbox: JSON.parse(Composer.outboxJson)
        workspaceActive: root.mailContentActive
        menusOpen: !root.mailContentActive || overlay.visible || actions.menusOpen || root.globalMenusOpen || stack.senderOpen
        parent: root
        threadId: root.currentThread
        showDraftThread: (account, thread) => root.showDraftThread(account, thread)
        message: root.messages.length ? root.messages[root.messages.length - 1].id : -1
        threadMessages: root.messages.map(m => m.id)
        keyTarget: () => stack.keyTarget()
        senderName: id => (stack.byId[id]?.from ?? "").split(" ")[0]
        quoteOf: id => stack.quoteOf(id)
        forwardedOf: id => stack.forwardedOf(id)
        forwardBlocked: id => stack.forwardBlocked(id)
        onReplyLeft: id => stack.focusReplyButton(id)
        threadAccount: root.thread ? root.thread.account.address : ""
        offline: MailService.status === "Offline"
        replyEditor: stack.replyEditor
        toast: toast
    }
    // The box answers its own message: Reply all only when that message has more people.
    Binding {
        target: stack.replyEditor
        property: "canReplyAll"
        value: compose.replying ? stack.byId[compose.replyMessage]?.can_reply_all === true : root.newestCanReplyAll
    }

    // HB-059: the mailbox on screen. `scope` is an account id, or -1 for all accounts; `mailbox`
    // a key (inbox, starred, sent, drafts, archive, spam, trash); `folder` a folder name.
    property real scope: -1
    property string mailbox: "inbox"
    property string folder: ""
    // Only a full application window restores navigation. Standalone previews start in Inbox.
    property bool rememberMailbox: false
    property bool mailboxChosen: false
    readonly property bool restoringMailbox: rememberMailbox && !mailboxChosen && typeof windowSettings.lastMailbox?.key === "string"
    onNavChanged: {
        if (rememberMailbox && !mailboxChosen) Qt.callLater(restoreMailbox)
        // Mail that comes while you look at its Inbox is not new (C2).
        markNow(lookedAt.filter(id => nav.accounts.find(a => a.id === id)?.new > 0))
    }

    function restoreMailbox() {
        if (!rememberMailbox || mailboxChosen || !nav.accounts.length) return
        const saved = windowSettings.lastMailbox
        if (!saved || typeof saved.key !== "string") { mailboxChosen = true; return }
        const owner = nav.accounts.find(a => a.id === saved.account && a.address === saved.address)
        if (saved.account >= 0 && !owner) return setMailbox(-1, "inbox", "", false)
        const account = owner ? owner.id : -1
        const available = owner ?? nav.accounts[0]
        if (available.rows.some(r => r.key === saved.key && r.folder === saved.folder))
            setMailbox(account, saved.key, saved.folder, false)
        else
            setMailbox(account, "inbox", "", false)
    }

    // The sidebar and its counts (product/journeys/sidebar.md).
    Mailboxes { id: boxes }
    readonly property var nav: JSON.parse(boxes.json)
    // One account only (S8): its mailboxes are the top section, and "Unified Inbox" never shows.
    readonly property bool singleAccount: nav.accounts.length === 1
    // The account the list shows, or null for all accounts.
    readonly property var scopeAccount: nav.accounts.find(a => a.id === scope) ?? null
    // Each account's sidebar entry with its open state, its health (S6) and its new mail. An Inbox
    // on screen shows no new mail (notifications.md C2).
    property var openAccounts: ({})
    readonly property var sidebarAccounts: nav.accounts.map(a => Object.assign({}, a, health(a), {
        open: openAccounts[a.id] === true, new: lookedAt.includes(a.id) ? 0 : a.new ?? 0 }))
    // The Unified Inbox row: the total of the account counts (C4).
    readonly property int newTotal: sidebarAccounts.reduce((n, a) => n + a.new, 0)

    // C2: you look at an account while its Inbox, or the Unified Inbox, is on screen and the
    // window has focus. Its mark moves to now when you start and when you stop looking, and when
    // mail comes while you look. An account without a mark gets one, so its first sync is not new.
    // The marks are kept between runs with the account's address, as the notification settings.
    readonly property var lookedAt: Window.active && visible && mailContentActive && mailbox === "inbox"
        && folder === "" && !inbox.searching && (!compact || page > 0)
        ? (scope < 0 ? nav.accounts.map(a => a.id) : [scope]) : []
    property var lastLooked: []
    Settings {
        id: lookMarks
        category: "counts"
        property var marks: ({})
    }
    function markKey(account) { return JSON.stringify([account.id, account.address]) }
    // Moves the marks of `ids` to now, gives a mark to each account without one and drops the
    // marks of removed accounts.
    function markNow(ids) {
        const now = Math.floor(Date.now() / 1000)
        const marks = {}
        for (const a of nav.accounts) {
            const old = lookMarks.marks[markKey(a)]
            marks[markKey(a)] = old === undefined || ids.includes(a.id) ? now : old
        }
        if (JSON.stringify(marks) !== JSON.stringify(lookMarks.marks)) lookMarks.marks = marks
    }
    onLookedAtChanged: {
        markNow(lookedAt.concat(lastLooked))
        lastLooked = lookedAt
    }
    readonly property string markIds: JSON.stringify(nav.accounts.reduce((ids, a) => {
        const mark = lookMarks.marks[markKey(a)]
        if (mark !== undefined) ids[a.id] = mark
        return ids
    }, {}))
    onMarkIdsChanged: boxes.setMarks(markIds)
    // S6 and S11: a sign-in, offline, certificate or failed sync shows on its account; offline
    // only while another account works (else the banner says it for all).
    function health(account) {
        const s = syncStates.find(x => x.id === account.id)
        const allOffline = syncStates.length > 0 && syncStates.every(x => x.state === "offline")
        if (accountSyncs.some(f => f.id === account.id)) return { health: "syncing", healthText: qsTr("Syncing…") }
        if (!s) return {}
        if (s.fix === "outlookImap") return { health: "signIn", healthText: qsTr("IMAP is off") }
        if (s.fix === "fastmailPlan") return { health: "signIn", healthText: qsTr("Password not accepted") }
        if (s.fix === "adminConsent") return { health: "signIn", healthText: qsTr("Mail needs approval") }
        if (s.fix === "bridgeCert") return { health: "cert", healthText: qsTr("Bridge certificate changed") }
        if (s.state === "signIn") return { health: "signIn", healthText: qsTr("Sign-in expired") }
        if (s.state === "offline" && !allOffline) return { health: "offline", healthText: qsTr("Not reachable") }
        if (s.state === "failed") return { health: "failed", healthText: qsTr("Could not sync") }
        return {}
    }

    readonly property bool draftsView: mailbox === "drafts" && folder === "" && !inbox.searching
    // The Outbox (compose.md C12–C15): its own list and reader. It spans every account, and shows
    // in the sidebar only while it has mail: when it empties, the Unified Inbox opens.
    readonly property int outboxFailed: outboxItems.filter(m => m.state === "failed").length
    readonly property bool outboxView: mailbox === "outbox" && folder === "" && !inbox.searching
    readonly property var outboxItems: JSON.parse(Composer.outboxJson || "[]")
    OutboxListModel {
        id: outboxRows
        items: root.outboxItems
        accounts: root.accounts
        signIn: root.syncStates.filter(a => a.state === "signIn").map(a => a.id)
        active: root.outboxView
        onCountChanged: Qt.callLater(root.pickOutbox)
    }
    // After setMailbox clears the list's row: the first Outbox row, or the Unified Inbox.
    onOutboxViewChanged: Qt.callLater(pickOutbox)
    function pickOutbox() {
        if (!outboxView) return
        if (outboxRows.count === 0) go(-1, "inbox", "")
        else if (list.currentIndex < 0 || list.currentIndex >= outboxRows.count) list.currentIndex = 0
    }
    readonly property var outboxMessage: outboxView && list.currentIndex >= 0 && list.currentIndex < outboxRows.count
        ? outboxItems.find(m => m.id === outboxRows.get(list.currentIndex).outboxId) ?? null : null
    property real draftReaderThread: -1
    function showDraftThread(account, thread) {
        if (thread <= 0 || !accounts.some(a => a.id === account)) return false
        if (currentThread === thread) return true
        if (!draftsView || (scope >= 0 && scope !== account)) go(account, "drafts", "")
        draftReaderThread = thread
        return true
    }
    DraftListModel {
        id: draftRows
        local: JSON.parse(Composer.draftsJson || "[]")
        readonly property var page: JSON.parse(inbox.draftHeadersJson || "{}")
        server: page.rows ?? []
        hasOlderServerDrafts: page.more ?? false
        owned: JSON.parse(Composer.ownedDraftsJson || "[]")
        accounts: root.accounts
        scope: root.scope
        active: root.draftsView
    }

    // The words of the mailbox on screen: its title, and its empty state (reading.md "Mailboxes").
    readonly property string mailboxTitle: folder !== "" ? folder.split("/").pop()
        : mailbox === "inbox" ? (scope < 0 && !singleAccount ? qsTr("Unified Inbox") : qsTr("Inbox"))
        : ({ outbox: qsTr("Outbox"), starred: qsTr("Starred"), sent: qsTr("Sent"), drafts: qsTr("Drafts"), archive: qsTr("Archive"),
             spam: qsTr("Spam"), trash: qsTr("Trash") })[mailbox] ?? ""
    // "Inbox · Work · Hyperbox", "Starred · Hyperbox" (sidebar.md "See where I am").
    readonly property string windowTitle: [inbox.searching ? qsTr("Search") : mailboxTitle]
        .concat(scopeAccount && !singleAccount ? [scopeAccount.name] : []).concat(["Hyperbox"]).join(" · ")

    // Opens a mailbox: the list shows it from its top, with no search; the scope follows.
    function go(account, key, folderName) {
        if (singleAccount && account < 0) account = nav.accounts[0].id
        // The mailbox on screen again: back to its newest mail.
        if (scope === account && mailbox === key && folder === folderName && !query) list.scrollToTop()
        if (compact || scope !== account || mailbox !== key || folder !== folderName || query)
            navigation.leaving()
        setMailbox(account, key, folderName)
    }
    function setMailbox(account, key, folderName, revealAccount = true) {
        pendingThread = -1
        draftReaderThread = -1
        if (singleAccount && account < 0) account = nav.accounts[0].id
        const same = scope === account && mailbox === key && folder === folderName
        if (revealAccount && account >= 0 && openAccounts[account] !== true) setOpen(account, true)
        if (rememberMailbox) {
            const owner = nav.accounts.find(a => a.id === account)
            windowSettings.lastMailbox = { account, address: owner?.address ?? "", key, folder: folderName }
        }
        searchReturn = null
        list.search.text = ""
        list.search.chips = []
        if (same) {
            inbox.setView(account, key, folderName)
            if (!draftsView && restoringMailbox && inbox.threadCount > 0 && list.currentIndex < 0 && addedAccount === "") list.currentIndex = 0
            mailboxChosen = true
            return
        }
        actions.dismiss()
        inbox.clearChecked()
        scope = account
        mailbox = key
        folder = folderName
        localRead = false
        inbox.setView(account, key, folderName)
        list.currentIndex = -1
        pickFirst = true
        mailboxChosen = true
    }
    // Notifications and history can request a thread before its mailbox rows arrive.
    property real pendingThread: -1
    function openInboxNotification(account, thread) {
        go(account, "inbox", "")
        pendingThread = thread
    }
    function selectPendingThread() {
        if (pendingThread < 0) return false
        const row = inbox.rowOf(pendingThread)
        if (row >= 0) {
            list.currentIndex = row
            list.listView.positionViewAtIndex(row, ListView.Contain)
            pendingThread = -1
            return true
        }
        if (inbox.loadMoreCached()) return true
        pendingThread = -1
        return false
    }

    // A new mailbox opens its newest thread when its rows arrive, as the first load does.
    property bool pickFirst: false
    // The store's rows of the mailbox on screen are in: a list that is still empty now waits
    // for the server, so its skeleton shows at once, without delay-skeleton.
    property bool localRead: false
    Connections {
        target: inbox
        function onRowsInserted() {
            if (root.pendingThread >= 0) Qt.callLater(root.selectPendingThread)
        }
        function onLoaded() {
            root.localRead = true
            if (root.selectPendingThread()) {
                root.pickFirst = false
                return
            }
            if (!inbox.searching && root.searchReturn && root.query === "") {
                const saved = root.searchReturn
                root.searchReturn = null
                list.currentIndex = inbox.rowOf(saved.thread)
                list.listView.contentY = list.listView.originY + saved.offset
            }
            if (!root.draftsView && !inbox.searching && root.pickFirst && list.currentIndex < 0 && inbox.threadCount > 0) list.currentIndex = 0
            root.pickFirst = false
            Qt.callLater(list.nearEnd)
        }
    }
    // The same mailbox in the scope people are in: G S, G T, G D, G A (rule 4).
    function goHere(key) { go(scope, key, "") }
    // Account n (from 0) in sidebar order: its Inbox, its folders open (G 1 … G 9).
    function goAccount(index) {
        if (index < nav.accounts.length) go(nav.accounts[index].id, "inbox", "")
    }
    function setOpen(account, open) {
        openAccounts = Object.assign({}, openAccounts, { [account]: open })
    }
    // The palette's "Open all groups" and "Close all groups" (sidebar.md S11), while the panel shows
    // the accounts' folder groups.
    function folderGroupItems() {
        if (scope >= 0 || singleAccount) return []
        const accounts = nav.accounts.filter(a => a.rows.some(row => row.folder !== ""))
        if (accounts.length < 2) return []
        const setAll = open => {
            const next = Object.assign({}, openAccounts)
            for (const a of accounts) next[a.id] = open
            openAccounts = next
        }
        return [{ label: qsTr("Open all groups"), icon: "chevron-down", run: () => setAll(true) },
                { label: qsTr("Close all groups"), icon: "chevron-right", run: () => setAll(false) }]
    }

    Shortcut { sequence: "G,I"; enabled: root.mailKeys; onActivated: root.go(-1, "inbox", "") }
    Shortcut { sequence: "G,S"; enabled: root.mailKeys; onActivated: root.goHere("starred") }
    Shortcut { sequence: "G,T"; enabled: root.mailKeys; onActivated: root.goHere("sent") }
    Shortcut { sequence: "G,D"; enabled: root.mailKeys; onActivated: root.goHere("drafts") }
    Shortcut { sequence: "G,A"; enabled: root.mailKeys; onActivated: root.goHere("archive") }
    Instantiator {
        model: 9
        delegate: Shortcut {
            required property int index
            sequence: "G," + (index + 1)
            enabled: root.mailKeys
            onActivated: root.goAccount(index)
        }
    }

    // The width class (the Hyperbox UI README "Layout", HB-008): expanded from width-expanded
    // (the sidebar docks), medium from width-medium (the rail, the list and the reader; the
    // sidebar opens over the list), compact below it (one page at a time: the nav stack).
    // The window's width: Main.qml puts the shell beside the rail.
    property real frameWidth: width
    readonly property string widthClass: frameWidth >= Theme.widthExpanded ? "expanded"
        : frameWidth >= Theme.widthMedium ? "medium" : "compact"
    readonly property bool compact: widthClass === "compact"
    readonly property bool docked: widthClass === "expanded"
    // Under rail-width + list-width-min + reader-width-min (1024 px) the list and the reader may
    // go to their tight widths, and the reader padding to 24 px.
    readonly property bool tight: frameWidth < Theme.railWidth + Theme.listWidthMin + Theme.readerWidthMin
    readonly property real readerMinimumWidth: compact ? 0 : tight ? Theme.readerWidthTight : Theme.readerWidthMin
    readonly property real windowMinimumWidth: Theme.widthCompact

    // The compact nav stack: 0 Mailboxes (the sidebar), 1 the list, 2 the thread. Wider classes
    // show every page; the page is kept, so a change of class keeps the place.
    property int page: 1
    onPageChanged: if (page > 0) lastMailPage = page
    readonly property Item pageItem: [navColumn, list, readerArea][page]
    // The reader is on screen: it may mark the thread read.
    readonly property bool readerOnScreen: mailContentActive && readingVisible && (!compact || page === 2)
    onDockedChanged: if (docked && overlay.visible) overlay.close()
    onCompactChanged: {
        stackMotion.stop()
        if (compact) {
            if (overlay.opened) page = 0
            else if (!navigation.hasCompactPage) page = currentThread >= 0 && !showSummary ? 2 : 1
            overlay.close()
        }
        Qt.callLater(keepFocus)
    }
    // A change of class can hide the item with the focus: the page's own item takes it.
    function keepFocus() {
        const f = Window.activeFocusItem
        if (mailContentActive && visible && (!f || f === Window.contentItem || !f.visible)) focusPage()
    }
    // F6 and Shift F6 (sidebar.md "Keys"): the focus moves sidebar → list → reader and round.
    function focusRegion(step) {
        const nav = docked && sidebarExpanded ? sidebar : appRail
        const regions = (nav ? [nav] : []).concat([list]).concat(pane.visible && currentThread >= 0 ? [pane] : [])
        const here = regions.findIndex(r => inside(Window.activeFocusItem, r))
        const next = regions[(here + step + regions.length) % regions.length]
        if (next === list) list.listView.forceActiveFocus(Qt.TabFocusReason)
        else if (next === pane) pane.flickable.forceActiveFocus(Qt.TabFocusReason)
        else next.focusCurrent(Qt.TabFocusReason)
    }
    Shortcut { sequence: "F6"; enabled: root.mailKeys && !root.compact && !toast.takesF6; onActivated: root.focusRegion(1) }
    Shortcut { sequence: "Shift+F6"; enabled: root.mailKeys && !root.compact; onActivated: root.focusRegion(-1) }
    function focusPage(reason = Qt.TabFocusReason) {
        if (page === 0 && compact) sidebar.focusDestination(reason)
        else if (page === 2 && compact) pane.flickable.forceActiveFocus(reason)
        else list.listView.forceActiveFocus(reason)
    }
    // Push or pop to `to` (compact). The new page shows at once under the motion layer, so input
    // never waits for the animation.
    function showPage(to, reason = Qt.TabFocusReason) {
        if (compact) navigation.hasCompactPage = true
        if (to === page) return
        const leaving = pageItem
        const pushing = to > page
        page = to
        if (!compact) return
        if (Theme.motionScale > 0) stackMotion.run(leaving, pageItem, pushing)
        focusPage(reason)
    }
    MailNavigation {
        id: navigation
        parent: root
        shell: root
    }
    function mailLocation(thread = pendingThread >= 0 ? pendingThread : currentThread) {
        const destination = compact || navigation.hasCompactPage ? page : thread >= 0 && !showSummary ? 2 : 1
        return { account: scope, key: mailbox, folder, thread, page: destination,
                 text: list.search.text, chips: list.search.chips.slice() }
    }
    function restoreReader(id) {
        if (id < 0) return false
        if (draftsView) return draftReaderThread === id
        const row = inbox.rowOf(id)
        if (row < 0) return false
        list.currentIndex = row
        list.listView.positionViewAtIndex(row, ListView.Contain)
        if (selecting) openedThread = id
        return true
    }
    function restoreLocation(target) {
        const same = scope === target.account && mailbox === target.key && folder === target.folder
            && list.search.text === target.text && JSON.stringify(list.search.chips) === JSON.stringify(target.chips)
        pendingThread = -1
        if (same && ((compact && target.page !== 2) || restoreReader(target.thread))) {
            showPage(target.page)
            return
        }
        setMailbox(target.account, target.key, target.folder)
        list.search.text = target.text
        list.search.chips = target.chips
        applySearch()
        if (draftsView) draftReaderThread = target.thread
        else pendingThread = target.thread
        showPage(target.page)
    }
    function openPage(index, previousIndex) {
        const thread = inbox.threadId(index)
        if (thread < 0) return
        const previous = pendingThread >= 0 ? pendingThread : inbox.threadId(previousIndex)
        pendingThread = -1
        if (compact || previous !== thread) navigation.leaving(previous)
        if (compact) showPage(2)
    }
    // The thread on the reader page left the list (archive, delete, move): back to the list,
    // where the cursor is on the next thread.
    property real pagedThread: -1
    function followThread() {
        if (compact && page === 2 && pendingThread < 0 && pagedThread >= 0 && pagedThread !== currentThread
                && (currentThread < 0 || (!draftsView && inbox.rowOf(pagedThread) < 0)))
            showPage(1)
        pagedThread = currentThread
    }
    Shortcut {
        sequence: "Escape"
        enabled: navigation.available && root.compact && root.page > 0 && (!root.selecting || root.page === 2)
        onActivated: navigation.back()
    }

    // Push and pop (the Hyperbox UI README "Layout"): stills of the two pages move over the
    // canvas while the real pages already sit in place under them. Push: the new page comes in
    // from push-offset at full opacity, over the old one that moves left and fades. Pop: the top
    // page moves right and fades; the page under it comes back from -push-offset and fades in.
    // Reduced motion displays the destination directly.
    Rectangle {
        id: stackMotion
        parent: root
        anchors.fill: parent
        z: 3
        visible: motion.running
        color: Theme.canvas
        property bool pushing: true
        readonly property real offset: Theme.motionScale > 0 ? Theme.pushOffset : 0
        function run(from, to, push) {
            motion.stop()
            pushing = push
            oldShot.sourceItem = from
            oldShot.scheduleUpdate()
            newShot.sourceItem = to
            motion.start()
        }
        function stop() { motion.stop() }
        // Each still is opaque: a page without its own background (the reader) sits on the
        // canvas, so the page under it never shows through.
        Rectangle {
            id: oldPage
            anchors.fill: parent
            z: stackMotion.pushing ? 0 : 1
            color: Theme.canvas
            transform: Translate { id: oldMove }
            ShaderEffectSource {
                id: oldShot
                anchors.fill: parent
                live: false
            }
        }
        Rectangle {
            id: newPage
            anchors.fill: parent
            color: Theme.canvas
            transform: Translate { id: newMove }
            ShaderEffectSource {
                id: newShot
                anchors.fill: parent
            }
        }
        ParallelAnimation {
            id: motion
            onStopped: {
                oldShot.sourceItem = null
                newShot.sourceItem = null
            }
            NumberAnimation {
                target: newMove; property: "x"
                from: stackMotion.pushing ? stackMotion.offset : -stackMotion.offset; to: 0
                duration: Theme.fade(stackMotion.pushing ? Theme.duration.push : Theme.duration.pop)
                easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
            }
            NumberAnimation {
                target: newPage; property: "opacity"
                from: stackMotion.pushing && stackMotion.offset > 0 ? 1 : 0; to: 1
                duration: Theme.fade(stackMotion.pushing ? Theme.duration.push : Theme.duration.pop)
                easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
            }
            NumberAnimation {
                target: oldMove; property: "x"
                from: 0; to: stackMotion.pushing ? -stackMotion.offset : stackMotion.offset
                duration: Theme.fade(Theme.duration.exit)
                easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
            }
            NumberAnimation {
                target: oldPage; property: "opacity"
                from: 1; to: 0
                duration: Theme.fade(Theme.duration.exit)
                easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
            }
        }
    }

    // L: expand or collapse the sidebar; kept between runs. In a medium window the rail stays and
    // L opens the sidebar over the list (S10); in a compact one it goes to Mailboxes.
    property bool sidebarExpanded: true
    Shortcut {
        sequence: "L"
        enabled: root.mailKeys
        onActivated: root.toggleSidebar()
    }
    function toggleSidebar(reason = Qt.TabFocusReason) {
        if (compact) {
            showPage(page === 0 ? lastMailPage : 0, reason)
        } else if (docked) {
            sidebarExpanded = !sidebarExpanded
            appRail?.focusToggle(reason)
        }
        else if (overlay.requested) overlay.close()
        else {
            if (!overlay.visible) overlay.opener = Window.window?.activeFocusItem
            overlay.focusReason = reason
            overlay.restoreOpener = true
            overlay.open()
        }
    }
    // The sidebar's width and its open accounts (S1: the account used last stays open).
    Settings {
        id: windowSettings
        category: "window"
        property var lastMailbox: ({})
        property alias sidebarExpanded: root.sidebarExpanded
        property string openAccounts: "{}"
        Component.onCompleted: {
            try { root.openAccounts = JSON.parse(openAccounts) } catch (e) {}
            root.openAccountsChanged.connect(() => openAccounts = JSON.stringify(root.openAccounts))
        }
    }

    // The account choice in the rail: -1 for all accounts, else the account's index.
    readonly property int scopeIndex: singleAccount ? -1 : nav.accounts.findIndex(a => a.id === scope)
    // A choice in the rail: all accounts opens the Unified Inbox, an account its Inbox.
    function chooseAccount(index) {
        if (overlay.visible) overlay.finishChoice()
        if (index < 0) go(-1, "inbox", "")
        else goAccount(index)
    }

    WorkspaceDockMotion {
        id: dockMotion
        expanded: root.docked && root.sidebarExpanded
        animate: root.docked && root.workspaceActive && root.visible
        // The list and the reader resize with the panel, frame by frame.
        live: true
    }
    Item {
        id: navColumn
        readonly property real navWidth: dockMotion.layoutWidth
        // Compact: the Mailboxes page, full width (artboard NarrowRoot).
        visible: !root.compact || root.page === 0
        Layout.fillHeight: true
        Layout.fillWidth: root.compact
        Layout.preferredWidth: root.compact ? -1 : navWidth
        Layout.minimumWidth: root.compact ? 0 : navWidth
        Layout.maximumWidth: root.compact ? Number.POSITIVE_INFINITY : navWidth
        z: 2
        Item {
            id: navVisual
            anchors { top: parent.top; bottom: parent.bottom; left: parent.left }
            width: root.compact ? parent.width : dockMotion.visualWidth
            clip: true
            visible: !overlay.visible

            Rectangle {
                anchors.fill: parent
                color: Theme.navGround
            }

            // The panel slides out from under the rail with its content (S3).
            Sidebar {
                id: sidebar
                contextEnabled: root.mailContentActive
                anchors { top: parent.top; bottom: parent.bottom; left: parent.left }
                width: fill ? parent.width : Theme.sidebarWidth
                fill: root.compact
                transform: Translate { x: root.compact ? 0 : dockMotion.panelShift }
                enabled: root.workspaceActive && (root.compact || (root.docked && root.sidebarExpanded)) && !overlay.visible
                visible: root.compact || dockMotion.visualWidth > 0
                accounts: root.sidebarAccounts
                selectedAccount: root.scope
                selectedKey: root.mailbox
                selectedFolder: root.folder
                unified: root.newTotal
                outbox: root.nav.outbox
                // The header gives up its space as the account name flies to the list.
                headerReveal: root.docked && root.scopeFlightNeeded ? dockMotion.progress : 1
                titleHidden: scopeFlight.visible
                onComposeClicked: root.compose.newMessage()
                onMailboxActivated: (account, key, folderName) => {
                    root.go(account, key, folderName)
                    root.showPage(1)
                }
                onAccountToggled: (index, open) => root.setOpen(root.nav.accounts[index].id, open)
            }
        }
    }

    // One account's name lives in the docked panel's header while the panel shows, and in the list's
    // eyebrow while it does not. As the panel opens or closes, the name flies between the two (like
    // an iOS large title): each frame it sits between the two live places, eased by the dock's own
    // progress, and grows or shrinks from the panel title's style to the eyebrow's, the two styles
    // crossfading as they scale. Both islands make room or give it back under it.
    readonly property bool scopeFlightNeeded: list.scopeName !== ""
    Item {
        id: scopeFlight
        // Above the panes, not one of them (the frame's children are its panes).
        parent: root
        anchors.fill: parent
        z: 4
        visible: root.docked && root.scopeFlightNeeded && dockMotion.moving && Theme.motionScale > 0
        // 0 in the panel's header, 1 in the list's eyebrow.
        readonly property real t: 1 - dockMotion.progress
        // A place in the shell, summed from the item's own x and y and every parent's: reading
        // each one makes the binding follow the layout, so it is current in the frame the layout
        // moves them, never one frame behind. Transforms are left out on purpose: the panes do not
        // translate with the live dock, and the panel's slide under the rail is not where its title
        // reads, so the name leaves from (and lands on) the title's place in the panel.
        function place(item, t) {
            let x = 0, y = 0
            for (let at = item; at && at !== root; at = at.parent) {
                x += at.x
                y += at.y
            }
            return Qt.point(x, y)
        }
        function mix(from, to) { return from + (to - from) * t }
        readonly property real scale: Theme.text.labelSm.font.pixelSize / Theme.text.subtitle.font.pixelSize
        // The two styles trade places in the middle of the flight, not along all of it, so the
        // label never reads as two.
        readonly property real swap: Math.min(1, Math.max(0, (t - 0.35) / 0.3))

        AccountMark {
            readonly property point from: scopeFlight.place(sidebar.titleMark, scopeFlight.t)
            readonly property point to: scopeFlight.place(list.scopeMark, scopeFlight.t)
            x: scopeFlight.mix(from.x, to.x)
            y: scopeFlight.mix(from.y, to.y)
            tone: Math.max(1, list.scopeTone)
        }
        Item {
            readonly property point from: scopeFlight.place(sidebar.titleLabel, scopeFlight.t)
            readonly property point to: scopeFlight.place(list.scopeLabel, scopeFlight.t)
            x: scopeFlight.mix(from.x, to.x)
            y: scopeFlight.mix(from.y, to.y)
            Label {
                style: Theme.text.subtitle
                text: list.scopeName
                opacity: 1 - scopeFlight.swap
                transformOrigin: Item.TopLeft
                scale: scopeFlight.mix(1, scopeFlight.scale)
            }
            Label {
                style: Theme.text.labelSm
                color: Theme.fgMuted
                text: list.scopeName
                opacity: scopeFlight.swap
                transformOrigin: Item.TopLeft
                scale: scopeFlight.mix(1 / scopeFlight.scale, 1)
            }
        }
    }

    // S10, medium windows: the panel floats over the list, beside the rail, with no scrim (S4). A
    // choice closes it; Esc or a click outside closes it too.
    T.Popup {
        id: overlay
        parent: root
        property Item opener
        property bool restoreOpener: true
        property int focusReason: Qt.TabFocusReason
        property bool requested: false
        property real slide: 0
        readonly property real progress: Theme.motionScale ? slide : requested ? 1 : 0
        onAboutToShow: requested = true
        onAboutToHide: requested = false
        // 12 px from the rail edge and a fade (S4).
        x: (progress - 1) * 12
        opacity: progress
        width: Theme.sidebarWidth
        height: root.height
        modal: true
        padding: 0
        closePolicy: T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutside
        focus: true
        // A click outside closes the panel and goes no further; nothing dims.
        T.Overlay.modal: Item {}
        enter: Transition {
            NumberAnimation {
                target: overlay; property: "slide"; to: 1
                duration: Theme.duration.base * (1 - overlay.slide) * Theme.motionScale
                easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
            }
        }
        exit: Transition {
            NumberAnimation {
                target: overlay; property: "slide"; to: 0
                duration: Theme.duration.exit * overlay.slide * Theme.motionScale
                easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
            }
        }
        onOpened: {
            // MediumOverlay: the focus goes to the selected item.
            sidebarOver.item?.focusCurrent(focusReason)
        }
        onClosed: {
            if (root.mailContentActive && root.visible && restoreOpener) {
                if (opener?.visible && opener.enabled) opener.forceActiveFocus(focusReason)
                else root.focusPage(focusReason)
            }
            opener = null
        }
        function finishChoice() {
            restoreOpener = false
            close()
        }
        background: Item {
            Surface {
                anchors { fill: parent; topMargin: Theme.islands ? 6 : 0; bottomMargin: Theme.islands ? 6 : 0; rightMargin: Theme.islands ? 6 : 0 }
                level: Theme.shadow.popover
                radius: Theme.islands ? Theme.radiusMd : 0
                color: Theme.islands ? Theme.island : Theme.navGround
            }
        }
        // The drawer's sidebar exists only while the drawer shows: a wide window never opens it.
        contentItem: Loader {
            id: sidebarOver
            active: overlay.visible
            readonly property bool folderMenuOpen: item?.folderMenuOpen ?? false
            sourceComponent: Sidebar {
                // Qt gives the active modal popup its own shortcut context, including during exit.
                Shortcut {
                    sequence: "L"
                    enabled: root.mailContentActive && overlay.visible && !root.globalMenusOpen
                    onActivated: root.toggleSidebar()
                }
                contextEnabled: root.mailContentActive
                accounts: root.sidebarAccounts
                selectedAccount: root.scope
                selectedKey: root.mailbox
                selectedFolder: root.folder
                unified: root.newTotal
                outbox: root.nav.outbox
                onComposeClicked: { overlay.finishChoice(); root.compose.newMessage() }
                onMailboxActivated: (account, key, folderName) => { overlay.finishChoice(); root.go(account, key, folderName) }
                onAccountToggled: (index, open) => root.setOpen(root.nav.accounts[index].id, open)
            }
        }
    }

    readonly property bool globalMenusOpen: moreMenu.visible || sidebar.folderMenuOpen || sidebarOver.folderMenuOpen || commands.opened
    function openGlobalMore(button, workspacePage) {
        moreMenu.workspacePage = workspacePage
        moreMenu.opener = button
        moreMenu.restoreOpener = true
        moreMenu.popup(button, button.width + Theme.space2, Math.min(0, button.Window.window.height - button.mapToItem(null, 0, 0).y - moreMenu.implicitHeight - Theme.space2))
        if (button.visualFocus) moreMenu.makeCurrent(0)
    }
    function openCommandPalette() { commands.openPalette() }
    function openShortcutSheet() { commands.openShortcuts() }

    AppCommands {
        id: commands
        parent: root
        shell: root
    }
    Menu {
        id: moreMenu
        objectName: "sidebarMoreMenu"
        property Item workspacePage
        property Item opener
        property bool restoreOpener: true
        onClosed: if (restoreOpener && opener?.visible && opener.enabled) opener.forceActiveFocus()
        MenuItem { text: qsTr("Command palette"); icon.name: "command"; kbd: "Ctrl K"; onTriggered: { moreMenu.restoreOpener = false; Qt.callLater(() => moreMenu.workspacePage ? moreMenu.workspacePage.openPalette() : root.openCommandPalette()) } }
        MenuItem { text: qsTr("Keyboard shortcuts"); icon.name: "keyboard"; kbd: "?"; onTriggered: { moreMenu.restoreOpener = false; Qt.callLater(() => moreMenu.workspacePage ? moreMenu.workspacePage.openShortcuts() : root.openShortcutSheet()) } }
        MenuSeparator {}
        // updates.md: "Update now" (U15) or "Restart to update" (U5, U11, P4) above Quit.
        MenuItem {
            objectName: "moreUpdateItem"
            readonly property string updateAction: root.updates?.menuAction ?? ""
            visible: updateAction !== ""
            height: visible ? implicitHeight : 0
            text: updateAction === "update" ? qsTr("Update now") : qsTr("Restart to update")
            icon.name: "download"
            meta: root.updates?.newVersion ?? ""
            onTriggered: {
                moreMenu.restoreOpener = false
                if (updateAction === "update") root.updates.aboutRequested("updateNow")
                else root.updates.restart()
            }
        }
        MenuItem { text: qsTr("Quit"); kbd: "Ctrl Q"; onTriggered: if (compose.mayQuit()) compose.quit() }
    }

    // The list width people chose, kept between runs (~/.config/Hyperbox/Hyperbox.conf).
    Settings {
        category: "window"
        property alias listWidth: list.paneWidth
    }

    // Focus: Esc that the search field does not use (no query) and a click on an empty area move
    // the keyboard focus to the list, out of the field.
    // With threads checked, Esc first closes an opened thread (back to the summary), then
    // clears the checks; menus and the palette close themselves first.
    Keys.onEscapePressed: event => {
        if (!mailContentActive) { event.accepted = false; return }
        if (compact && page === 0) { showPage(lastMailPage); return }
        if (selecting && openedThread >= 0) {
            openedThread = -1
            if (compact && page === 2) showPage(1)
        }
        else inbox.clearChecked()
        list.listView.forceActiveFocus()
    }
    TapHandler {
        enabled: root.mailContentActive
        onTapped: if (list.search.input.activeFocus) list.listView.forceActiveFocus()
    }
    Binding {
        target: list.search
        property: "clearable"
        value: true
    }

    // Search (artboards Search and SearchEmpty): operators become chips, the rest is free text.
    readonly property string query: (list.search.chips.join(" ") + " " + list.search.text).trim()
    property var searchReturn: null
    property string appliedQuery: ""
    function applySearch() {
        if (appliedQuery === query) return
        if (!inbox.searching && query) {
            searchReturn = {thread: currentThread, offset: list.listView.contentY - list.listView.originY}
        }
        if (query) list.currentIndex = -1
        appliedQuery = query
        inbox.setQuery(query)
    }
    onQueryChanged: {
        pendingThread = -1
        if (compact) navigation.next = []
        runQuery.restart()
        if (query) askServer.restart()
        else askServer.stop()
    }
    Timer {
        id: runQuery
        interval: 0 // coalesce chip and field edits in the same input event
        onTriggered: root.applySearch()
    }
    Timer {
        id: askServer
        interval: 1000
        onTriggered: { root.applySearch(); inbox.searchServer() }
    }
    Connections {
        target: list.search.input
        function onAccepted() {
            askServer.stop()
            root.applySearch()
            inbox.searchServer()
        }
    }
    readonly property var searchState: JSON.parse(inbox.serverSearchJson || "{}")
    readonly property var searchAccounts: searchState.accounts || []
    readonly property var pendingSearch: searchAccounts.filter(a => a.state === "busy")
    readonly property var finishedSearch: searchAccounts.filter(a => a.state === "done")
    readonly property var failedSearch: searchAccounts.filter(a => a.state !== "done" && a.state !== "busy")
    function searchNames(accounts) {
        if (accounts.length > 2) return qsTr("%1 accounts").arg(accounts.length)
        if (accounts.length === 2) return qsTr("%1 and %2").arg(accounts[0].name).arg(accounts[1].name)
        return accounts.length ? accounts[0].name : qsTr("mail servers")
    }
    // What the search covered on this computer: some bodies may not be here yet (old-mail.md
    // S2); offline, the server cannot cover them (S4).
    readonly property string searchedHere: inbox.missingBodies > 0
        ? qsTr("Searched this computer. Some message text is not downloaded yet.") : qsTr("Searched this computer")
    readonly property bool searchOffline: inbox.missingBodies > 0 && finishedSearch.length === 0
        && (failedSearch.some(a => a.state === "offline") || problem?.state === "offline")
    readonly property string searchProgress: qsTr("Searching %1…").arg(searchNames(pendingSearch))
    readonly property string searchStatus: {
        if (inbox.queryError) return inbox.queryError
        if (inbox.folderError) return inbox.folderError
        if (searchState.prepareError) return qsTr("Could not read search results from this computer.")
        if (searchState.busy) return searchProgress
        const found = finishedSearch.length
        const searched = found ? qsTr("Searched this computer and %1").arg(searchNames(finishedSearch)) : root.searchedHere
        if (!failedSearch.length) return searchState.capped ? searched + " · " + qsTr("First 200 server matches per account") : searched
        const issue = failedSearch[0]
        const details = issue.state === "auth" ? qsTr("Sign in to %1 to search its mail.").arg(issue.name)
            : issue.state === "wait" ? qsTr("%1 asked Hyperbox to wait until %2.").arg(issue.name).arg(new Date(issue.retryAt).toLocaleTimeString(Format.locale, Locale.ShortFormat))
            : issue.state === "unsupported" ? (issue.reason || qsTr("%1 does not support this search.").arg(issue.name))
            : issue.state === "offline" ? qsTr("%1 is offline.").arg(issue.name)
            : qsTr("Could not search %1.").arg(issue.name)
        return searched + " · " + details
    }
    Connections {
        target: list.search
        // "from:stripe " becomes a chip when the operator is finished with a space.
        function onTextChanged() {
            const m = list.search.text.match(/^(.*?)(-?[a-z]+:\S+) $/)
            if (m) {
                list.search.chips = list.search.chips.concat([m[2]])
                list.search.text = m[1]
            }
        }
        function onCleared() { list.search.chips = [] }
    }

    ListPane {
        id: list
        enabled: root.mailContentActive
        island: root.islands
        Layout.topMargin: root.islandGap
        Layout.bottomMargin: root.islandGap
        Layout.rightMargin: root.islandGap
        transform: Translate { x: root.docked ? dockMotion.offset : 0 }
        // Compact: the list page, full width, with the way back to Mailboxes (artboard Narrow).
        // Medium under 1024 px: it may go to list-width-tight.
        visible: !root.compact || root.page === 1
        Layout.minimumWidth: root.compact ? 0 : root.tight ? Theme.listWidthTight : Theme.listWidthMin
        Layout.maximumWidth: root.compact ? Number.POSITIVE_INFINITY : list.chosenWidth
        back: root.compact ? qsTr("Mailboxes") : ""
        onBackClicked: navigation.back()
        onThreadOpened: (index, previousIndex) => root.openPage(index, previousIndex)
        // "Search Legal" in a folder, "Search Work" in one account's mailbox (sidebar.md S3).
        search.placeholderText: root.folder ? qsTr("Search %1").arg(root.folder)
            : root.scopeAccount && !root.singleAccount ? qsTr("Search %1").arg(root.scopeAccount.name)
            : qsTr("Search mail")
        // The account eyebrow over the title in one account (S3, S4).
        scopeName: root.scopeAccount && !root.singleAccount ? root.scopeAccount.name : ""
        // The docked panel names the account while it shows; the name flies here as it closes.
        scopeReveal: root.docked ? 1 - dockMotion.progress : 1
        scopeHidden: scopeFlight.visible
        scopeTone: root.scopeAccount?.tone ?? 0
        photoResolver: SenderPhoto {
            gravatar: root.gravatar
            companyLogos: root.companyLogos
        }
        selecting: root.selecting
        contextThread: actions.outlinedThread
        onToggleRequested: index => inbox.toggleChecked(index)
        onRangeRequested: (from, to) => {
            inbox.checkRange(from, to)
            list.currentIndex = to
        }
        onCheckDragStarted: index => inbox.beginCheckDrag(index)
        onCheckDragMoved: index => inbox.checkDragTo(index)
        onOpenRequested: index => {
            root.openedThread = inbox.threadId(index)
            if (root.readerOnScreen) markRead.restart()
        }
        onThreadMenuRequested: (id, anchor, x, y, keyboard) => actions.showThread(id, anchor, x, y, keyboard)
        // Within 100 px of the end, or no scrolling at all: 50 more (local first, then the
        // server), as in GNOME Geary.
        function nearEnd() {
            const v = listView
            if (visible && v.height > 0 && v.contentY - v.originY + v.height >= v.contentHeight - 100)
                inbox.loadMore()
        }
        Connections {
            target: list.listView
            function onContentYChanged() { list.nearEnd() }
            function onContentHeightChanged() { list.nearEnd() }
            function onHeightChanged() { list.nearEnd() }
        }
        resizable: !root.compact
        title: inbox.searching ? qsTr("Search") : root.mailboxTitle
        meta: inbox.searching ? (inbox.threadCount === 1 ? qsTr("1 result") : qsTr("%1 results").arg(inbox.threadCount)) : ""
        model: root.draftsView ? draftRows : root.outboxView ? outboxRows : inbox
        plainRows: root.draftsView || root.outboxView
        replyDraftThreads: draftRows.replyThreads
        onRowActivated: index => {
            if (root.outboxView && root.compact) root.showPage(2)
            if (!root.draftsView || index < 0 || index >= draftRows.count) return
            const row = draftRows.get(index)
            root.draftReaderThread = -1
            if (row.draftId) compose.resumeDraft(row.draftId)
            else Composer.openServerDraft(row.serverMessage)
        }
        currentIndex: -1
        serverGroup: inbox.searching && root.searchState.remote > 0
        listEnd: !root.draftsView && !root.outboxView && !inbox.searching ? listEndLine : null
        resultsFooter: inbox.searching && !inbox.queryError
            && (root.searchState.busy || root.failedSearch.length || root.searchState.prepareError || root.searchState.more) ? searchFeedback : null
        syncActivities: root.syncActivities
        footerStart: root.outboxView && root.outboxFailed > 0 ? qsTr("%n not sent", "", root.outboxFailed)
            : inbox.searching ? (root.searchOffline ? qsTr("Offline. Searched this computer only. Some message text is not downloaded yet.")
            : root.searchState.busy ? root.searchedHere : root.searchStatus)
            : syncActivities.length ? qsTr("Syncing…")
            : root.problem !== null && root.problem.state === "busy" && root.problem.retryAt > 0
                && root.viewStatus === "Waiting for the server"
            ? qsTr("%1 asks us to wait. Syncing goes on at %2.").arg(root.problem.name)
                .arg(new Date(root.nextTryAt(root.problem, nextTryClock.now)).toLocaleTimeString(Format.locale, Locale.ShortFormat))
            : root.fixStatus !== "" ? root.fixStatus
            : root.viewStatus
        // Search over what is downloaded (old-mail.md S2, S4).
        footerIcon: inbox.searching && root.searchOffline ? "wifi-off" : ""
        footerTip: inbox.searching && inbox.missingBodies > 0
            ? qsTr("Hyperbox downloads message text in the background: %1 messages left.").arg(inbox.missingBodies.toLocaleString(Format.locale, "f", 0)) : ""
        footerTone: root.outboxView ? (root.outboxFailed > 0 ? "danger" : "")
            : inbox.queryError || (!inbox.searching && root.fixStatus !== "") ? "danger"
            : !inbox.searching && (root.viewStatus === "Offline" || root.viewStatus === "Sync failed") ? "warning" : ""
        // The unread count is in the header; the footer counts threads ("1 of 16 threads" while
        // a Show only filter is on).
        footerEnd: root.outboxView ? qsTr("%n waiting", "", outboxRows.count)
            : inbox.searching || root.draftsView ? qsTr("Newest first")
            : root.firstSyncs.length > 0
            ? qsTr("%1 threads so far").arg(inbox.threadCount.toLocaleString(Format.locale, "f", 0))
            : listOptions.filtering
            ? qsTr("%1 of %2 threads").arg(inbox.shownCount.toLocaleString(Format.locale, "f", 0)).arg(inbox.threadCount.toLocaleString(Format.locale, "f", 0))
            : inbox.threadCount === 1 ? qsTr("1 thread") : qsTr("%1 threads").arg(inbox.threadCount.toLocaleString(Format.locale, "f", 0))
        count: inbox.searching || root.draftsView || root.outboxView || inbox.unreadCount === 0 ? ""
            : qsTr("%1 unread").arg(inbox.unreadCount.toLocaleString(Format.locale, "f", 0))
        // View options (HB-132). The Drafts list is its own model: no options there yet.
        viewOptions: !root.draftsView && !root.outboxView
        viewModified: listOptions.modified
        viewOpen: listOptions.opened
        onViewOptionsToggled: listOptions.toggle()
        filterChips: root.draftsView || root.outboxView ? [] : listOptions.chips
        onFilterToggled: (name, on) => listOptions.setFilter(name, on)
        filterEnd: root.draftsView || root.outboxView ? "" : listOptions.endLine
        onShowAllRequested: listOptions.showAll()
        grouped: !root.draftsView && !root.outboxView && listOptions.group !== "none"
        groups: JSON.parse(inbox.groupsJson || "[]")
        // A filter that matches nothing shows only its end line, never the mailbox's empty state.
        emptyState: root.outboxView || (listOptions.filtering && !root.draftsView) ? null : inbox.searching ? (inbox.queryError || inbox.folderLoading || root.searchState.busy
            || (root.searchState.eligible && !root.searchState.started && !root.searchState.settled) ? null : noMatches) : root.problem !== null || inbox.folderError ? noMailYet
            : root.mailbox === "inbox" && root.folder === "" && root.scope < 0 ? inboxClear : mailboxEmpty
        loading: root.firstLoad
        skeletonDelay: root.localRead ? 0 : Theme.timing.delaySkeleton

        // .hb-listpane slot: padding 0 12px 10px.
        afterHead: [
            // HB-079: an account that cannot sync, why, and when it tries again (artboard Offline).
            Banner {
                id: offline
                // A server wait is not a failure (triage.md H8): the footer and the reader say it.
                // "Do not trust" on Bridge's new certificate removes it (FixBridgeCert declinedMail);
                // the footer and the rail badge stay.
                shown: !inbox.searching && (root.problem ? root.problem.state !== "busy" && !root.problem.declined : inbox.folderError.length > 0)
                Layout.fillWidth: true
                Layout.leftMargin: 12
                Layout.rightMargin: 12
                Layout.bottomMargin: 10
                // HB-238: a problem that the account page fixes says so: danger, and "Fix".
                tone: root.problem?.fix ? "danger" : "warning"
                primary: !!root.problem?.fix
                text: root.problem === null ? inbox.folderError : (root.problem.reason + " " + root.nextTry(root.problem, nextTryClock.now)).trim()
                action: root.problem?.fix === "bridgeCert" ? qsTr("Review") : root.problem?.fix ? qsTr("Fix")
                    : root.problem?.state === "signIn" ? qsTr("Open Settings") : qsTr("Retry")
                onActionClicked: {
                    if (root.problem?.fix || root.problem?.state === "signIn") root.openAccountSettings(root.problem.id)
                    else inbox.retryFolder(root.problem ? root.problem.id : -1)
                }
                Timer {
                    id: nextTryClock
                    property real now: Date.now()
                    running: (root.problem !== null && root.problem.retryAt > 0) || root.failedSearch.some(a => a.state === "wait")
                    interval: 1000
                    repeat: true
                    triggeredOnStart: true
                    onTriggered: now = Date.now()
                }
            },
            // Ctrl A (artboard Selection, state all): every loaded thread is checked. The offer
            // to select the whole mailbox waits for the bulk-by-query contract (HB-130).
            Rectangle {
                visible: root.selecting && inbox.checkedCount > 1 && inbox.checkedCount === list.listView.count
                Layout.fillWidth: true
                Layout.leftMargin: 12
                Layout.rightMargin: 12
                Layout.bottomMargin: 10
                // .hb-selall: padding 8px 12px, radius-md, surface-raised; 400 12px/16px fg-muted.
                implicitHeight: allText.implicitHeight + 16
                radius: Theme.radiusMd
                color: Theme.surfaceRaised
                Label {
                    id: allText
                    anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; leftMargin: 12; rightMargin: 12 }
                    style: Theme.text.caption
                    color: Theme.fgMuted
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    font.features: { "tnum": 1 }
                    text: qsTr("All %1 threads in view are selected.").arg(inbox.checkedCount.toLocaleString(Format.locale, "f", 0))
                }
            }
        ]
    }
    // When the account tries again: "Next try in 42 s." from the server's wait, repeated while
    // the server says the same; empty when the wait is not known.
    function nextTry(account, now) {
        if (account.retryAt <= 0) return ""
        const at = nextTryAt(account, now)
        const seconds = Math.ceil((at - now) / 1000)
        return seconds <= 90 ? qsTr("Next try in %1 s.").arg(seconds)
            : qsTr("Next try at %1.").arg(new Date(at).toLocaleTimeString(Format.locale, Locale.ShortFormat))
    }
    // The next try in ms: the server's wait, repeated while the server says the same.
    function nextTryAt(account, now) {
        const every = account.retryEvery * 1000
        let at = account.retryAt
        if (at <= now && every > 0) at += Math.ceil((now - at + 1) / every) * every
        return at
    }
    // The header of a thread from its list row: { subject, tone, account, address }, or null.
    function rowHeader(thread) {
        const row = inbox.rowOf(thread)
        if (row < 0) return null
        const index = inbox.index(row, 0)
        // Roles from Qt.UserRole in ThreadListModel's order: subject 2, accountId 12.
        const account = root.accounts.find(a => a.id === inbox.data(index, 0x0100 + 12))
        return { subject: inbox.data(index, 0x0100 + 2), tone: account?.tone ?? 1,
                 account: account?.name ?? "", address: account?.address ?? "" }
    }
    // HB-134: the list's end (artboard OldMail, old-mail.md Part 1).
    readonly property var listEnd: JSON.parse(inbox.listEndJson || "{}")
    // J on the last row: the cursor moves to the first older row when it arrives.
    property bool nextWaits: false
    function next() {
        const v = list.listView
        if (v.currentIndex < v.count - 1 || v.count === 0) {
            v.incrementCurrentIndex()
        } else if (!root.draftsView && !inbox.searching) {
            root.nextWaits = true
            inbox.loadMore()
        }
    }
    Connections {
        target: inbox
        function onRowsInserted(parent, first, last) {
            if (root.nextWaits && first > list.currentIndex) {
                root.nextWaits = false
                list.currentIndex = first
                list.listView.positionViewAtIndex(first, ListView.Contain)
            }
        }
    }
    onListEndChanged: if (listEnd.state !== "loading" && listEnd.state !== "") nextWaits = false
    Component {
        id: listEndLine
        ListEnd {
            // A Show only filter has its own end line; an empty list shows its empty state or
            // the first load's skeleton.
            readonly property string wanted: root.listEnd.state ?? ""
            state: wanted === "end" && list.filterEnd !== "" ? ""
                : list.listView.count === 0 && (wanted !== "loading" || list.showsSkeleton) ? "" : wanted
            mailbox: root.scope < 0 && root.mailbox === "inbox" && root.folder === "" ? "" : root.mailboxTitle
            account: root.listEnd.account ?? ""
            signInAccount: root.listEnd.signIn ?? ""
            provider: root.listEnd.provider ?? ""
            retryAt: root.listEnd.retryAt ?? 0
            density: list._rowDensity
            onRetryClicked: inbox.retryFolder(root.listEnd.accountId)
            onSignInClicked: root.openAccountSettings(root.listEnd.accountId)
        }
    }
    // HB-079: a sync that finished with no thread (artboard InboxClear).
    Component {
        id: inboxClear
        EmptyState {
            emptyBox: true
            title: qsTr("Inbox clear")
            body: root.syncedAt > 0
                ? qsTr("Nothing new since %1. New mail will show up here.").arg(new Date(root.syncedAt).toLocaleTimeString(Format.locale, Locale.ShortFormat))
                : qsTr("New mail will show up here.")
            actions: [{ label: qsTr("Compose"), icon: "pencil", kbd: "C" }]
            onActionClicked: compose.newMessage()
        }
    }
    // HB-059: an empty mailbox (reading.md "Mailboxes"), and one account's empty Inbox (S7,
    // artboard AccountClear).
    Component {
        id: mailboxEmpty
        EmptyState {
            readonly property string name: root.scopeAccount ? root.scopeAccount.name : ""
            readonly property int othersUnread: root.nav.unified - (root.scopeAccount ? root.scopeAccount.unread : 0)
            readonly property string since: root.syncedAt > 0
                ? new Date(root.syncedAt).toLocaleTimeString(Format.locale, Locale.ShortFormat) : ""
            // The key "" is a folder: setMailbox sets it before the folder's name.
            readonly property var words: root.folder !== "" || root.mailbox === ""
                ? { icon: "folder", title: qsTr("Nothing in %1").arg(root.mailboxTitle), body: "" }
                : ({
                    inbox: root.singleAccount
                        ? { box: true, title: qsTr("Inbox clear"), body: since ? qsTr("Nothing new since %1. New mail will show up here.").arg(since) : qsTr("New mail will show up here.") }
                        : { box: true, title: qsTr("%1 is clear").arg(name),
                            body: (since ? qsTr("Nothing new in %1 since %2.").arg(name).arg(since) : qsTr("Nothing new in %1.").arg(name))
                                + (othersUnread > 0 ? "\n" + qsTr("Other accounts have %1 unread.").arg(othersUnread) : "") },
                    starred: { icon: "star", title: qsTr("No starred threads"), body: qsTr("Star a thread to keep it here.") },
                    sent: { icon: "send", title: qsTr("Nothing sent yet"), body: qsTr("Mail you send shows up here.") },
                    drafts: { icon: "file", title: qsTr("No drafts"), body: qsTr("Drafts you start are saved here.") },
                    archive: { icon: "archive", title: qsTr("Archive is empty"), body: qsTr("Archived threads are kept here.") },
                    trash: { icon: "trash", title: qsTr("Trash is empty"), body: qsTr("Deleted threads stay here until the server removes them.") },
                    spam: { icon: "shield", title: qsTr("No spam"), body: "" }
                })[root.mailbox]
            // A clear inbox shows the empty box.
            emptyBox: words.box === true
            icon: words.icon ?? ""
            title: words.title
            body: words.body
            actions: root.mailbox === "inbox" && !root.singleAccount && othersUnread > 0
                ? [{ label: qsTr("Go to Unified Inbox"), kbd: "G I" }] : []
            onActionClicked: root.go(-1, "inbox", "")
        }
    }
    // HB-079: no thread, and an account cannot sync (LoadingEmptyKit, offline pane); the banner
    // above says why.
    Component {
        id: noMailYet
        EmptyState {
            icon: "inbox"
            title: root.problem ? qsTr("No mail here yet") : qsTr("Could not load %1").arg(root.mailboxTitle)
            body: root.problem ? qsTr("Mail shows up here when %1 answers.").arg(root.problem.name) : ""
        }
    }
    Component {
        id: searchFeedback
        RowLayout {
            width: list.listView.width
            spacing: 8
            Item { Layout.preferredWidth: 4 }
            Spinner {
                size: 14
                decorative: true
                visible: root.searchState.busy && moving
            }
            Label {
                Layout.fillWidth: true
                Layout.topMargin: 8
                Layout.bottomMargin: 8
                style: Theme.text.caption
                color: Theme.fgMuted
                text: root.searchState.busy || root.failedSearch.length || root.searchState.prepareError ? root.searchStatus : ""
                wrapMode: Text.Wrap
            }
            Button {
                visible: !root.searchState.busy && (root.searchState.prepareError ||
                    root.failedSearch.some(a => a.state === "failed" || a.state === "offline" || a.state === "wait"))
                variant: "ghost"
                size: "sm"
                text: qsTr("Retry")
                enabled: root.searchState.prepareError || root.failedSearch.some(a => a.state === "failed" || a.state === "offline"
                    || (a.state === "wait" && nextTryClock.now >= a.retryAt))
                onClicked: inbox.searchServer()
            }
            Button {
                readonly property var account: root.failedSearch.find(a => a.state === "auth")
                visible: !root.searchState.busy && !!account
                variant: "ghost"
                size: "sm"
                text: qsTr("Sign in")
                onClicked: root.openAccountSettings(account.id)
            }
            Button {
                visible: !root.searchState.busy && !!root.searchState.more
                variant: "ghost"
                size: "sm"
                text: qsTr("Show more from the server")
                onClicked: inbox.moreServerResults()
            }
            Item { Layout.preferredWidth: 4 }
        }
    }
    Component {
        id: noMatches
        EmptyState {
            icon: "search"
            title: qsTr("No mail matches")
            body: root.finishedSearch.length ? qsTr("Nothing on this computer or on %1 matched this search.").arg(root.searchNames(root.finishedSearch)) : qsTr("Nothing on this computer matches this search.")
            actions: [{ label: qsTr("Clear search"), kbd: "Esc", ghost: true }]
            onActionClicked: {
                list.search.text = ""
                list.search.chips = []
            }
        }
    }

    // F15 and F18: after an account is added, until a thread is picked (artboards ImapFirstSync,
    // ImapDone); HB-079: in a first load. It takes the reader's place, with the reader's width
    // rule. HB-079: also with no thread while an account cannot sync.
    Item {
        id: addedPane
        enabled: root.mailContentActive
        Layout.topMargin: root.islandGap
        Layout.bottomMargin: root.islandGap
        Layout.rightMargin: root.islandGap
        transform: Translate { x: root.docked ? dockMotion.offset : 0 }
        visible: root.readerSlot && root.addedWanted
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.minimumWidth: root.readerMinimumWidth
        Layout.preferredWidth: root.readerMinimumWidth
        EmptyState {
            anchors.centerIn: parent
            readonly property bool syncing: root.firstSyncs.length > 0 || root.firstLoad
            readonly property bool ready: root.showAdded && !syncing
            readonly property string waiting: root.showWaiting ? root.problem.state : ""
            readonly property string account: root.problem ? root.problem.name : ""
            icon: ready ? "check" : waiting === "offline" ? "wifi-off" : waiting === "busy" ? "clock"
                : waiting === "failed" ? "alert" : "inbox"
            title: ready ? qsTr("%1 is ready").arg(root.addedAccount)
                : waiting === "offline" ? qsTr("You are offline")
                : waiting === "busy" ? qsTr("Waiting for %1").arg(account)
                : waiting === "signIn" ? qsTr("Sign in to %1").arg(account)
                : waiting === "failed" ? qsTr("%1 could not sync").arg(account)
                : qsTr("Pick a thread")
            readonly property bool calendars: ready && root.addedCalendars.length > 0
            body: calendars ? qsTr("Your %1 mail and %n calendars are on this computer.", "", root.addedCalendars.length).arg(root.addedAccount)
                : ready ? qsTr("Your %1 mail is on this computer. Pick a thread, or add another account.").arg(root.addedAccount)
                : waiting === "offline" ? qsTr("Your mail downloads when you reconnect. Then pick a thread to read it here.")
                : waiting === "busy" ? qsTr("%1 asked Hyperbox to wait. Your mail downloads when syncing goes on.").arg(account)
                : waiting === "signIn" ? qsTr("Open the account in Settings to sign in again.")
                : waiting === "failed" ? qsTr("Your mail downloads when the sync works again. Retry is above the list.")
                : qsTr("Mail shows up in the list as it downloads, newest first.")
            actions: calendars ? [{ label: qsTr("Open Calendar"), icon: "calendar" }, { label: qsTr("Add another account"), icon: "plus", ghost: true }]
                : ready ? [{ label: qsTr("Add another account"), icon: "plus" }] : []
            onActionClicked: index => {
                if (calendars && index === 0) root.calendarRequested(Qt.OtherFocusReason)
                else root.addAccount()
            }
            extra: calendars ? addedCalendars : null
        }
        Component {
            id: addedCalendars
            AddedCalendars {
                calendars: root.addedCalendars
                account: root.addedAccount
                tone: root.accounts.find(a => a.name === root.addedAccount)?.tone ?? 1
            }
        }
    }


    // Threads are checked: a calm summary takes the reader's place (artboard Selection), with
    // the reader's width rule, so the panes never shift.
    Rectangle {
        id: summaryPane
        enabled: root.mailContentActive
        Layout.topMargin: root.islandGap
        Layout.bottomMargin: root.islandGap
        Layout.rightMargin: root.islandGap
        transform: Translate { x: root.docked ? dockMotion.offset : 0 }
        visible: root.readerSlot && root.showSummary && !root.addedWanted
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.minimumWidth: root.readerMinimumWidth
        Layout.preferredWidth: root.readerMinimumWidth
        // Islands: the frame draws the island ground under it.
        color: root.islands ? "transparent" : Theme.canvas
        SelectionSummary {
            anchors.centerIn: parent
            count: inbox.checkedCount
            items: root.selection.deck ?? []
            detail: root.selectionDetail(root.selection)
        }
    }
    // "GitHub, Stripe and Linear, from Gmail and Fastmail."; after Ctrl A, "Every thread in
    // view, from …".
    function selectionDetail(s) {
        const join = names => names.length < 2 ? names.join("")
            : qsTr("%1 and %2").arg(names.slice(0, -1).join(", ")).arg(names[names.length - 1])
        const senders = s.senders ?? []
        const who = inbox.checkedCount > 1 && inbox.checkedCount === list.listView.count ? qsTr("Every thread in view")
            : senders.length > 3 ? qsTr("%1, %2, %3 and %n others", "", senders.length - 3).arg(senders[0]).arg(senders[1]).arg(senders[2])
            : join(senders)
        const accounts = (s.accounts ?? []).map(id => root.accounts.find(a => a.id === id)?.name).filter(n => !!n)
        return accounts.length && !root.singleAccount ? qsTr("%1, from %2.").arg(who).arg(join(accounts)) : who ? who + "." : ""
    }

    OutboxReader {
        id: outboxReader
        enabled: root.mailContentActive
        transform: Translate { x: root.docked ? dockMotion.offset : 0 }
        visible: root.readerSlot && root.outboxView
        Layout.minimumWidth: root.readerMinimumWidth
        Layout.preferredWidth: root.readerMinimumWidth
        readerPad: root.tight ? 24 : 40
        toolbar.back: root.compact
        message: root.outboxMessage
        account: root.accounts.find(a => a.id === message?.account) ?? null
        waiting: outboxRows.signIn.includes(message?.account ?? -1)
        onEditClicked: root.compose.undo(message.id)
        onDeleteClicked: root.compose.deleteOutbox(message.id)
        onRetryClicked: Composer.retry(message.id)
        onSignInClicked: root.openAccountSettings(message.account)
        Connections {
            target: outboxReader.toolbar
            function onBackClicked() { navigation.back() }
        }
    }
    Shortcut {
        sequence: "#"
        enabled: root.mailKeys && root.outboxView && outboxReader.message !== null && !outboxReader.busy
        onActivated: root.compose.deleteOutbox(outboxReader.message.id)
    }

    // The reader keeps its place when no Thread is open (an empty reader, as the SearchEmpty
    // artboard shows), so the panes never shift.
    ReaderPane {
        id: pane
        enabled: root.mailContentActive
        Layout.topMargin: root.islandGap
        Layout.bottomMargin: root.islandGap
        Layout.rightMargin: root.islandGap
        transform: Translate { x: root.docked ? dockMotion.offset : 0 }
        visible: root.readerSlot && !root.addedWanted && !root.showSummary && !root.outboxView
        Layout.minimumWidth: root.readerMinimumWidth
        Layout.preferredWidth: root.readerMinimumWidth
        readerPad: root.tight ? 24 : 40
        // The open thread's newest message, once its cards show (not the last thread's).
        anchor: root.threadShown === root.currentThread ? stack.newestCard : null
        topItem: y => stack.itemAt(y)
        // The compact reader page lays out again when it shows.
        onVisibleChanged: place()
        toolbar.back: root.compact
        // Reserve the toolbar row from selection so the cold preview starts at its final inset.
        toolbarVisible: root.currentThread >= 0
        toolbar.enabled: root.thread !== null
        toolbar.opacity: root.thread ? 1 : 0
        toolbar.place: actions.current && !actions.current.inInbox ? (actions.current.inTrash || actions.current.inSpam ? "trash" : "folder") : "inbox"
        toolbar.deleteAvailable: !(actions.current?.inTrash || actions.current?.inSpam)
        toolbar.starred: root.messages.some(m => m.starred)

        Connections {
            target: pane.toolbar
            function onBackClicked() { navigation.back() }
            function onArchiveClicked() { root.archive() }
            function onDeleteClicked() { root.trash() }
            function onMoreClicked() {
                const button = pane.toolbar.moreButton
                actions.showThread(root.currentThread, button, 0, button.height, false)
            }
            function onMoveClicked() { actions.runCurrent("move") }
            function onStarClicked() { root.toggleStar() }
        }
        ThreadHeader {
            // A thread that could not load (old-mail.md R8) keeps the header from its row.
            readonly property var row: root.thread === null && reader.failedThread >= 0
                && reader.failedThread === root.currentThread ? root.rowHeader(root.currentThread) : null
            visible: root.thread !== null || row !== null
            Layout.fillWidth: true
            subject: root.thread ? root.thread.subject : row?.subject ?? ""
            tone: root.thread ? root.thread.account.tone : row?.tone ?? 1
            account: root.thread ? root.thread.account.name : row?.account ?? ""
            address: root.thread ? root.thread.account.address : row?.address ?? ""
            folders: root.thread ? root.thread.folders : []
            starred: root.messages.some(m => m.starred)
        }
        // HB-079: a thread that takes longer than delay-skeleton to load (LoadingEmptyKit,
        // "Loading thread").
        ReaderLoadStatus {
            thread: root.currentThread
            reader: reader
            active: root.currentThread >= 0 && root.thread === null
            Layout.fillWidth: true
            Layout.topMargin: 14
        }
        // The messages (HB-060): plain and HTML mail, remote images, attachments.
        MessageStack {
            matchHtmlMail: root.matchHtmlMail
            activeThreadId: root.currentThread
            id: stack
            instantMotion: root.compact
            menusOpen: !root.mailContentActive || actions.menusOpen || root.globalMenusOpen || compose.sheet.visible
            onMessageMenuRequested: (message, anchor, x, y, keyboard) => actions.showMessage(message, anchor, x, y, keyboard)
            onComposeRequested: (kind, message) => compose.open(kind, message)
            replyMessage: compose.replyMessage
            replyLine: compose.replyLine
            onReplyLineOpened: compose.openLine()
            onReplyLineDiscarded: compose.discardLine()
            onReplyCloseRequested: compose.closeReply()
            onReplyRevealed: pane.stay()
            // A fold's step: the fold stays where it is (rule 5).
            onUnfolded: fold => pane.hold(fold)
            onSenderSearchRequested: address => root.searchSender(address)
            onSenderComposeRequested: address => compose.newMessageTo(address)
            Layout.fillWidth: true
            messages: root.messages
            accountId: root.thread?.account.id ?? -1
            provider: {
                const account = root.accounts.find(a => a.id === root.thread?.account.id)
                return !account || account.signIn === "google" ? "Gmail" : account.name
            }
            gravatar: root.gravatar
            companyLogos: root.companyLogos
            history: reading
            openMessages: root.openMessages
            offline: root.thread !== null && JSON.parse(MailService.offlineJson).includes(root.thread.account.address)
            blockRemoteImages: root.blockRemoteImages
            reader: reader
            flickable: pane.flickable
            // The person chose a message: the page stays where they are.
            onExpandClicked: id => { pane.stay(); root.openMessage(id) }
            onCollapseClicked: id => { pane.stay(); reading.setChoice("open", id, false) }
            onCopied: text => compose.showToast({ message: text })
            onNotice: text => compose.notify(text)
            onToast: (options, action) => compose.showToast(options, action)
            onOpenUrl: link => Qt.openUrlExternally(link)
            onCalendarRequested: root.calendarRequested(Qt.OtherFocusReason)
            onLaunchRequested: (file, ask) => desktopFiles.launch(file, ask)
            onFolderRequested: file => desktopFiles.showInFolder(file)
        }
        // Files go to the desktop through its portal; without one, through Qt.
        AttachmentFiles {
            id: desktopFiles
            onLaunchFailed: (file, folder) => Qt.openUrlExternally(folder ? String(file).replace(/\/[^/]*$/, "") : file)
        }
        // One reply box per thread: the bar hides while the thread has a box or a reply draft.
        ReplyBar {
            visible: root.thread !== null && !compose.replying && compose.replyLine === null
            Layout.fillWidth: true
            Layout.topMargin: 6
            name: root.messages.length ? root.messages[root.messages.length - 1].from.split(" ")[0] : ""
            canReplyAll: root.newestCanReplyAll
            forwardOffline: root.messages.length > 0 && stack.forwardBlocked(root.messages[root.messages.length - 1].id) !== ""
            onReplyClicked: compose.reply(false)
            onReplyAllClicked: compose.reply(true)
            onForwardClicked: compose.forward()
        }
    }
}
