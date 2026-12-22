import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui

// The Board: the Inbox of every account side by side, a column for each (BoardColumn), in the order
// of the accounts. AppShell shows it in the place of the mailbox list; the thread a person opens
// shows in the reader beside it.
//
// One row is current on the whole board: `activeColumn` holds it, and the other columns have none.
// Up and Down (J, K) move in the column, Left and Right go to the next column that has mail.
//
// Columns share the width, down to list-width-tight each; then the board scrolls sideways, with two
// fingers, a sideways wheel (one column a notch), its scroll bar or the arrow keys, and rests with a
// column at its left edge.
ColumnLayout {
    id: board

    required property Item shell
    readonly property var accounts: shell.nav.accounts
    // A row was opened: a click, or Enter on the current row.
    signal threadOpened(real thread)
    // The person moved the current row with a key.
    signal cursorMoved()
    // The thread to show again (`selectThread`) is not on the board any more.
    signal threadMissing()

    property Item activeColumn: null
    readonly property real currentThread: activeColumn?.currentThread ?? -1
    // The width at which every column has its least width: beside the reader the board takes no more.
    readonly property real tightWidth: lanes.implicitWidth
    // The accounts whose column shows, at least by half: their new mail is looked at. Through a
    // text, so a scroll that changes nothing says nothing.
    readonly property string shownIds: {
        const ids = []
        for (let i = 0; i < columns.count; i++) {
            const column = columns.itemAt(i)
            const middle = column ? column.x + column.width / 2 : -1
            if (column && column.accountId >= 0 && middle >= view.contentX && middle <= view.contentX + view.width) ids.push(column.accountId)
        }
        return ids.join(",")
    }
    readonly property var shownAccounts: shownIds === "" ? [] : shownIds.split(",").map(Number)

    function columnList() {
        const list = []
        for (let i = 0; i < columns.count; i++) if (columns.itemAt(i)) list.push(columns.itemAt(i))
        return list
    }
    // The model of the column that lists `thread`, or null.
    function modelOf(thread) {
        return columnList().find(c => c.threads.rowOf(thread) >= 0)?.threads ?? null
    }

    function accountOf(thread) {
        return columnList().find(c => c.threads.rowOf(thread) >= 0)?.accountId ?? -1
    }

    // The column takes the board's current row: once its row's thread is known (`currentThread`; the
    // list changes its index first), and before the old one loses its row, so the reader goes from
    // thread to thread, never through none.
    function activate(column) {
        wanted = -1
        const old = activeColumn
        activeColumn = column
        if (old && old !== column) old.currentIndex = -1
    }
    function select(column, row) {
        column.currentIndex = row
        column.listView.positionViewAtIndex(row, ListView.Contain)
        // The keys follow the current row, when the board has them.
        if (shell.inside(board.Window.activeFocusItem, board)) column.listView.forceActiveFocus(Qt.OtherFocusReason)
        Qt.callLater(reveal)
    }

    // A thread to make current: at once, or when its column has read as far as its row (the board
    // shows again after another mailbox). `account`: its column, when known; else all of them.
    property real wanted: -1
    property real wantedAccount: -1
    function selectThread(thread, account = -1) {
        wanted = thread
        wantedAccount = account
        selectWanted()
    }
    function selectWanted() {
        if (wanted < 0) return
        const all = columnList()
        const column = all.find(c => c.threads.rowOf(wanted) >= 0)
        if (column) {
            select(column, column.threads.rowOf(wanted))
            wanted = -1
            return
        }
        if (all.length < accounts.length) return
        // Each column that can have it reads on, a page of this computer's mail at a time.
        const known = all.filter(c => c.accountId === wantedAccount)
        const waits = (known.length ? known : all).filter(c => !c.localRead || c.threads.loadMoreCached())
        if (waits.length) return
        wanted = -1
        threadMissing()
    }

    // J and K, from the current row; with none, the first row of the board.
    function step(by) {
        const column = activeColumn
        if (!column || column.currentIndex < 0) {
            const first = columnList().find(c => c.listView.count > 0)
            if (!first) return
            select(first, 0)
        } else if (by > 0) {
            column.listView.incrementCurrentIndex()
        } else {
            column.listView.decrementCurrentIndex()
        }
        moved()
    }
    // A key moved the current row: its column shows, also when the person had scrolled it away.
    function moved() {
        Qt.callLater(reveal)
        cursorMoved()
    }
    // Left and Right: the row at the same height in the next column that has mail.
    function stepColumn(by) {
        const list = columnList()
        const from = list.indexOf(activeColumn)
        if (from < 0) return step(1)
        let i = from + by
        while (i >= 0 && i < list.length && list[i].listView.count === 0) i += by
        if (i < 0 || i >= list.length) return
        const row = activeColumn.listView.currentItem
        const y = row ? row.y + row.height / 2 - activeColumn.listView.contentY : 0
        const rows = list[i].listView
        select(list[i], rowAt(rows, rows.contentY + y))
        rows.forceActiveFocus(Qt.TabFocusReason)
        moved()
    }
    // The row at `y`; the last one below them all. A gap between two rows is the row under it.
    function rowAt(rows, y) {
        const at = rows.indexAt(rows.width / 2, y)
        if (at >= 0) return at
        const below = rows.indexAt(rows.width / 2, y + rows.spacing + 1)
        return below >= 0 ? below : y < rows.originY ? 0 : rows.count - 1
    }

    function focusCurrent(reason) {
        const column = activeColumn ?? columns.itemAt(0)
        if (column) column.listView.forceActiveFocus(reason)
    }
    // The board chosen again: every column goes back to its newest mail.
    function scrollToTop() { for (const column of columnList()) column.scrollToTop() }

    // --- Sideways scrolling ---
    readonly property real maxX: Math.max(0, view.contentWidth - view.width)
    // The board got wider or lost a column: it never rests past its end.
    onMaxXChanged: {
        if (slide.running && slide.to > maxX) slide.stop()
        if (view.contentX > maxX) view.contentX = maxX
    }
    // The left edges of the columns, as far as the board scrolls.
    function edges() { return columnList().map(c => Math.min(c.x, maxX)) }
    function slideTo(x, duration) {
        slide.stop()
        if (duration <= 0) {
            view.contentX = x
            return
        }
        slide.to = x
        slide.duration = duration
        slide.start()
    }
    // Shows the whole active column: one that is cut goes to the left edge, so the board still rests
    // on a column and the next one shows beside it.
    function reveal() {
        const column = activeColumn
        if (!column) return
        const at = slide.running ? slide.to : view.contentX
        if (column.x >= at - 1 && column.x + column.width <= at + view.width + 1) return
        slideTo(Math.min(column.x, maxX), Theme.duration.base * Theme.motionScale)
    }
    // A wheel notch: one column, from where the board is or goes.
    function stepView(by) {
        const at = slide.running ? slide.to : view.contentX
        const next = by > 0 ? edges().find(x => x > at + 1) : edges().reverse().find(x => x < at - 1)
        if (next !== undefined) slideTo(next, Theme.smoothScrolling ? Theme.duration.base * Theme.motionScale : 0)
    }
    // The fingers lifted at `velocity` px/s: the board glides on (as WheelScroller, for 1/4 s of the
    // speed) and rests on the nearest column.
    function settle(velocity) {
        const goal = view.contentX - velocity / 4
        const x = edges().reduce((best, edge) => Math.abs(edge - goal) < Math.abs(best - goal) ? edge : best, 0)
        slideTo(x, GestureMotion.settleDuration(x - view.contentX, velocity))
    }
    NumberAnimation {
        id: slide
        target: view
        property: "contentX"
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.enter
    }

    spacing: 0
    Accessible.role: Accessible.Pane
    Accessible.name: qsTr("Board")
    Keys.onLeftPressed: stepColumn(-1)
    Keys.onRightPressed: stepColumn(1)

    // The title row, in line with the reader's toolbar (48 px).
    RowLayout {
        Layout.fillWidth: true
        Layout.fillHeight: false
        Layout.preferredHeight: 48
        Layout.leftMargin: board.shell.compact ? 8 : 16
        // The app's window buttons sit at the window's top-right corner, unless the reader is there.
        Layout.rightMargin: 12 + (board.shell.readerSlot ? 0 : WindowFrame.buttonsRoom)
        spacing: 12
        IconButton {
            visible: board.shell.compact
            size: "sm"
            icon.name: "chevron-left"
            text: qsTr("Mailboxes")
            kbd: "Esc"
            onClicked: board.shell.navigateBack()
        }
        Label {
            style: Theme.text.heading
            text: qsTr("Board")
            Accessible.role: Accessible.Heading
        }
        Label {
            readonly property int unread: board.accounts.reduce((n, a) => n + a.unread, 0)
            visible: unread > 0
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.maximumWidth: Math.ceil(implicitWidth)
            elide: Text.ElideRight
            style: Theme.text.caption
            color: Theme.fgSubtle
            font.features: { "tnum": 1 }
            text: qsTr("%1 unread").arg(unread.toLocaleString(Format.locale, "f", 0))
        }
        Item { Layout.fillWidth: true }
        RefreshButton {
            refreshing: board.shell.mailStatus.refreshing
            onRefreshRequested: {
                board.shell.mailStatus.askRefresh()
                MailService.retry()
            }
        }
    }
    // Every account is offline: one banner for the board, not one in each column.
    AccountBanner {
        status: board.shell.mailStatus
        shown: needed && status.allOffline
        onRetryRequested: MailService.retry()
        onSettingsRequested: account => board.shell.openAccountSettings(account)
    }
    Separator { visible: !board.shell.islands }

    Flickable {
        id: view
        objectName: "boardView"
        Layout.fillWidth: true
        Layout.fillHeight: true
        contentWidth: Math.max(width, lanes.implicitWidth)
        contentHeight: height
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        // The gestures below scroll it, on one axis at a time: a sideways swipe never moves a
        // column's rows. At an end the swipe goes on to the mail's history (MailSwipe).
        interactive: false
        // The board's own width changed (the reader opened, the window): the current row stays in view.
        onWidthChanged: Qt.callLater(board.reveal)

        property bool swiping: false
        property real swipeFrom: 0
        function follow(dx) { contentX = Math.max(0, Math.min(board.maxX, swipeFrom - dx)) }
        Gestures.swipe: Qt.Horizontal
        Gestures.canSwipe: (dx, dy) => dx > 0 ? contentX > 0.5 : contentX < board.maxX - 0.5
        Gestures.onSwipeBegan: (dx, dy) => {
            slide.stop()
            swiping = true
            swipeFrom = contentX
            follow(dx)
        }
        Gestures.onSwipeMoved: (dx, dy) => follow(dx)
        Gestures.onSwipeEnded: (vx, vy) => {
            swiping = false
            board.settle(vx)
        }
        Gestures.onWheelStepped: steps => board.stepView(-steps)

        T.ScrollBar.horizontal: ScrollBar { scrolling: view.swiping || slide.running }

        RowLayout {
            id: lanes
            width: view.contentWidth
            height: view.height
            spacing: board.shell.islandGap
            // A count, not the accounts: the shell reads them again on each new mail, and a list
            // model would make every column again.
            Repeater {
                id: columns
                model: board.accounts.length
                // The column with the focus can be the one that goes.
                onItemRemoved: Qt.callLater(board.shell.keepFocus)
                BoardColumn {
                    required property int index
                    objectName: "boardColumn"
                    shell: board.shell
                    account: board.accounts[index] ?? null
                    Layout.minimumWidth: Theme.listWidthTight
                    Layout.preferredWidth: Theme.listWidthTight
                    Layout.maximumWidth: Number.POSITIVE_INFINITY
                    onCurrentThreadChanged: if (currentThread >= 0) board.activate(this)
                    onLoaded: board.selectWanted()
                    onCursorMoved: board.moved()
                    onThreadOpened: board.threadOpened(currentThread)
                }
            }
        }
    }
}
