import QtQuick
import Hyperbox.Ui

// Keep the native forms' raw inputs and request identity while another workspace is active.
// Only a write acknowledgement can release a pending navigation.
Item {
    id: drafts
    required property var model
    required property var snapshotForm
    required property bool persistent
    signal suspendForm(string kind)
    signal leaveReady(string destination)

    property var retained: null
    property bool suspending: false
    property bool leaveApproved: false
    property bool writing: false
    property bool readFailed: false
    property bool reading: false
    property var acknowledgements: []
    property var failedWrite: null
    readonly property bool recoveryNeeded: readFailed || failedWrite !== null
    property string destination: ""
    property string savedKey: ""
    property string writingKey: ""
    property string writingJson: ""

    function read() {
        if (!reading && persistent && typeof model.readWorkspaceDraft === "function") {
            reading = true
            model.readWorkspaceDraft()
        }
    }
    function enqueue(command) {
        acknowledgements.push(command)
        model.saveWorkspaceDraft(command.key, command.json)
    }
    function retryRecovery() {
        if (failedWrite) {
            const command = failedWrite
            failedWrite = null
            enqueue(command)
        } else read()
    }
    function suspend(snapshot = snapshotForm()) {
        if (!snapshot) return
        retained = snapshot
        suspending = true
        suspendForm(snapshot.kind)
    }
    function cancelLeave() {
        destination = ""
        leaveApproved = false
        if (warning.item?.visible) warning.item.close()
    }
    function prepareLeave(target) {
        if (leaveApproved) { leaveApproved = false; return true }
        const snapshot = snapshotForm()
        if (!snapshot) return true
        if (!persistent || typeof model.saveWorkspaceDraft !== "function") {
            suspend(snapshot)
            return true
        }
        destination = target
        if (!writing) {
            writingKey = snapshot.calendarKey
            writingJson = JSON.stringify(snapshot)
            writing = true
            enqueue({purpose:"leave",key:writingKey,json:writingJson})
        }
        return false
    }
    function clearSaved() {
        if (!savedKey || typeof model.saveWorkspaceDraft !== "function") return
        const key = savedKey
        savedKey = ""
        enqueue({purpose:"clear",key,json:""})
    }
    function formClosed() {
        if (suspending) { suspending = false; return }
        destination = ""
        clearSaved()
    }
    function writeFinished(ok, clearing) {
        const command = acknowledgements.shift()
        if (!command) return
        if (command.purpose !== "leave") {
            if (!ok) failedWrite = command
            return
        }
        if (clearing || !writing) return
        writing = false
        if (ok) {
            savedKey = writingKey
            failedWrite = null
        }
        const snapshot = snapshotForm()
        if (!destination) {
            if (!snapshot && !retained) clearSaved()
            return
        }
        if (!ok) {
            warning.active = true
            warning.item.open()
            return
        }
        // A title/time may have changed while SQLite was writing the first revision.
        if (snapshot && JSON.stringify(snapshot) !== writingJson) {
            prepareLeave(destination)
            return
        }
        suspend(snapshot)
        const target = destination
        destination = ""
        leaveApproved = true
        leaveReady(target)
        leaveApproved = false
    }
    function eventFinished(requestId,error,uncertain) {
        if (retained?.fields?.requestId !== requestId) return
        if (error) {
            retained.fields.uncertain = uncertain === true
            if (retained.kind === "create") retained.fields.errorText = error
            else retained.fields.failure = error
            if (persistent && typeof model.saveWorkspaceDraft === "function")
                enqueue({purpose:"update",key:retained.calendarKey,json:JSON.stringify(retained)})
        } else {
            retained = null
            clearSaved()
        }
    }
    Connections {
        target: drafts.model
        ignoreUnknownSignals: true
        function onWorkspaceDraftSaved(ok, clearing) { drafts.writeFinished(ok, clearing) }
        function onWorkspaceDraftRead(json, ok) {
            drafts.reading = false
            drafts.readFailed = ok === false
            if (drafts.readFailed || !json || drafts.retained || drafts.snapshotForm()) return
            try {
                const draft = JSON.parse(json)
                if (draft?.version !== 1 || !["create","edit"].includes(draft.kind) || !draft.fields?.requestId || !draft.calendarKey) {
                    drafts.readFailed = true
                    return
                }
                drafts.savedKey = draft.calendarKey
                drafts.retained = draft
            } catch (_) { drafts.readFailed = true }
        }
    }
    Loader {
        id: warning
        active: false
        sourceComponent: Dialog {
            title: qsTr("Hyperbox could not keep your event draft")
            body: qsTr("Your edits are still here. Retry to save them before leaving Calendar.")
            cancelText: qsTr("Keep editing")
            confirmText: qsTr("Retry and switch")
            onRejected: drafts.cancelLeave()
            onAccepted: if (drafts.destination) drafts.prepareLeave(drafts.destination)
        }
    }
}
