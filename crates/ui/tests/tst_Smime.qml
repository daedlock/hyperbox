import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox.Ui
import "support"

// Signature states stay local to a message and disappear on row reuse.
Item {
    id: test
    readonly property bool busy: driver.busy
    function named(item, name) {
        if (item.objectName === name) return item
        for (const child of item.children) {
            const found = named(child, name)
            if (found) return found
        }
        return null
    }
    function click(item) {
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function choice() { return named(send.menu.contentItem, "smimeSign") }
    TestEvent { id: events }
    ColumnLayout {
        anchors { fill: parent; margins: 24 }
        ThreadRow {
            id: row
            Layout.fillWidth: true
            from: "Alice"
            subject: "Project notes"
            time: "09:30"
            smime: "verified"
        }
        MessageCard {
            id: message
            Layout.fillWidth: true
            from: "Alice"
            email: "alice@example.com"
            time: "09:30"
            smime: "verified"
        }
        Item { Layout.fillHeight: true }
        SendButton { id: send; signDefault: true }
    }

    StepDriver {
        id: driver
        steps: [
            { what: "verified message and list row", until: () => named(row, "rowSmime")?.text === "Verified"
                && named(message, "messageSmime")?.text === "S/MIME verified",
              then: () => { row.smime = "invalid"; message.smime = "untrusted" } },
            { what: "different results for different messages", until: () => named(row, "rowSmime")?.text === "Invalid"
                && named(message, "messageSmime")?.text === "S/MIME untrusted",
              then: () => { row.smime = ""; message.smime = ""; click(send.menuButton) } },
            { what: "unsigned mail has no badge and the menu follows the default",
              until: () => !named(row, "rowSmime") && !named(message, "messageSmime") && send.menu?.opened && choice()?.checked,
              then: () => click(choice()) },
            { what: "this message opts out", until: () => send.sign === false && !send.menuOpen,
              then: () => { send.reset(); send.signDefault = false; click(send.menuButton) } },
            { what: "the next message starts with its own default", until: () => send.menu?.opened && !choice()?.checked && send.sign === null,
              then: () => click(choice()) },
            { what: "this message opts in", until: () => send.sign === true }
        ]
    }
}
