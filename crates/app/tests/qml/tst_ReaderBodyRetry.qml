// env: HYPERBOX_DEMO_STATE=body-retry
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Folder headers arrive first. The source then reports offline, a server failure,
// and finally the requested body. A background read cannot satisfy the fixture.
Item {
    id: test
    width: 720
    height: 600
    readonly property bool busy: driver.busy
    property real messageId: stack.messages.length ? stack.messages[stack.messages.length - 1].id : -1

    ThreadListModel { id: inbox }
    ThreadReader { id: reader }
    MessageStack {
        id: stack
        width: parent.width
        reader: reader
        messages: reader.json ? JSON.parse(reader.json).messages : []
        openMessages: ({ [test.messageId]: true })
    }
    TestEvent { id: events }
    function find(item, match) {
        if (match(item)) return item
        for (const child of item.children) {
            const result = find(child, match)
            if (result) return result
        }
        return null
    }
    function card() { return find(stack, c => c instanceof MessageCard && c.messageId === test.messageId) }
    function retry() { return find(stack, c => c.objectName === "bodyRetry" && c.visible) }
    function check(ok, reason) { if (!ok) console.error("FAIL: " + reason) }

    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { until: () => inbox.threadCount > 0, then: () => reader.open(inbox.threadId(0)) },
            { until: () => stack.failedBodies[test.messageId] === "offline" && find(card(), c => c.objectName === "bodyStatusLine" && c.visible), then: () => {
                check(card().bodyState === "offline", "offline message is visible")
                check(!retry(), "an offline body downloads by itself: no Try again")
                check(!find(card(), c => c instanceof Skeleton && c.visible), "a stopped fetch releases its loading status")
                stack.offline = true
                stack.offline = false
            }},
            { until: () => stack.failedBodies[test.messageId] === "failed" && retry()?.width > 0, then: () => {
                stack.requestExpandedBodies()
            }},
            { until: () => driver.waited >= 350, then: () => {
                check(stack.failedBodies[test.messageId] === "failed", "a metadata refresh does not retry a failed download")
                const button = retry()
                check(button && button.mapToItem(card(), button.width, 0).x <= card().width - 17,
                      "Retry is inset inside the card")
                if (button) events.mouseClick(button, button.width / 2, button.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
            }},
            { until: () => stack.messages.length && !stack.byId[test.messageId]?.loading && !retry(), then: () => {
                check(Object.keys(stack.failedBodies).length === 0, "saved body clears the failure")
            }}
        ]
    }
}
