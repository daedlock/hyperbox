import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Edit draft on the card of a server draft, then Discard on the
// same card before the server answers: the draft is discarded and does not open after that. The
// demo has no server draft and answers each question for one with a failure. So the test counts the
// questions and gives the composer's answer to each (Composer.draftOpened), with a real saved draft.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 1280
    height: 800

    readonly property var compose: shell.compose
    readonly property var sheet: compose.sheet
    readonly property var drafts: JSON.parse(Composer.draftsJson || "[]")
    readonly property var card: ({ id: 999999, draft: true, draft_key: "" })
    property string draftId: ""
    property string answer: ""
    property int questions: 0

    Connections {
        target: Composer
        function onDraftOpened(json, asked) { test.answer = json }
        function onDraftOpenFailed(text, asked) {
            // The first question has its answer already.
            if (++test.questions > 1) Composer.draftOpened(test.answer, String(test.card.id))
        }
    }
    AppShell { id: shell; anchors.fill: parent }

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function saved() { return drafts.some(d => d.id === draftId) }

    StepDriver {
        id: driver
        steps: [
            { what: "the shell loads", until: () => shell.nav.accounts.length > 0, then: () => compose.newMessage() },
            { what: "a message opens", until: () => sheet.opened, then: () => {
                sheet.bodyEditor.insert(0, "on the server")
                test.draftId = compose.sheetState.draftId
                sheet.close()
            } },
            { what: "its draft is saved", until: () => !sheet.visible && test.saved(), then: () => compose.resumeDraft(test.draftId) },
            { what: "the draft opens", until: () => sheet.opened && test.answer !== "", then: () => sheet.close() },
            { what: "Edit draft, then Discard on the same card", until: () => !sheet.visible, then: () => {
                compose.editDraftMessage(test.card)
                compose.discardDraftMessage(test.card)
                Composer.draftOpened(test.answer, String(test.card.id))
            } },
            { what: "the draft is discarded", until: () => test.questions > 0 && !test.saved() },
            { what: "time for a second answer", until: () => driver.waited >= 500, then: () => {
                check(!sheet.visible, "the discarded draft opened again")
                check(test.questions === 1, "the server is asked once, got " + test.questions)
                sheet.close()
            } },
            // A toast that waited for the last one shows when that one closes.
            { what: "no sheet and no toast is left", until: () => {
                if (compose.toast.opened) compose.toast.close()
                return !sheet.visible && !compose.toast.visible && compose.waitingToast === null
            } },
        ]
    }
}
