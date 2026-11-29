import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The platform pointer enters an Undo toast shortly before its ten-second deadline. The
// delivery worker must wait beyond that deadline, then honor the remaining time on leave.
Item {
    id: test
    readonly property bool busy: driver.busy
    property double heldAt
    property double releasedAt
    property real progress

    AppShell { id: shell; anchors.fill: parent }
    readonly property var flow: shell.compose
    readonly property var toast: flow.toast

    StepDriver {
        id: driver
        interval: 30
        // The capture's own limit: the toast waits most of its ten seconds before the hover.
        timeout: 15000
        steps: [
            { what: "the accounts load", until: () => test.flow.accounts.length > 0,
              then: () => test.flow.send({ key: 1, kind: "new", account: test.flow.accounts[0].id,
                  message: -1, recipients: [{name: "Lina", email: "lina@example.com", field: "to", invalid: false}],
                  subject: "Hover before sending", text: "Hello Lina." }) },
            { what: "the toast nears its deadline", until: () => test.toast.opened && test.toast.remaining < 0.22,
              then: () => {
                  const item = test.toast.contentItem
                  const position = item.mapToItem(null, item.width / 2, item.height / 2)
                  WheelInput.movePointer(position.x, position.y)
              } },
            { what: "the hover holds the message", until: () => test.toast.paused && test.flow.heldOutbox >= 0,
              then: () => {
                  test.progress = test.toast.remaining
                  test.heldAt = Date.now()
              } },
            { what: "the hover lasts past the deadline", until: () => Date.now() - test.heldAt >= 3100,
              then: () => {
                  if (test.flow.waiting !== 1 || !test.toast.visible || Math.abs(test.progress - test.toast.remaining) > 0.01)
                      throw new Error("The message or countdown advanced during hover")
                  WheelInput.movePointer(5, 5)
                  test.releasedAt = Date.now()
              } },
            { what: "the message is sent", until: () => test.flow.waiting === 0,
              then: () => {
                  if (test.flow.heldOutbox >= 0 || Date.now() - test.releasedAt < 800)
                      throw new Error("Leaving the toast skipped the remaining undo time")
              } },
        ]
    }
}
