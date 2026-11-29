import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Exercise the native compose entry points with local fixtures. Record desktop requests
// at the last boundary so the regression can run on a developer's normal desktop.
Item {
    id: test
    readonly property bool busy: driver.busy
    property string draftId
    property var launches: []
    readonly property var flow: shell.compose
    readonly property var sheet: flow.sheet
    readonly property var reply: flow.replyEditor
    readonly property var preview: flow.attachmentPreview
    readonly property url prose: Qt.resolvedUrl("../fixtures/mail/reply-chain.txt")
    readonly property url other: Qt.resolvedUrl("../../private-sqlite.map")
    AppShell { id: shell; anchors.fill: parent }
    TestCase { id: input; when: false }

    function check(ok, detail) { if (!ok) console.error("FAIL: " + detail) }
    function chip(i) { return sheet.attachmentChipAt(i) }
    function textShown() { return preview.opened && preview.viewer?.text?.startsWith("Yes, 9 works for me.") }
    function clickAction(item, label) {
        if (!item || !item.visible) return false
        if (item.text === label && item.clicked !== undefined) {
            input.mouseClick(item)
            return true
        }
        return (item.children ?? []).some(child => clickAction(child, label))
    }
    StepDriver {
        id: driver
        interval: 30
        // No step limit of its own: the capture stops the test after 15 s.
        timeout: 15000
        steps: [
            { what: "a thread is open", until: () => !!shell.thread, then: () => flow.newMessage() },
            { what: "the sheet opens", until: () => sheet.opened, then: () => {
                draftId = flow.sheetState.draftId
                preview.launchHandler = (url, ask) => { launches = launches.concat([{url: String(url), ask}]) }
                sheet.bodyEditor.insert(0, "Edited draft")
                sheet.bodyEditor.cursorPosition = 4
                sheet.filesDropped([prose, other])
            } },
            { what: "both chips can preview", until: () => chip(0)?.previewable && chip(1)?.previewable && chip(0).opacity === 1,
              then: () => input.mouseClick(chip(0), 18, chip(0).height / 2) },
            { what: "the text file shows", until: textShown, then: () => {
                check(String(preview.source) !== String(prose), "the viewer uses the draft copy")
                input.keyClick(Qt.Key_Right)
            } },
            { what: "the next file is unsupported", until: () => preview.phase === "unsupported",
              then: () => check(clickAction(preview.contentItem, "Open in app"), "Open in app") },
            { what: "the default app opens", until: () => launches.length === 1,
              then: () => check(clickAction(preview.contentItem, "Open with…"), "Open with") },
            { what: "the chooser opens", until: () => launches.length === 2, then: () => {
                check(!launches[0].ask && launches[1].ask && launches[0].url === launches[1].url, "default app and chooser")
                input.keyClick(Qt.Key_Escape)
            } },
            { what: "the preview closes to its chip", until: () => !preview.visible && chip(1).activeFocus, then: () => {
                check(sheet.bodyEditor.cursorPosition === 4 && sheet.bodyEditor.getText(0, sheet.bodyEditor.length) === "Edited draft", "draft and caret preserved")
                sheet.close()
            } },
            { what: "the closed draft is saved", until: () => !sheet.visible && JSON.parse(Composer.draftsJson || "[]").some(d => d.id === draftId),
              then: () => flow.resumeDraft(draftId) },
            { what: "the draft resumes with its chip", until: () => sheet.opened && !!chip(0),
              then: () => { chip(0).forceActiveFocus(); input.keyClick(Qt.Key_Return) } },
            { what: "Return previews the chip", until: textShown, then: () => input.keyClick(Qt.Key_Escape) },
            { what: "the preview closes", until: () => !preview.visible, then: () => sheet.close() },
            { what: "the sheet closes", until: () => !sheet.visible, then: () => flow.reply(false) },
            { what: "the reply opens", until: () => flow.replying && reply.visible, then: () => reply.filesDropped([prose]) },
            { what: "the reply chip can preview", until: () => reply.attachmentChipAt(0)?.previewable, then: () => {
                reply.attachmentChipAt(0).forceActiveFocus()
                input.keyClick(Qt.Key_Space)
            } },
            { what: "Space previews the reply chip", until: textShown, then: () => input.keyClick(Qt.Key_Escape) },
            { what: "the preview closes to the reply chip", until: () => !preview.visible && reply.attachmentChipAt(0).activeFocus },
        ]
    }
}
