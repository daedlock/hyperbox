import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox.Ui
import "support"

// A draft in a thread (artboard ThreadDraft). The card of a draft shows the Draft badge and Edit
// draft and Discard in place of Reply, Reply all and More; a click on each gives its signal. The
// reply draft line shows the badge, the saved time, and Edit, which opens the draft as the line does.
Item {
    id: test
    width: 720
    height: 400
    readonly property bool busy: driver.busy
    property int edits: 0
    property int discards: 0
    property int lineOpens: 0

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    TestEvent { id: events }
    function click(item) {
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function find(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    function named(item, name) { return find(item, i => i.objectName === name) }

    ColumnLayout {
        anchors { fill: parent; margins: 20 }
        spacing: 8
        MessageCard {
            id: card
            Layout.fillWidth: true
            from: "You"
            email: "to Lina Haddad"
            time: "Saved 09:40"
            draft: true
            canReplyAll: true
            onEditDraftClicked: test.edits++
            onDiscardDraftClicked: test.discards++
        }
        MessageCard {
            id: sent
            Layout.fillWidth: true
            from: "Lina Haddad"
            time: "09:41"
            canReplyAll: true
        }
        ReplyDraftLine {
            id: line
            Layout.fillWidth: true
            to: ["Omar Farouk"]
            text: "Thursday works for me too."
            saved: "Saved 09:40"
            onClicked: test.lineOpens++
        }
    }

    StepDriver {
        id: driver
        steps: [
            { what: "the draft card shows its badge and draft actions", until: () => named(card, "messageEditDraftButton")?.visible === true,
              then: () => {
                  check(named(card, "messageDraftBadge")?.visible, "the draft card shows the Draft badge")
                  check(!named(card, "messageReplyButton")?.visible, "a draft has no Reply")
                  check(!named(sent, "messageDraftBadge")?.visible, "a sent message has no Draft badge")
                  check(named(sent, "messageReplyButton")?.visible, "a sent message keeps Reply")
                  click(named(card, "messageEditDraftButton"))
                  click(named(card, "messageDiscardDraftButton"))
              } },
            { what: "Edit draft and Discard give their signals", until: () => test.edits === 1 && test.discards === 1,
              then: () => {
                  check(find(line, i => i.text === "Saved 09:40")?.visible, "the line shows when it was saved")
                  check(line.who === "to Omar Farouk", "the line names the recipient, got " + line.who)
                  click(named(line, "draftEditButton"))
              } },
            { what: "Edit on the line opens the draft", until: () => test.lineOpens === 1 }
        ]
    }
}
