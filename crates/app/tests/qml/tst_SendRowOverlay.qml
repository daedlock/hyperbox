// env: HYPERBOX_DEMO_STATE=send-copy
import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Your reply on its way, in the list, with the demo engine: the
// sync that a person asks for brings the server's copy of each sent message as Gmail's sync gives
// it (headers and Gmail's own preview). During the undo window the thread's row shows the seconds
// left; after Undo it is a draft again. At the launch the row moves to the top with the time it
// left, the preview of what left and one message more; once it left, its time is the Date that
// left. The sync that brings the copy changes nothing in the row (the same place, preview, count,
// senders and time) and ends the list's entry for the send. Two replies count two, also after
// their copies. A reload while the rows slide leaves every row at rest and the model's. While the
// list holds, a reload's rows wait until the hold ends, 1 s at most.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy
    // The host's time limit (ms): the sends wait out their undo windows and syncs.
    readonly property int timeout: 80000

    readonly property var compose: shell.compose
    readonly property var reply: compose.replyEditor
    readonly property var list: shell.listPane
    readonly property var threads: shell.threads
    readonly property string text: "Thursday works for me."

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function key(k, modifiers) {
        events.keyClick(k, modifiers ?? Qt.NoModifier, -1)
    }
    function rowOf(thread) {
        const at = threads.rowOf(thread)
        return at < 0 ? null : list.listView.itemAtIndex(at)
    }
    // What the list shows of a thread's row.
    function shown(thread) {
        const row = rowOf(thread)
        if (!row) return null
        return { at: threads.rowOf(thread), subject: row.subject, snippet: row.snippet, count: row.count,
                 from: row.from, date: row.model.date, time: row.time, attachment: row.attachment }
    }
    function same(a, b) { return JSON.stringify(a) === JSON.stringify(b) }
    function entries() { return JSON.parse(compose.sends.listSending) }
    function outbox() { return JSON.parse(Composer.outboxJson) }
    function outcome(id) { return JSON.parse(Composer.outboxDoneJson).find(o => o.id === id) ?? null }
    function live() { return compose.sends.records.filter(r => r.mode === "now") }
    // The sends still on their way: a reply that left keeps its record while its card shows.
    function onWay() { return test.live().filter(r => !(r.phase === "sent" && r.shown === "delivered")) }

    // The thread the replies go to, what its row showed before, and the sends.
    property real thread: -1
    property var before: null
    property var launched: null
    property var gone: null
    property var outboxes: []
    // The thread whose read state changes while the list holds, and when the hold began.
    property real held: -1
    property bool unread: false
    property real holdAt: 0
    // Each tick of the sync's wait: a row that shows anything else than what it showed once the
    // send left.
    property var changed: []
    function watch() {
        const now = shown(thread)
        const seen = JSON.stringify(now)
        if (now && !same(now, gone) && changed[changed.length - 1] !== seen) changed = changed.concat([seen])
    }
    // A reply sent with Ctrl Enter, its Outbox id kept.
    Connections {
        target: Composer
        function onSent(key, outbox) { test.outboxes = test.outboxes.concat([outbox]) }
    }

    // Rows on screen that the slide left moved, raised or still sliding, rows that overlap, and
    // rows that show another thread than the model's row at their place.
    function slides(item) {
        const found = []
        const open = a => {
            if (a instanceof ParallelAnimation || a instanceof SequentialAnimation)
                for (let i = 0; i < a.animations.length; i++) open(a.animations[i])
            else found.push(a)
        }
        for (let i = 0; i < item.data.length; i++)
            if (item.data[i] instanceof Animation && item.data[i].running) open(item.data[i])
        return found.filter(a => a instanceof YAnimator)
    }
    function problems() {
        const view = list.listView
        const out = []
        const placed = []
        for (const child of view.contentItem.children) {
            if (child.pooled === undefined || child.pooled || !child.visible) continue
            if (child.y + child.height <= view.contentY || child.y >= view.contentY + view.height) continue
            placed.push(child)
            if (child.background.y !== child.topInset || child.contentItem.y !== child.topPadding || child.raised)
                out.push("a row the slide left moved: " + child.subject)
            if (slides(child).length) out.push("a row still slides: " + child.subject)
        }
        placed.sort((a, b) => a.y - b.y)
        for (let k = 1; k < placed.length; ++k)
            if (placed[k].y < placed[k - 1].y + placed[k - 1].height)
                out.push("rows overlap: " + placed[k - 1].subject + " and " + placed[k].subject)
        for (let i = 0; i < Math.min(view.count, 12); ++i) {
            const item = view.itemAtIndex(i)
            if (item && item.model.threadId !== threads.threadId(i))
                out.push("row " + i + " shows thread " + item.model.threadId)
        }
        return out
    }

    TestEvent { id: events }
    // The file the composer reads Undo send from at each send.
    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }

    Item {
        width: 1280
        height: 800
        AppShell {
            id: shell
            anchors.fill: parent
        }
    }

    StepDriver {
        id: driver
        timeout: 5000
        steps: [
            { what: "the inbox is in", until: () => shell.thread && threads.threadCount === 16 && test.list.listView.itemAtIndex(2) !== null,
              then: () => {
                  composeFile.setValue("undoSend", 5)
                  test.thread = threads.threadId(2)
                  test.before = test.shown(test.thread)
                  test.list.currentIndex = 2
              } },
            { what: "its third thread opens", until: () => shell.currentThread === test.thread && shell.thread !== null,
              then: () => test.key(Qt.Key_R) },
            { what: "R opens the reply", until: () => compose.replying,
              then: () => {
                  test.reply.editor.insert(0, test.text)
                  test.key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "the row counts down in its place", until: () => test.live().some(r => r.phase === "pending") && test.rowOf(test.thread)?.status === "countdown",
              then: () => {
                  const row = test.rowOf(test.thread)
                  const r = test.live()[0]
                  check(row.seconds === compose.sends.secondsLeft(r) && row.seconds > 0, "the seconds left, got " + row.seconds)
                  check(test.shown(test.thread).at === 2, "it stays in its place while it counts down")
                  check(row.Accessible.name.endsWith(". Sending soon"), "its name says it leaves soon, got " + row.Accessible.name)
                  check(test.entries().length === 0, "nothing moves before the launch")
                  test.key(Qt.Key_Z)
              } },
            { what: "Undo: the row is a draft again", until: () => compose.replying && test.onWay().length === 0 && test.rowOf(test.thread)?.status === "draft",
              then: () => {
                  check(test.same(test.shown(test.thread), test.before), "the row is as it was")
                  test.key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "at the launch the row moves to the top", timeout: 15000,
              until: () => test.entries().length === 1 && threads.rowOf(test.thread) === 0 && test.rowOf(test.thread).snippet !== test.before.snippet,
              then: () => {
                  const entry = test.entries()[0]
                  test.launched = test.shown(test.thread)
                  check(entry.thread === test.thread && entry.messageId !== "", "the entry names the thread and the message: " + JSON.stringify(entry))
                  check(test.launched.snippet === entry.snippet && entry.snippet.startsWith(test.text), "the preview of what left, got " + test.launched.snippet)
                  check(test.launched.count === test.before.count + 1, "one message more, got " + test.launched.count)
                  check(test.launched.from === test.before.from && test.launched.subject === test.before.subject, "the same sender name and subject")
                  check(test.launched.date === entry.date && test.launched.time === Format.displayTime(entry.date), "the time it left, got " + test.launched.time)
                  check(shell.currentThread === test.thread && test.list.currentIndex === 0, "the selection moved with the row")
              } },
            { what: "it left: the time is the Date that left", timeout: 10000,
              until: () => test.outbox().length === 0 && test.outcome(test.outboxes[1])?.how === "sent" && test.onWay().length === 0,
              then: () => {
                  const sent = test.outcome(test.outboxes[1])
                  const entry = test.entries()[0]
                  check(entry.date === sent.date, "the entry takes the Date that left: " + entry.date + " " + sent.date)
                  test.gone = test.shown(test.thread)
                  check(test.gone.at === 0 && test.gone.date === sent.date, "its time, got " + test.gone.time)
                  check(sent.copy === null, "no copy before the sync")
                  MailService.retry()
              } },
            { what: "the sync brings the copy: the entry goes, the row stays as it was", timeout: 10000,
              until: () => {
                  test.watch()
                  return test.outcome(test.outboxes[1])?.copy !== null && test.entries().length === 0
              },
              then: () => {
                  const copy = test.outcome(test.outboxes[1]).copy
                  check(copy.thread === test.thread, "the copy is in the thread: " + JSON.stringify(copy))
                  check(test.same(test.shown(test.thread), test.gone), "the row after the copy: " + JSON.stringify(test.shown(test.thread)))
                  check(test.changed.length === 0, "the row never changed: " + test.changed.join(" "))
                  test.before = test.gone
                  test.key(Qt.Key_R)
              } },
            { what: "a second reply", until: () => compose.replying,
              then: () => {
                  test.reply.editor.insert(0, "Also: can we start at 10?")
                  test.key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "a third reply while it counts down", until: () => !compose.replying && test.onWay().length === 1,
              then: () => test.key(Qt.Key_R) },
            { what: "the third reply opens", until: () => compose.replying,
              then: () => {
                  test.reply.editor.insert(0, "I can bring the projector.")
                  test.key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "two replies on their way count two", timeout: 12000,
              until: () => test.entries().length === 2 && test.shown(test.thread)?.count === test.before.count + 2,
              then: () => check(test.shown(test.thread).at === 0, "on top") },
            { what: "both left", timeout: 10000,
              until: () => test.outbox().length === 0 && test.onWay().length === 0 && test.outboxes.slice(2).every(id => test.outcome(id)?.how === "sent")
                  && test.entries().length === 2 && test.entries().every(e => e.snippet !== ""),
              then: () => {
                  test.gone = test.shown(test.thread)
                  test.changed = []
                  MailService.retry()
              } },
            { what: "both copies sync and nothing changes", timeout: 10000,
              until: () => {
                  test.watch()
                  return test.outboxes.slice(2).every(id => test.outcome(id)?.copy) && test.entries().length === 0
              },
              then: () => {
                  check(test.gone.count === test.before.count + 2, "two more, got " + test.gone.count)
                  check(test.same(test.shown(test.thread), test.gone), "the row after the copies")
                  check(test.changed.length === 0, "the row never changed: " + test.changed.join(" "))
                  composeFile.setValue("undoSend", 0)
                  test.list.currentIndex = 5
              } },
            { what: "another thread opens", until: () => shell.currentThread === threads.threadId(5) && shell.thread !== null,
              then: () => {
                  test.thread = shell.currentThread
                  test.key(Qt.Key_R)
              } },
            { what: "its reply opens", until: () => compose.replying,
              then: () => {
                  test.reply.editor.insert(0, "Works for me too.")
                  test.list.rowMotion = true
                  test.key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "its row moves up and a reload comes while the rows slide", layout: false,
              until: () => threads.rowOf(test.thread) === 0,
              then: () => MailService.retry() },
            // The stage's own hold of the list at the launch is over first.
            { what: "every row at rest, each the model's", timeout: 4000,
              until: () => test.problems().length === 0 && test.entries().length <= 1 && !compose.stage.inboxHeld,
              then: () => {
                  check(test.problems().length === 0, test.problems().join("; "))
                  composeFile.setValue("undoSend", 10)
                  compose.toast.close()
                  test.held = threads.threadId(3)
                  test.unread = test.rowOf(test.held).unread
                  threads.hold = true
                  test.holdAt = Date.now()
                  MailService.setUnread(test.held, !test.unread)
              } },
            { what: "while the list holds, a reload's rows wait, 1 s at most", timeout: 3000,
              until: () => test.rowOf(test.held).unread !== test.unread,
              then: () => {
                  const waited = Date.now() - test.holdAt
                  check(waited >= 900, "the change waited for the hold's cap, got " + waited + " ms")
                  threads.hold = false
                  threads.hold = true
                  test.holdAt = Date.now()
                  MailService.setUnread(test.held, test.unread)
              } },
            { what: "the end of a hold shows what waited", layout: false, until: () => Date.now() - test.holdAt >= 300,
              then: () => {
                  check(test.rowOf(test.held).unread !== test.unread, "the change waits")
                  threads.hold = false
                  test.holdAt = Date.now()
              } },
            { what: "at once", timeout: 1000, until: () => test.rowOf(test.held).unread === test.unread },
            { what: "the toast closes", until: () => !compose.toast.visible },
        ]
    }
}
