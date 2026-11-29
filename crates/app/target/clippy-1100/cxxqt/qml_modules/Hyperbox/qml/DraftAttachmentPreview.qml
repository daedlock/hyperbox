import QtCore
import QtQuick
import QtQuick.Dialogs
import Hyperbox
import Hyperbox.Ui

// The same popup that MessageStack uses. The draft stores bytes, so an action first
// asks its composer for a private local copy. No file content passes through QML.
AttachmentPreview {
    id: root

    property var attachments: []
    property var chipAt: null
    property var inspection: null
    property url localSource
    property int revision: 0
    property var pending: ({})
    property var localCopies: ({})
    property var savedFiles: ({})
    property var launchHandler: (file, ask) => desktop.launch(file, ask)
    signal launchRequested(url file, bool ask)
    onLaunchRequested: (file, ask) => launchHandler(file, ask)
    signal notification(string message, bool error)

    readonly property var current: attachments[index] ?? null
    files: attachments.map(f => ({name: f.name, size: Format.size(f.size)}))
    kind: inspection?.kind ?? (current ? desktop.kind(current.name, mime(current)) : "other")
    phase: inspection ? localPhase(inspection) : "loading"
    source: inspection ? localSource : ""
    format: inspection?.format ?? (current?.name ?? "").split(".").pop().toUpperCase()
    animated: format === "GIF" || format === "WebP"
    runsCode: current ? desktop.runsCode(current.name) : false
    saved: !!(current && savedFiles[key(current)])

    function mime(f) { return f.mime_type ?? f.mimeType ?? "" }
    // The downloaded copy of a forwarded file, by key, while its draft copy is asked for.
    property var downloaded: ({})
    function key(f) { return JSON.stringify([f.draftId, f.fileId]) }
    function warn(error) {
        if (visible) showToast(error, "", "error")
        else notification(error, true)
    }
    function note(message, action, run) {
        if (visible) showToast(message, action, "", run)
        else notification(message, false)
    }
    function localFile(f) {
        return new Promise((resolve, reject) => {
            if (!f || !f.draftId || !f.fileId) {
                reject(qsTr("Could not read this attachment."))
                return
            }
            const k = key(f)
            if (localCopies[k]) {
                resolve(localCopies[k])
                return
            }
            if (pending[k]) {
                pending[k].push({resolve, reject})
                return
            }
            pending[k] = [{resolve, reject}]
            downloaded[k] = f.forwarded && f.sourceUrl?.startsWith("file://") ? f.sourceUrl : ""
            Composer.prepareDraftFile(f.draftId, f.fileId, f.name)
        })
    }
    Connections {
        target: Composer
        function onDraftFilePrepared(draftId, fileId, path, error) {
            const k = JSON.stringify([draftId, fileId])
            const calls = root.pending[k] ?? []
            delete root.pending[k]
            // A forwarded file before the first draft save: the original's downloaded copy.
            const copy = root.downloaded[k]
            delete root.downloaded[k]
            if (error && copy) {
                error = ""
                path = decodeURIComponent(copy.slice("file://".length))
            }
            if (!calls.length) return
            if (!error && path) root.localCopies[k] = {path: path, url: desktop.localUrl(path)}
            for (const call of calls) {
                if (error || !path) call.reject(error || qsTr("Could not read this attachment."))
                else call.resolve(root.localCopies[k])
            }
        }
    }
    function showFiles(items, at, focusItem) {
        if (!items?.[at]) return
        attachments = items
        chipAt = focusItem
        selectFile(at)
        open()
    }
    function selectFile(at) {
        const request = ++revision
        inspection = null
        localSource = ""
        index = at
        origin = chipAt ? chipAt(at) : null
        const f = current
        localFile(f).then(local => {
            if (request !== revision) return
            localSource = local.url
            desktop.inspectLocal(local.url, f.name, mime(f))
        }, error => {
            if (request !== revision) return
            inspection = {damaged: true}
            warn(error)
        })
    }
    function openFile(f, ask = false) {
        if (!f || desktop.runsCode(f.name)) return
        localFile(f).then(local => launchRequested(local.url, ask), warn)
    }
    function copyFile(f) {
        localFile(f).then(local => {
            desktop.copyFile(local.url, desktop.kind(f.name, mime(f)) === "image")
            note(qsTr("Copied %1").arg(f.name))
        }, warn)
    }
    function saveFile(f) {
        localFile(f).then(local => saveAs(local.url, f.name, key(f)), warn)
    }
    function saveAs(url, name, k) {
        targetFile.source = url
        targetFile.name = name
        targetFile.fileKey = k
        targetFile.selectedFile = targetFile.currentFolder + "/" + encodeURIComponent(desktop.safeName(name))
        targetFile.open()
    }
    function saveAllTo(folder) {
        const copies = attachments.map(f => localFile(f).then(local => ({local_path: local.path, name: f.name})))
        Promise.all(copies).then(items => desktop.saveLocalFiles(JSON.stringify(items), folder), warn)
    }

    onNavigate: at => selectFile(at)
    onClosed: {
        const chip = chipAt ? chipAt(index) : null
        ++revision
        attachments = []
        localCopies = ({})
        chipAt = null
        origin = null
        localSource = ""
        inspection = null
        texts = ({})
        mails = ({})
        if (chip) chip.forceActiveFocus(Qt.TabFocusReason)
    }
    onOpenInAppRequested: openFile(current)
    onOpenWithRequested: openFile(current, true)
    onCopyRequested: copyFile(current)
    onSaveRequested: saveFile(current)
    onSaveAllRequested: targetFolder.open()
    onShowInFolderRequested: if (saved) desktop.showInFolder(savedFiles[key(current)])
    onDownloadRequested: if (current) selectFile(index)
    onNestedSaveRequested: (url, name) => saveAs(url, name, "")
    onTextNeeded: url => desktop.readText(url)
    onMailNeeded: url => desktop.readMail(url)
    onLinkActivated: url => {
        if (["https", "http", "mailto"].includes(String(url).split(":")[0].toLowerCase())) Qt.openUrlExternally(url)
    }

    AttachmentFiles {
        id: desktop
        onLocalInspected: (url, json) => {
            if (String(root.localSource) === String(url)) root.inspection = json ? JSON.parse(json) : {damaged: true}
        }
        onTextRead: (url, text, cut) => {
            if (root.visible) root.texts = Object.assign({}, root.texts, {[String(url)]: {text, cut}})
        }
        onMailRead: (url, json) => {
            if (root.visible) root.mails = Object.assign({}, root.mails, {[String(url)]: json ? JSON.parse(json) : null})
        }
        onSaved: (message, name, file) => {
            const k = targetFile.writes[String(file)]
            if (k) root.savedFiles = Object.assign({}, root.savedFiles, {[k]: file})
            delete targetFile.writes[String(file)]
            root.note(qsTr("Saved %1").arg(name), qsTr("Show in folder"), () => desktop.showInFolder(file))
        }
        onSavedAll: (message, count, missing, folder) => root.note(qsTr("Saved %1 files").arg(count), qsTr("Show in folder"), () => Qt.openUrlExternally(folder))
        onFailed: (message, part, reason, error) => root.warn(error)
        onLaunchFailed: (file, folder) => Qt.openUrlExternally(folder ? String(file).replace(/\/[^/]*$/, "") : file)
    }
    FileDialog {
        id: targetFile
        property url source
        property string name
        property string fileKey
        property var writes: ({})
        fileMode: FileDialog.SaveFile
        currentFolder: StandardPaths.writableLocation(StandardPaths.DownloadLocation)
        onAccepted: {
            writes[String(selectedFile)] = fileKey
            desktop.saveLocal(source, name, selectedFile)
        }
        onVisibleChanged: if (!visible) Qt.callLater(root.focusStage)
    }
    FolderDialog {
        id: targetFolder
        currentFolder: StandardPaths.writableLocation(StandardPaths.DownloadLocation)
        onAccepted: root.saveAllTo(selectedFolder)
        onVisibleChanged: if (!visible) Qt.callLater(root.focusStage)
    }
}
