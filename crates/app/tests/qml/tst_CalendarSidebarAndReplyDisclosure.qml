import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

Item {
    id: test
    readonly property bool busy: driver.busy
    property var first
    property var second
    property var quote
    property real secondTop: 0
    property real lifted: 0
    readonly property date day: new Date(2026, 10, 12, 12)
    TestEvent { id: input }
    CalendarPalette { id: colors }
    CalendarWeekSidebar {
        id: side
        width: 275; height: 650
        rangeStart: test.day; focusDate: test.day; today: test.day; viewMode: "week"
        busyDays: []; hiddenCalendars: []; firstDay: 0; scope: ""; paletteData: colors
        accounts: ["Account A", "Account B"].map((key, i) => ({
            key: key, name: key, tone: i+1, calendars: ["Personal", "Work"].map((c, n) => ({name: c, key: key+c, shade: n}))
        }))
        onScopeRequested: key => scope = key
    }
    InlineReply {
        id: reply
        x: 330; width: 510; height: implicitHeight
        quote: "Friday at noon<br>Earlier in the thread<br>See you then."
    }
    function find(item, predicate) {
        if (predicate(item)) return item
        for (const child of item.children) {
            const result = find(child, predicate)
            if (result) return result
        }
        return null
    }
    function check(value, message) {
        if (!value) driver.fail("sidebar or reply disclosure: " + message)
    }
    function activate(item) {
        item.forceActiveFocus(Qt.TabFocusReason)
        input.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
    }
    function group(name) { return find(side, i => i.lift !== undefined && i.text === name && i.visible) }
    function clickHead(group, modifiers = Qt.NoModifier) {
        input.mouseClick(group.head, 20, group.head.height / 2, Qt.LeftButton, modifiers, -1)
    }
    function quoteButton() { return find(reply, i => i.text?.includes("quoted text") && i.clicked !== undefined) }
    StepDriver {
        id: driver
        interval: 16
        timeout: 1920
        steps: [
            // All accounts (sidebar.md S11): every group is closed at first; a closed calendar group
            // shows its calendars' colors on its head.
            { what: "both groups are closed",
              until: () => {
                  test.first = test.group("Account A")
                  test.second = test.group("Account B")
                  test.quote = find(reply, i => i.objectName === "replyQuoteDisclosure")
                  return !!test.first && !!test.second && !!test.quote && !!test.quoteButton()
              },
              then: () => {
                  check(!test.first.open && !test.second.open && !test.first.item && !test.second.item
                        && test.first.progress === 0, "every group is closed and makes no rows")
                  check(test.first.swatches.length === 2 && test.first.swatches.every(c => c.on), "the head shows two shown calendars")
                  test.secondTop = test.second.y
                  Theme.motionScale = 1
                  test.clickHead(test.first)
              } },
            // The first group opens: the layout takes its height at once, and the group below
            // glides down with the clip's edge (a Translate), not in one jump.
            { what: "the first group opens and the second glides", layout: false,
              until: () => test.first.moving && test.first.progress > 0.1 && test.first.progress < 0.9,
              then: () => {
                  check(test.first.open && !!test.first.item && side.scope === "", "the head opens the group without a change of scope")
                  check(test.second.y > test.secondTop && test.second.lift > 0, "the layout moved once and the second group is lifted")
                  test.lifted = test.second.y - test.second.lift
                  check(test.lifted > test.secondTop && test.lifted < test.second.y, "the second group is drawn between its two places")
              } },
            { what: "the open ends", until: () => !test.first.moving,
              then: () => {
                  check(test.first.progress === 1 && test.second.lift === 0, "the group is open and the second group is in its place")
                  // A second click at the same point closes it (the head did not move).
                  test.clickHead(test.first)
              } },
            { what: "the first group closes", until: () => !test.first.moving && !test.first.item,
              then: () => {
                  check(!test.first.open && test.first.progress === 0 && test.second.y === test.secondTop && side.scope === "",
                        "the group gives its space back and the scope stays")
                  // Keys: Space opens, the focus stays on the head.
                  test.second.head.forceActiveFocus(Qt.TabFocusReason)
                  input.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
              } },
            { what: "Space opens the second group", until: () => !test.second.moving && test.second.progress === 1,
              then: () => {
                  check(test.second.open && test.second.head.activeFocus, "the head keeps the focus")
                  input.keyClick(Qt.Key_Left, Qt.NoModifier, -1)
              } },
            { what: "Left closes it", until: () => !test.second.moving && !test.second.item,
              then: () => {
                  // Alt+click: every group.
                  test.clickHead(test.first, Qt.AltModifier)
              } },
            { what: "Alt+click opens every group", until: () => !test.first.moving && !test.second.moving && test.second.progress === 1,
              then: () => {
                  check(side.openGroups.length === 2, "both groups are open")
                  test.clickHead(test.second, Qt.AltModifier)
              } },
            { what: "Alt+click closes every group", until: () => !test.first.item && !test.second.item,
              then: () => activate(test.quoteButton()) },
            { what: "the quoted text opens", until: () => !!test.quote.item,
              then: () => {
                  const btn = test.quoteButton()
                  check(test.quote.clip && test.quote.item.text === reply.quote && btn.activeFocus, "quoted reply opens with focus and intact text")
                  activate(btn)
              } },
            { what: "the quoted text closes", until: () => !(test.quote.moving || test.quote.progress || test.quote.item),
              then: () => {
                  const btn = test.quoteButton()
                  check(!reply.quoteOpen && reply.quote.includes("noon"), "unloading quote preserves the reply")
                  // Reduced motion: nothing moves, the rows still fade in over duration-exit.
                  Theme.motionScale = 0
                  test.clickHead(test.first)
                  check(test.first.progress === 1 && test.second.lift === 0 && !!test.first.item, "reduced motion opens the group at once")
                  activate(btn)
                  check(test.quote.progress === 1 && test.quote.item && !test.quote.moving, "reduced motion reveals the reply immediately")
              } },
            { what: "the reduced fade ends", until: () => !test.first.moving,
              then: () => { Theme.motionScale = 1 } },
        ]
    }
}
