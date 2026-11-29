import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Use the normal reader, with two independent choices in the same conversation.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real earlier: -1
    property real newest: -1
    readonly property var flight: shell.thread?.subject === "Flight change for Friday"
    AppShell { id: shell; anchors.fill: parent }
    TestEvent { id: events }

    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        return null
    }
    function card(id) { return find(shell.readerPane, c => c.messageId === id && c.expandClicked !== undefined) }
    function disclosure(id) { return find(card(id), c => c.objectName === "messageDisclosure") }
    function click(item) { events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function select(row) { click(shell.listPane.listView.itemAtIndex(row)) }
    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }

    StepDriver {
        id: driver
        interval: 25
        timeout: 4000
        steps: [
            { what: "the flight thread shows its three cards", until: () => flight && shell.messages.length === 3 && card(shell.messages[2].id)?.y > 0,
              then: () => {
                  earlier = shell.messages[0].id
                  newest = shell.messages[2].id
                  click(disclosure(earlier))
              } },
            { what: "the earlier message opens", until: () => card(earlier) && !card(earlier).collapsed,
              then: () => click(disclosure(newest)) },
            { what: "the newest message closes", until: () => card(newest)?.collapsed,
              then: () => click(find(card(earlier), c => c.Accessible.description === "Show details" && c.clicked !== undefined)) },
            { what: "the earlier message shows its details", until: () => !!card(earlier)?.details, then: () => select(1) },
            { what: "the other conversation opens", until: () => shell.thread?.subject === "Re: March invoice",
              then: () => {
                  check(!card(earlier), "the other conversation has its own cards")
                  select(0)
              } },
            { what: "the flight thread opens again", until: () => flight && !!card(earlier) && !!card(newest),
              then: () => {
                  check(!card(earlier).collapsed, "the earlier message stays open on return")
                  check(card(newest).collapsed, "the explicitly closed newest message stays closed")
                  check(!!card(earlier).details, "the earlier message keeps its details panel")
                  check(card(earlier).bodyComponent !== null, "the open message has its saved page")
                  shell.toggleStar()
              } },
            { what: "the star is set", until: () => flight && shell.messages.some(m => m.starred),
              then: () => {
                  check(!card(earlier).collapsed && card(newest).collapsed && !!card(earlier).details,
                        "a local flag change preserves the reader state")
              } },
        ]
    }
}
