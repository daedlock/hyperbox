import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A mail waits in its undo window while another draft takes in a
// large folder, which Hyperbox zips first. Z must take the mail back at once: behind the zip, the
// undo came after the window, and the mail left.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property int timeout: 60000
    readonly property string mail: Composer.newDraftId()
    readonly property string other: Composer.newDraftId()
    property real outbox: -1
    // The answers of the composer, in the order they came.
    property var answers: []

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function note(answer) { answers = answers.concat([answer]) }
    function draft(id, subject, attachments) {
        return JSON.stringify({ draftId: id, kind: "new", account: 1, subject: subject, text: "Hello", html: "", message: -1,
                                recipients: [{ name: "Lina", email: "lina@example.com", field: "to" }],
                                attachments: attachments, inlineFiles: [], undoMs: 60000 })
    }

    Connections {
        target: Composer
        function onDraftSaved(id) { test.note(id === test.mail ? "mail saved" : "folder saved") }
        function onDraftFailed(id, revision, text) { console.error("FAIL: " + text) }
        function onRefused(key, text) { console.error("FAIL: " + text) }
        function onSent(key, outbox) { test.outbox = outbox }
        function onUndone(outbox) { test.note("undone") }
        function onUndoFailed(outbox, text) { console.error("FAIL: " + text) }
        function onDraftFileProgress() { if (!test.answers.includes("zipping")) test.note("zipping") }
    }

    StepDriver {
        id: driver
        timeout: 60000
        steps: [
            { what: "the inbox is there", until: () => Startup.ready, then: () => Composer.saveDraft(mail, draft(mail, "Take me back", []), 1) },
            { what: "the mail is saved", until: () => answers.includes("mail saved"), then: () => Composer.send(1, draft(mail, "Take me back", [])) },
            // The folder with all the source of Hyperbox: its zip takes much longer than an undo.
            { what: "the mail waits in the Outbox", until: () => outbox >= 0, then: () =>
                  Composer.saveDraft(other, draft(other, "Files", [{ fileId: "stored:0", name: "crates", state: "adding", sourceUrl: String(Qt.resolvedUrl("../../../../crates")) }]), 1) },
            { what: "the folder goes into a zip", until: () => answers.includes("zipping"), then: () => Composer.undo(outbox) },
            { what: "both are done", until: () => answers.includes("undone") && answers.includes("folder saved"), then: () => {
                  check(answers.indexOf("undone") < answers.indexOf("folder saved"), "the mail is back before the folder is in, got " + answers.join(", "))
                  check(JSON.parse(Composer.outboxJson).length === 0, "the Outbox is empty")
              } }
        ]
    }
}
