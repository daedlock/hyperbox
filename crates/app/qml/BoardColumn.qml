import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// A column of the Board (MailBoard): the Inbox of one account, with its own rows and list end. It is
// the mail list of the app with no search and no row swipes (two fingers sideways scroll the board).
// The rows are always comfortable, the sender over the subject: a column is too narrow for both on
// one line. The board says the sync state once for all; a column speaks only for a problem of its own.
ListPane {
    id: column

    required property Item shell
    required property real accountId
    // { id, name, tone, unread, iconPath, letter, avatar }, or null while it leaves.
    readonly property var account: shell.nav.accounts.find(a => a.id === accountId) ?? null
    readonly property alias threads: inbox
    // The thread of the current row, or -1. From the row itself, as AppShell's `currentThread`.
    readonly property real currentThread: listView.currentItem?.model.threadId ?? -1
    // The rows of this account were read: a thread that is not here now is not in the Inbox's
    // newest rows.
    property bool localRead: false
    // This computer's mail did not read: no rows come until a retry. A folder that only the server
    // did not give still has its list end.
    readonly property bool readFailed: inbox.folderError !== "" && inbox.listEndJson === ""
    // Rows came in, or no more do: after the first read, each change and each older page.
    signal loaded()
    // A thread was checked or unchecked.
    signal checksChanged()

    Component.onCompleted: {
        inbox.setView(accountId, "inbox", "")
        showSends()
    }

    // The person's own replies on their way show in the column as in the Unified Inbox.
    function showSends() { inbox.setSending(shell.compose.sends.listSending) }
    Connections {
        target: column.shell.compose.sends
        function onListSendingChanged() { column.showSends() }
    }

    ThreadListModel {
        id: inbox
        onLoaded: {
            column.localRead = true
            column.loaded()
            Qt.callLater(column.nearEnd)
        }
        onRowsInserted: Qt.callLater(column.loaded)
        onListEndJsonChanged: Qt.callLater(column.loaded)
        onFolderErrorChanged: Qt.callLater(column.loaded)
        onSelectionJsonChanged: column.checksChanged()
        onSendingConverged: (thread, messageId) => column.shell.compose.sends.listConverged(thread, messageId)
        onNotice: text => column.shell.compose.notify(text)
    }
    MailStatus {
        // Not `status`: in a Loader's component that name is the Loader's own status.
        id: mailStatus
        threads: inbox
        scope: column.accountId
        place: qsTr("Inbox")
        accountSyncs: column.shell.accountSyncs
        firstSyncs: column.shell.accountSyncs.filter(a => a.id === column.accountId)
    }

    // Within 100 px of the end, or no scrolling at all: 50 more, as the mailbox list.
    function nearEnd() {
        const v = listView
        if (visible && v.height > 0 && v.contentY - v.originY + v.height >= v.contentHeight - 100)
            inbox.loadMore()
    }
    Connections {
        target: column.listView
        function onContentYChanged() { column.nearEnd() }
        function onContentHeightChanged() { column.nearEnd() }
        function onHeightChanged() { column.nearEnd() }
    }

    model: inbox
    currentIndex: -1
    title: account?.name ?? ""
    titleAccount: account
    count: inbox.unreadCount === 0 ? "" : qsTr("%1 unread").arg(inbox.unreadCount.toLocaleString(Format.locale, "f", 0))
    searchVisible: false
    density: "comfortable"
    narrow: true
    previews: shell.previews
    dimReadThreads: shell.dimReadThreads
    // Every row is from the column's account: no mark, and the bar takes no space for one.
    markAccounts: false
    accountStyle: "bar"
    photoResolver: shell.listPane.photoResolver
    replyDraftThreads: shell.listPane.replyDraftThreads
    sendRows: shell.sendRows
    contextThread: shell.readerActions.outlinedThread
    island: shell.islands
    onThreadMenuRequested: (id, anchor, x, y, keyboard) => shell.readerActions.showThread(id, anchor, x, y, keyboard)
    onRowRested: index => shell.prepareThread(inbox.threadId(index))

    // Multi-select goes over all columns: the board adds their checks up. The pointer takes the
    // current row and the focus along (a checkbox takes no focus itself), so the keys go on in the
    // column where the person checks.
    selecting: shell.selecting
    function follow(index) {
        currentIndex = index
        listView.forceActiveFocus(Qt.MouseFocusReason)
    }
    onToggleRequested: index => {
        inbox.toggleChecked(index)
        follow(index)
    }
    onRangeRequested: (from, to) => {
        inbox.checkRange(from < 0 ? to : from, to)
        follow(to)
    }
    onCheckDragStarted: index => {
        inbox.beginCheckDrag(index)
        follow(index)
    }
    onCheckDragMoved: index => inbox.checkDragTo(index)

    afterHead: AccountBanner {
        id: banner
        status: mailStatus
        folderError: inbox.folderError
        // With every account offline, the board says it once for all of them.
        shown: needed && !mailStatus.allOffline
        // The sentence is long for a column: the button goes under it.
        stacked: true
        onRetryRequested: inbox.retryFolder(column.accountId)
        onSettingsRequested: account => column.shell.openAccountSettings(account)
    }

    readonly property bool blocked: mailStatus.problem !== null || inbox.folderError !== ""
    loading: inbox.threadCount === 0 && inbox.folderLoading && !blocked
    skeletonDelay: localRead ? 0 : Theme.timing.delaySkeleton
    emptyState: blocked ? noMailYet : inboxClear
    Component {
        id: inboxClear
        EmptyState {
            icon: "check"
            title: qsTr("Inbox clear")
            body: qsTr("New mail will show up here.")
        }
    }
    Component {
        id: noMailYet
        EmptyState {
            icon: "inbox"
            title: qsTr("No mail here yet")
            body: mailStatus.problem ? qsTr("Mail shows up here when %1 answers.").arg(mailStatus.problem.name) : ""
        }
    }

    readonly property var end: JSON.parse(inbox.listEndJson || "{}")
    listEnd: Component {
        ListEnd {
            // The plain end of the mail needs no line in each column.
            readonly property string wanted: column.end.state === "end" ? "" : column.end.state ?? ""
            // An empty column shows its empty state or the first load's skeleton.
            state: column.listView.count === 0 && (wanted !== "loading" || column.showsSkeleton) ? "" : wanted
            mailbox: qsTr("Inbox")
            signInAccount: column.end.signIn ?? ""
            provider: column.end.provider ?? ""
            retryAt: column.end.retryAt ?? 0
            density: column.density
            narrow: column.narrow
            onRetryClicked: inbox.retryFolder(column.accountId)
            onSignInClicked: column.shell.openAccountSettings(column.accountId)
        }
    }

    // A problem of this account that has no banner: a server that asks to wait, a declined certificate.
    footerStart: mailStatus.problem === null || mailStatus.allOffline || banner.needed ? ""
        : mailStatus.fixStatus !== "" ? mailStatus.fixStatus : mailStatus.viewStatus
    footerTone: mailStatus.fixStatus !== "" ? "danger" : ""
}
