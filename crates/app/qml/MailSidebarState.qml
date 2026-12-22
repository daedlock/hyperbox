import QtCore
import QtQuick
import Hyperbox

// The sidebar's accounts and counts: each account's entry with its open state, its health and its
// new mail, and the marks of the mail the person already looked at (notifications.md C2). AppShell
// makes one and keeps its inputs.
QtObject {
    id: sidebarState

    // The mail sync status, for each account's health (S6).
    required property MailStatus mailStatus
    required property real scope
    // An Inbox of `scope`, or the Unified Inbox, is on screen and the window has focus.
    required property bool looking
    // The Board: the accounts whose Inbox is on screen, in place of those of `scope`; else null.
    property var shownInboxes: null

    readonly property var nav: JSON.parse(boxes.json)
    // Mail that comes while you look at its Inbox is not new (C2).
    onNavChanged: markNow(lookedAt.filter(id => nav.accounts.find(a => a.id === id)?.new > 0))
    // Each account's sidebar entry with its open state, its health (S6) and its new mail. An Inbox
    // on screen shows no new mail (notifications.md C2).
    property var openAccounts: ({})
    readonly property var sidebarAccounts: nav.accounts.map(a => Object.assign({}, a, mailStatus.health(a), {
        open: openAccounts[a.id] === true, new: lookedAt.includes(a.id) ? 0 : a.new ?? 0 }))
    // The Unified Inbox row: the total of the counts of the accounts in it (C4).
    readonly property int newTotal: sidebarAccounts.reduce((n, a) => a.unified === false ? n : n + a.new, 0)
    // The Unified Inbox's unread threads, read or not since you looked: the Dock badge's other count.
    readonly property int unreadTotal: nav.unified ?? 0

    // C2: you look at an account while its Inbox, or the Unified Inbox, is on screen and the
    // window has focus. Its mark moves to now when you start and when you stop looking, and when
    // mail comes while you look. An account without a mark gets one, so its first sync is not new.
    // The marks are kept between runs with the account's address, as the notification settings.
    readonly property var lookedAt: looking ? shownInboxes ?? (scope < 0 ? nav.accounts.filter(a => a.unified !== false).map(a => a.id) : [scope]) : []
    property var lastLooked: []
    // For tst_Sidebar.qml: the marks of notifications.md C2, by markKey().
    property alias countMarks: lookMarks.marks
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
    Component.onCompleted: boxes.setMarks(markIds)

    property list<QtObject> parts: [
        // The sidebar and its counts.
        Mailboxes { id: boxes },
        Settings {
            id: lookMarks
            location: AppInfo.settingsFile
            category: "counts"
            property var marks: ({})
        }
    ]
}
