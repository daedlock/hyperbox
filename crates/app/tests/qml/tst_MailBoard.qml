import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The Board with real clicks, keys and wheel input: G B shows a
// column for each account with only its own Inbox; J, K and the arrows move one current row over
// the board; a click opens the thread beside it and reads it, E takes its row out at once and Z
// brings it back; Esc and Back close the thread, and Back from another mailbox shows it again. The
// sidebar gives its place to the columns while a thread is open. Checks go over all columns. The
// board scrolls sideways when its columns do not fit; a narrow window shows one page at a time.
Item {
    id: test
    width: 1440
    height: 900
    readonly property bool busy: driver.busy
    readonly property var shell: workspace.shell
    readonly property var board: shell.board
    readonly property var view: board ? findBy(board, c => c.objectName === "boardView") : null
    property var before: null
    property int clock: 1000

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function findBy(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = findBy(c, match)
            if (found) return found
        }
        return null
    }
    function column(name) { return board?.columnList().find(c => c.title === name) ?? null }
    function subject(column, row) { return column.threads.data(column.threads.index(row, 0), 0x0100 + 2) }
    function account(column, row) { return column.threads.data(column.threads.index(row, 0), 0x0100 + 12) }
    function keys(...list) { for (const k of list) events.keyClick(k, Qt.NoModifier, -1) }
    function counts() { return board.columnList().map(c => c.listView.count).join() }
    function clickRow(column, row, modifiers = Qt.NoModifier) {
        const item = column.listView.itemAtIndex(row)
        check(!!item, "row " + row + " of " + column.title)
        // On the subject: the start of a row is where other lists have a checkbox.
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, modifiers, -1)
    }
    // On the checkbox itself, which takes no focus: the lead column of a narrow row.
    function clickCheckbox(column, row) {
        const item = column.listView.itemAtIndex(row)
        check(item?.checkVisible === true, "a checkbox on row " + row + " of " + column.title)
        if (item) events.mouseClick(item, item.leftPadding + item.leadWidth / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function checks() { return board.columnList().map(c => c.threads.checkedCount).join() }
    function press(item) {
        check(!!item && item.visible, "a control to press")
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function toolbarButton(text) {
        return findBy(shell.readerPane.toolbar, c => c.visible && c.clicked !== undefined && c.text === text)
    }
    // The columns that have a current row: never more than one.
    function current() { return board.columnList().filter(c => c.currentIndex >= 0).map(c => c.title).join() }
    function at() { return view.mapToItem(null, view.width / 2, view.height / 2) }
    // Mouse notches sideways (a tilt wheel); n > 0 is to the right.
    function notches(n) {
        const p = at()
        for (let i = 0; i < Math.abs(n); i++)
            WheelInput.sendAt(p.x, p.y, 0, 0, n > 0 ? -120 : 120, 0, Qt.NoScrollPhase, false, Qt.NoModifier, clock += 10)
    }
    // A two-finger swipe of `count` × (dx, dy) finger pixels; dx < 0 shows what is to the right.
    function swipe(dx, dy, count) {
        const p = at()
        WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, clock += 10)
        for (let i = 0; i < count; i++)
            WheelInput.sendAt(p.x, p.y, dx, dy, 12 * dx, 12 * dy, Qt.ScrollUpdate, true, 0, clock += 10)
        // The fingers rest before they lift: no glide.
        WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, clock += 400)
    }
    TestEvent { id: events }
    SignalSpy { id: readerSwitch; target: test.shell; signalName: "boardReadingChanged" }

    // The steps set its width.
    RailedShell { id: workspace; width: 1440; height: 900 }

    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { what: "the Unified Inbox is up", until: () => shell.nav.accounts.length === 3 && shell.thread !== null,
              then: () => {
                  shell.sidebarExpanded = true
                  check(!board, "no board is made before it shows")
                  shell.listPane.listView.forceActiveFocus()
                  keys(Qt.Key_G, Qt.Key_B)
              } },
            { what: "G B: a column for each account, in their order", until: () => board?.columnList().every(c => c.localRead) && column("Work")?.listView.count === 3,
              then: () => {
                  const columns = board.columnList()
                  check(columns.map(c => c.title).join() === shell.nav.accounts.map(a => a.name).join(), "the accounts' order, got " + columns.map(c => c.title))
                  check(columns.map(c => c.listView.count).join() === "5,8,3", "each Inbox's threads, got " + columns.map(c => c.listView.count))
                  for (const c of columns)
                      for (let i = 0; i < c.listView.count; i++)
                          check(account(c, i) === c.accountId, c.title + " holds only its own mail, row " + i)
                  check(shell.windowTitle === "Board · Hyperbox", "the window title, got " + shell.windowTitle)
                  check(!shell.listPane.visible && !shell.readerPane.visible, "the board has the place of the list and the reader")
                  check(shell.currentThread === -1 && current() === "", "no thread is current before the person picks one")
                  check(view.contentWidth === view.width, "three columns fit at 1440 px")
                  check(board.shownAccounts.length === 3, "every account's Inbox is on screen, got " + board.shownIds)
                  check(findBy(shell.sidebarOverlay.parent, c => c.current === true && c.text === "Board") !== null, "the sidebar says where I am")
                  check(columns.every(c => !c.footerShown && findBy(c, i => i.objectName === "listEndLine")?.shown === false), "no column repeats that all is well")
                  check(findBy(board, c => c.objectName === "boardSync")?.text === "Synced just now", "the board says it once")
                  const row = columns[0].listView.itemAtIndex(0)
                  check(Math.abs(row.width - row.subjectCellWidth - 88) <= 1, "the subject runs on under the time, got " + row.subjectCellWidth + " of " + row.width)
                  check(board.activeFocusItem !== null && shell.inside(test.Window.activeFocusItem, board), "the keys go to the board")
                  events.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
                  check(checks() === "5,0,0" && current() === "", "Ctrl A with no current row, got " + checks())
              } },
            { what: "the bar shows", until: () => shell.actionBar.visible, then: () => keys(Qt.Key_E) },
            { what: "E works on the checks with no current row", until: () => counts() === "0,8,3", then: () => keys(Qt.Key_Z) },
            { what: "Z brings the whole column back", until: () => counts() === "5,8,3",
              then: () => {
                  check(current() === "", "still no current row, got " + current())
                  keys(Qt.Key_J)
              } },
            { what: "J: the first row of the first column", until: () => current() === "Gmail" && column("Gmail").currentIndex === 0,
              then: () => {
                  check(!shell.readerPane.visible, "moving the current row opens nothing")
                  keys(Qt.Key_J)
                  check(column("Gmail").currentIndex === 1, "J goes down the column")
                  keys(Qt.Key_Right)
                  check(current() === "Fastmail" && column("Fastmail").currentIndex === 1, "Right: the row at the same height, got " + current() + " " + column("Fastmail").currentIndex)
                  keys(Qt.Key_Right)
                  check(current() === "Work" && column("Work").currentIndex === 1, "Right again: Work")
                  keys(Qt.Key_Right)
                  check(current() === "Work", "the last column is the end")
                  keys(Qt.Key_Left, Qt.Key_Up)
                  check(current() === "Fastmail" && column("Fastmail").currentIndex === 0, "Left, then Up")
                  check(column("Fastmail").threads.unreadCount === 1, "a thread nobody opened stays unread")
                  clickRow(column("Fastmail"), 0)
              } },
            { what: "a click opens the thread beside the board", until: () => shell.readerPane.visible && shell.thread?.subject === "Re: March invoice",
              then: () => {
                  check(board.visible && shell.boardReading, "the board stays")
                  check(board.width + shell.readerPane.width <= shell.width && shell.readerPane.width >= shell.readerMinimumWidth,
                        "the board gives way to the reader: " + board.width + " + " + shell.readerPane.width)
                  check(current() === "Fastmail", "its row is current")
                  check(!shell.panelShown && shell.sidebarExpanded, "the sidebar gives its place to the columns, for now")
              } },
            { what: "the open thread is read after a moment", until: () => column("Fastmail").threads.unreadCount === 0 },
            { what: "two whole columns beside it", until: () => view.width === 2 * Theme.listWidthTight,
              then: () => {
                  check(view.contentX === 0, "the board did not move: Fastmail was in view, got " + view.contentX)
                  check(!board.shownAccounts.includes(column("Work").accountId), "Work is not on screen: its new mail stays new")
                  keys(Qt.Key_L)
              } },
            { what: "L: the sidebar comes back, with one whole column", until: () => shell.panelShown && view.width === Theme.listWidthTight,
              then: () => keys(Qt.Key_L) },
            { what: "L again: the columns have its place", until: () => !shell.panelShown && view.width === 2 * Theme.listWidthTight,
              then: () => {
                  check(shell.sidebarExpanded, "the person's own choice for the sidebar stays")
                  clickRow(column("Fastmail"), 1)
              } },
            { what: "another row", until: () => shell.thread?.subject === subject(column("Fastmail"), 1),
              then: () => {
                  test.before = { thread: shell.currentThread, next: subject(column("Fastmail"), 2) }
                  keys(Qt.Key_E)
              } },
            { what: "E: the row leaves its column and the next thread opens", until: () => column("Fastmail").listView.count === 7 && shell.thread?.subject === test.before.next,
              then: () => {
                  check(column("Fastmail").threads.rowOf(test.before.thread) < 0, "the archived row is gone")
                  check(shell.toast.visible && shell.toast.message === "Archived 1 thread", "the toast says so, got " + shell.toast.message)
                  keys(Qt.Key_Z)
              } },
            { what: "Z brings it back to its column", until: () => column("Fastmail").threads.rowOf(test.before.thread) >= 0,
              then: () => {
                  check(shell.readerPane.visible, "the reader stayed open")
                  readerSwitch.clear()
                  keys(Qt.Key_Right)
              } },
            { what: "Right with a thread open: the next column's thread", until: () => current() === "Work" && shell.thread !== null
                  && shell.thread.subject === subject(column("Work"), column("Work").currentIndex),
              then: () => {
                  test.before = { thread: shell.currentThread }
                  clickRow(column("Fastmail"), 0)
              } },
            { what: "a click in another column", until: () => shell.thread?.subject === "Re: March invoice",
              then: () => {
                  check(readerSwitch.count === 0, "the reader never closed on the way, got " + readerSwitch.count)
                  shell.navigateBack()
              } },
            { what: "Back: the thread of the column before", until: () => shell.readerPane.visible && shell.currentThread === test.before.thread,
              then: () => {
                  clickRow(column("Fastmail"), 0)
                  keys(Qt.Key_Escape)
              } },
            { what: "Esc closes the thread", until: () => !shell.readerPane.visible,
              then: () => {
                  check(shell.panelShown, "the sidebar is back")
                  press(findBy(board, c => c.objectName === "refreshMailButton"))
                  check(shell.mailStatus.refreshWaits.length === 3, "the board's refresh asks every account, got " + shell.mailStatus.refreshWaits.length)
                  check(shell.boardView && current() === "Fastmail", "the board stays, with its current row")
                  shell.focusList()
                  check(shell.inside(test.Window.activeFocusItem, column("Fastmail")), "the keys go to the column")
                  keys(Qt.Key_Return)
              } },
            { what: "Enter opens the current row", until: () => shell.readerPane.visible && shell.thread !== null,
              then: () => press(toolbarButton("Close thread")) },
            { what: "R with no thread open", until: () => !shell.readerPane.visible && shell.thread !== null, then: () => keys(Qt.Key_R) },
            { what: "R opens the thread with its reply box", until: () => shell.readerPane.visible && shell.compose.replying && shell.compose.replyFocused,
              then: () => shell.compose.closeReply() },
            { what: "the reply box closes", until: () => !shell.compose.replying, then: () => press(toolbarButton("Close thread")) },
            { what: "the close button closes it", until: () => !shell.readerPane.visible && counts() === "5,8,3",
              then: () => {
                  clickRow(column("Gmail"), 1, Qt.ControlModifier)
                  check(shell.selecting && column("Gmail").listView.itemAtIndex(0).checkVisible && column("Work").listView.itemAtIndex(0).checkVisible,
                        "a Ctrl click checks: every row shows its checkbox")
                  clickRow(column("Work"), 0, Qt.ControlModifier)
                  check(current() === "Work" && column("Work").currentIndex === 0, "the pointer takes the current row along")
                  events.keyClick(Qt.Key_J, Qt.ShiftModifier, -1)
                  check(shell.checkedCount === 3 && column("Work").threads.checkedCount === 2, "Shift J goes on in that column, got " + shell.checkedCount)
                  check(!shell.readerPane.visible && !shell.summaryPane.visible, "the columns keep the whole width")
                  test.before = { next: column("Work").threads.threadId(2) }
              } },
            { what: "the bar counts the checks of every column", until: () => shell.actionBar.visible && shell.actionBar.count === 3,
              then: () => {
                  check(shell.actionBar.moveBlocked !== "" && shell.actionBar.place === "inbox", "threads of two accounts have no folder in common")
                  keys(Qt.Key_E)
              } },
            { what: "E archives them in both columns", until: () => counts() === "4,8,1" && !shell.selecting,
              then: () => {
                  check(shell.toast.message === "Archived 3 threads", "one toast for all, got " + shell.toast.message)
                  check(shell.currentThread === test.before.next, "the next thread of the column is current")
                  keys(Qt.Key_Z)
              } },
            { what: "Z brings all three back", until: () => counts() === "5,8,3",
              then: () => {
                  column("Fastmail").listView.forceActiveFocus()
                  events.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
                  check(shell.checkedCount === 8 && column("Fastmail").threads.checkedCount === 8, "Ctrl A: the column with the keys, got " + shell.checkedCount)
                  clickRow(column("Fastmail"), 0)
              } },
            { what: "a click opens a thread, and the checks stay", until: () => shell.readerPane.visible && shell.thread?.subject === "Re: March invoice" && shell.checkedCount === 8,
              then: () => keys(Qt.Key_Escape) },
            { what: "Esc closes the thread first", until: () => !shell.readerPane.visible && !shell.summaryPane.visible,
              then: () => {
                  check(shell.checkedCount === 8, "the checks are still there")
                  keys(Qt.Key_Escape)
                  check(!shell.selecting && shell.boardView, "Esc again clears them")
                  clickRow(column("Fastmail"), 0)
              } },
            { what: "a thread is open", until: () => shell.readerPane.visible && shell.thread?.subject === "Re: March invoice",
              then: () => {
                  keys(Qt.Key_X)
                  check(shell.summaryPane.visible && !shell.readerPane.visible, "X: the selection takes the reader's place")
                  check(shell.selection.deck[0].subject === "Re: March invoice", "with the thread on top")
                  keys(Qt.Key_Escape)
                  check(shell.readerPane.visible && !shell.selecting, "Esc: the thread again")
                  keys(Qt.Key_Escape)
              } },
            { what: "and closed", until: () => !shell.readerPane.visible,
              then: () => keys(Qt.Key_X, Qt.Key_Return) },
            { what: "Enter opens the current row of a selection", until: () => shell.readerPane.visible && shell.thread?.subject === "Re: March invoice",
              then: () => {
                  check(checks() === "0,1,0", "its check stays, got " + checks())
                  clickRow(column("Fastmail"), 1)
              } },
            { what: "a thread that is not checked", until: () => shell.readerPane.visible && shell.thread?.subject === subject(column("Fastmail"), 1),
              then: () => {
                  test.before = { thread: shell.currentThread }
                  press(toolbarButton("Archive"))
              } },
            { what: "the reader's Archive takes the open thread, not the checked one", until: () => counts() === "5,7,3",
              then: () => {
                  check(column("Fastmail").threads.rowOf(test.before.thread) < 0 && checks() === "0,1,0", "the checked thread stays, got " + checks())
                  keys(Qt.Key_Z)
              } },
            { what: "Z", until: () => counts() === "5,8,3",
              then: () => {
                  keys(Qt.Key_Escape, Qt.Key_Escape)
                  check(!shell.selecting && !shell.boardReading, "nothing is checked or open")
              } },
            { what: "the columns have the whole width again", until: () => shell.panelShown && !shell.readerPane.visible && view.width > 3 * Theme.listWidthTight,
              then: () => {
                  clickRow(column("Gmail"), 0, Qt.ControlModifier)
                  clickCheckbox(column("Work"), 0)
                  check(checks() === "1,0,1" && shell.inside(test.Window.activeFocusItem, column("Work")), "a checkbox takes the keys to its column")
                  events.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
                  check(checks() === "1,0,3", "so Ctrl A checks that column, got " + checks())
                  keys(Qt.Key_Escape)
                  clickRow(column("Work"), 1)
              } },
            { what: "a thread of Work", until: () => shell.thread?.subject === subject(column("Work"), 1),
              then: () => {
                  test.before = { thread: shell.currentThread }
                  shell.navigateBack()
              } },
            { what: "Back closes the thread", until: () => !shell.readerPane.visible && shell.boardView, then: () => shell.navigateForward() },
            { what: "Forward opens it again", until: () => shell.readerPane.visible && shell.currentThread === test.before.thread,
              then: () => shell.go(-1, "starred", "") },
            { what: "another mailbox: the board goes", until: () => !board && shell.listPane.visible, then: () => shell.navigateBack() },
            { what: "Back: the board, with the same thread open", until: () => board && shell.readerPane.visible && shell.currentThread === test.before.thread
                  && shell.thread !== null,
              then: () => {
                  check(current() === "Work", "its row is current again, got " + current())
                  check(shell.inside(test.Window.activeFocusItem, column("Work")), "the keys go to its column, not to the first")
                  keys(Qt.Key_Slash)
              } },
            { what: "/: the search is in the Unified Inbox", until: () => !shell.boardView && shell.mailbox === "inbox" && shell.listPane.search.input.activeFocus,
              then: () => {
                  shell.listPane.listView.forceActiveFocus()
                  workspace.width = 1000
                  shell.go(-1, "board", "")
              } },
            { what: "three columns do not fit in 1000 px", until: () => board?.columnList().every(c => c.localRead) && board.maxX > 0,
              then: () => {
                  const w = column("Gmail").width
                  check(w === Theme.listWidthTight && view.contentWidth === 3 * w, "each column keeps its least width, got " + w)
                  check(view.contentX === 0, "it starts at the first column")
                  notches(1)
              } },
            { what: "a sideways notch: one column", until: () => view.contentX > 0,
              then: () => {
                  check(view.contentX === board.maxX, "to the end, got " + view.contentX)
                  notches(-1)
              } },
            { what: "a notch back", until: () => view.contentX === 0,
              then: () => {
                  test.before = { y: column("Fastmail").listView.contentY }
                  // Not quite level: the board moves on one axis only.
                  swipe(-12, -2, 6)
              } },
            { what: "two fingers scroll the board, and no column", until: () => view.contentX > 0,
              then: () => {
                  check(view.contentX === board.maxX, "it rests on a column or its end, got " + view.contentX)
                  check(column("Fastmail").listView.contentY === test.before.y, "the rows stay where they are")
                  view.contentX = 0
                  keys(Qt.Key_J, Qt.Key_Right, Qt.Key_Right)
              } },
            { what: "J after a scroll away: the column of the current row comes back", until: () => current() === "Work" && view.contentX === board.maxX,
              then: () => {
                  view.contentX = 0
                  keys(Qt.Key_J)
              } },
            { what: "the arrows bring the column of the current row into view", until: () => current() === "Work" && view.contentX === board.maxX,
              then: () => {
                  workspace.width = 700
              } },
            { what: "a narrow window shows the board alone", until: () => shell.compact && board.visible && !shell.readerPane.visible && shell.page === 1,
              // Work is in view: the current row was there.
              then: () => clickRow(column("Work"), 0) },
            { what: "a click opens the thread's page", until: () => shell.page === 2 && !board.visible && shell.readerPane.visible && shell.thread?.subject === subject(column("Work"), 0),
              then: () => {
                  keys(Qt.Key_J)
                  check(shell.page === 2, "J stays on the thread's page")
              } },
            { what: "J: the next thread of the column", until: () => shell.thread?.subject === subject(column("Work"), 1),
              then: () => {
                  test.before = { thread: shell.currentThread }
                  press(toolbarButton("Back to list"))
              } },
            { what: "back to the board", until: () => shell.page === 1 && board.visible,
              then: () => {
                  keys(Qt.Key_K)
                  check(shell.currentThread !== test.before.thread, "another row is current")
                  shell.navigateForward()
              } },
            { what: "Forward opens the thread that was open", until: () => shell.page === 2 && shell.boardReading && shell.currentThread === test.before.thread,
              then: () => {
                  shell.showPage(1)
                  clickRow(column("Work"), 0, Qt.ControlModifier)
                  clickRow(column("Work"), 1)
                  check(shell.page === 2 && shell.readerPane.visible && checks() === "0,0,1", "a thread opens over a selection")
                  shell.navigateBack()
                  check(shell.page === 1 && board.visible, "Back: the board")
                  shell.navigateForward()
                  check(shell.page === 2 && shell.readerPane.visible && !shell.summaryPane.visible, "Forward: the thread, not the summary")
                  shell.navigateBack()
                  shell.clearChecked()
                  shell.showPage(0)
                  keys(Qt.Key_G, Qt.Key_B)
              } },
            { what: "G B on the Mailboxes page shows the board", until: () => shell.page === 1 && board.visible && !shell.boardReading,
              then: () => {
                  workspace.width = 1440
              } },
            { what: "a wide window again: no thread is open", until: () => !shell.compact && board.visible && !shell.readerPane.visible,
              then: () => clickRow(column("Work"), 0) },
            { what: "a thread of Work, then one of Fastmail", until: () => shell.thread?.subject === subject(column("Work"), 0),
              then: () => {
                  test.before = { thread: shell.currentThread }
                  clickRow(column("Fastmail"), 0)
              } },
            { what: "the first one is archived meanwhile", until: () => shell.thread?.subject === "Re: March invoice",
              then: () => {
                  column("Work").threads.archive(test.before.thread)
                  shell.navigateBack()
              } },
            { what: "Back to a thread that is gone: the board alone, not another thread", until: () => !shell.boardReading && !shell.readerPane.visible,
              then: () => {
                  clickRow(column("Work"), 0)
                  keys(Qt.Key_Escape)
                  MailService.removeAccount(shell.nav.accounts[2].id)
              } },
            { what: "an account goes: its column goes", until: () => board?.columnList().length === 2 && shell.inside(test.Window.activeFocusItem, column("Gmail")),
              then: () => {
                  check(board.columnList().map(c => c.title + c.listView.count).join() === "Gmail5,Fastmail8", "the others stay with their rows, got "
                        + board.columnList().map(c => c.title + c.listView.count))
                  keys(Qt.Key_Down)
              } },
            { what: "the keys work on: they were in the column that went", until: () => current() === "Gmail",
              then: () => {
                  MailService.removeAccount(shell.nav.accounts[1].id)
              } },
            { what: "one account: its Inbox, no board", until: () => shell.singleAccount && !shell.boardView && shell.mailbox === "inbox" && shell.listPane.visible,
              then: () => {
                  shell.go(-1, "board", "")
                  check(!shell.boardView && shell.mailbox === "inbox", "one account has no board")
              } },
            // Parts that Qt makes in the background (a list's skeleton, an attachment): the test ends after them.
            { what: "the window is at rest", until: () => shell.threads.threadCount === 5 && shell.thread !== null
                  && !findBy(shell, c => c.asynchronous === true && c.sourceComponent !== undefined && c.status === Loader.Loading) },
        ]
    }
}
