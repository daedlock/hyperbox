import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

Item {
    id: test
    readonly property bool busy: driver.busy
    property int openedIndex: -1
    property int externalIndex: -1
    property int removedIndex: -1
    property bool handledPaste: false
    property var dropped: []
    property bool sendSeen: false
    property bool attachSeen: false
    function check(value, message) { if (!value) console.warn("compose files: " + message) }
    TestEvent { id: input }
    InlineReply {
        id: reply
        width: 620
        Component.onCompleted: editor.load("", "Draft selection")
        attachments: [{name: "one.txt", size: "48 KB", kind: "text"}]
        onAttachmentOpened: index => test.openedIndex = index
        onAttachmentOpenExternal: index => test.externalIndex = index
        onAttachmentRemoved: index => test.removedIndex = index
        onFilesDropped: urls => test.dropped = urls
        onSendClicked: test.sendSeen = true
        onAttachClicked: test.attachSeen = true
        pasteAttachment: function() { test.handledPaste = true; return true }
    }
    ComposeSheet { id: sheet; recipients: [{name: "Lina"}]; body: "Draft"; attachments: [{name: "sheet.txt", size: "2 KB"}] }
    function named(item, name) {
        if (item.objectName === name) return item
        for (const child of item.children ?? []) {
            const hit = named(child, name)
            if (hit) return hit
        }
        return null
    }
    StepDriver {
        id: driver
        interval: 100
        steps: [
            { what: "the reply's file keys, paste and drop", then: () => {
                  const chip = reply.attachmentChipAt(0)
                  test.check(chip && chip.Accessible.name.includes("one.txt"), "draft chip")
                  if (!chip) return driver.fail("the draft has no chip")
                  chip.forceActiveFocus()
                  input.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
                  input.keyClick(Qt.Key_O, Qt.ControlModifier, -1)
                  input.keyClick(Qt.Key_Delete, Qt.NoModifier, -1)
                  test.check(test.openedIndex === 0 && test.externalIndex === 0 && test.removedIndex === 0, "open, desktop and remove keyboard actions")
                  reply.attachments = [reply.attachments[0], {name: "two.pdf", size: "2 MB", kind: "pdf"}]
                  test.check(chip === reply.attachmentChipAt(0), "first chip keeps its focus identity")
                  reply.editor.forceActiveFocus()
                  reply.canSend = false
                  input.keyClick(Qt.Key_Return, Qt.ControlModifier, -1)
                  test.check(!test.sendSeen, "disabled Send blocks the keyboard shortcut")
                  input.keyClick(Qt.Key_A, Qt.ControlModifier | Qt.ShiftModifier, -1)
                  test.check(test.attachSeen, "keyboard attach invokes the owner")
                  reply.editor.select(0, 5)
                  input.keyClick(Qt.Key_V, Qt.ControlModifier, -1)
                  test.check(test.handledPaste && reply.editor.selectedText === "Draft", "image paste preserves draft selection")
                  const drop = test.named(reply, "composeBodyDrop")
                  for (const advertised of [{formats: ["text/uri-list"]}, {keys: ["text/uri-list"]}]) {
                      const offer = Object.assign({urls: [], hasUrls: false}, advertised)
                      drop.enterFiles(offer)
                      test.check(offer.accepted && drop.instruction === "Drop to attach files to your reply", "unresolved URI offer shows the generic action")
                      drop.cancel()
                      drop.dropFiles({urls: ["file:///tmp/late.txt"]})
                      test.check(test.dropped.length === 0, "late URL cannot revive a canceled offer")
                      drop.enterFiles(offer)
                      const remoteOnly = {urls: ["https://example.org/late"], accepted: true}
                      drop.dropFiles(remoteOnly)
                      test.check(!remoteOnly.accepted && test.dropped.length === 0, "late remote-only offer is rejected")
                      drop.enterFiles(offer)
                      drop.dropFiles({urls: ["file:///tmp/late.txt"], accept: function() {}})
                      test.check(test.dropped[0] === "file:///tmp/late.txt", "late local URL is accepted")
                      test.dropped = []
                  }
                  const mock = {hasUrls: true, urls: ["file:///tmp/sample.pdf", "https://example.org/remote"], accept: function() {}}
                  drop.enterFiles(mock)
                  test.check(drop.count === 1 && mock.accepted, "only local files activate body")
                  drop.cancel()
                  drop.dropFiles(mock)
                  test.check(test.dropped.length === 0, "canceled drag cannot add a file")
                  drop.enterFiles(mock)
                  drop.dropFiles(mock)
                  test.check(test.dropped.length === 1 && test.dropped[0] === "file:///tmp/sample.pdf", "only local URLs reach the owner")
                  test.check(reply.editor.selectedText === "Draft" && drop.count === 0, "drop preserves selection")
              } },
            { what: "the reply's chip buttons and progress", then: () => {
                  const chip = reply.attachmentChipAt(0)
                  const remove = test.named(chip, "removeDraftFile")
                  test.openedIndex = -1
                  test.removedIndex = -1
                  input.mouseClick(remove, remove.width / 2, remove.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                  test.check(test.removedIndex === 0 && test.openedIndex === -1, "Remove acts on its own file without opening it")
                  input.mouseClick(chip, 24, chip.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                  test.check(test.openedIndex === 0, "click the thumbnail to preview")
                  reply.attachments = [{name: "pending.txt", phase: "adding"}]
                  test.check(reply.attachmentChipAt(0).meta === "Adding…", "unknown progress has no invented percentage")
                  reply.attachments = [{name: "pending.txt", phase: "adding", progress: 0}]
                  test.check(reply.attachmentChipAt(0).meta.includes("0%"), "reported zero progress is shown")
                  sheet.open()
              } },
            { what: "the sheet shares the file tray", then: () => {
                  const chip = sheet.attachmentChipAt(0)
                  test.check(chip && chip.Accessible.name.includes("sheet.txt"), "sheet shares the file tray")
                  const drop = test.named(sheet.contentItem, "composeBodyDrop")
                  test.check(drop && chip && drop.mapToItem(chip, 0, drop.height).y <= 0, "the tray is outside the body drop target")
                  sheet.close()
              } },
        ]
    }
}
