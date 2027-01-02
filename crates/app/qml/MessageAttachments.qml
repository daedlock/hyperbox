import QtCore
import QtQuick
import QtQuick.Dialogs
import Hyperbox
import Hyperbox.Ui

// The attachments of a MessageStack: the file state, fetch, open, save and copy, the previewer,
// the file menu and the dialogs. MessageStack makes one and keeps its inputs.
QtObject {
    id: root

    // The stack: the popups' parent, and its reader helpers and signals.
    required property Item stack
    required property var messages
    required property bool offline

    // Open and save state per attachment ("<message>/<part>"): { phase, op, file, since }. A fetch
    // is "waiting" for delay-spinner, then "downloading", so a fast one never flickers.
    property var files: ({})
    // Per file ("<message>/<part>"): { source, thumbnail, info } once it is on this computer (the
    // attachment cache keeps it across runs), and the person's transfer: { phase: waiting
    // | downloading | saved | failed | rest, op: fetch | open | save, since, reason, retryAt,
    // savedFile, saving, received, total, byPreview }. A transfer is "waiting" for delay-spinner,
    // then "downloading", so a fast one never flickers.
    function fileKey(message, part) { return message + "/" + part }
    // The files of message `id`: a message of the thread, or the copy of your own on its way.
    function filesOf(id) { return stack.messageOf(id)?.attachments ?? [] }
    function fileState(message, part) { return files[fileKey(message, part)] ?? {} }
    function patchFile(message, part, change) {
        files = stack.copyWith(files, fileKey(message, part), Object.assign({}, fileState(message, part), change))
    }
    function inFlight(state) { return state.phase === "waiting" || state.phase === "downloading" }
    // Over 25 MB, a preview asks first (S7, C11).
    readonly property real previewLimit: 25 * 1024 * 1024
    function kindOf(file) { return attachmentFiles.kind(file.name, file.mime_type ?? "") }
    // The private copy, from the server when it is not here yet.
    function fetchFile(message, file, op) {
        // Only a message of the store has files to fetch: never your own one on its way.
        if (message < 0) return
        const state = fileState(message, file.part)
        if ((String(state.source ?? "") !== "" && state.info) || inFlight(state)) return
        if (offline) return
        patchFile(message, file.part, { phase: "waiting", op: op, since: Date.now(), reason: "", received: 0, total: 0 })
        attachmentFiles.fetch(message, file.part, file.name, file.mime_type ?? "")
    }
    // The files of each Message shown that are on this computer already, with their thumbnails
    // (after a restart, or downloaded in the background), once per Message.
    property var looked: ({})
    // Not `Qt.callLater`: it goes with a thread that closes in the same turn.
    readonly property Timer lookupTurn: Timer { interval: 0; onTriggered: root.lookupFiles() }
    function lookupFiles() {
        for (const m of messages) lookupMessage(m)
    }
    function lookupMessage(m) {
        if (m.id < 0 || !(m.attachments?.length > 0) || looked[m.id]) return
        looked[m.id] = true
        attachmentFiles.lookup(m.id, JSON.stringify(m.attachments.map(a => ({ part: a.part, name: a.name, mime_type: a.mime_type ?? "" }))))
    }
    // "1.2 MB of 4.0 MB" and 0 … 1, while the size is known.
    function progressOf(state) { return state.total > 0 ? Math.min(1, state.received / state.total) : -1 }
    function openFile(message, file, ask = false) {
        // A file that can run a program is never handed to the desktop.
        if (message < 0 || attachmentFiles.runsCode(file.name)) return
        const state = fileState(message, file.part)
        if (inFlight(state) && state.op !== "fetch") return
        patchFile(message, file.part, { phase: "waiting", op: "open", ask: ask, since: Date.now(), reason: "" })
        attachmentFiles.open(message, file.part, file.name)
    }
    function saveFile(message, file) {
        saveDialog.localSource = ""
        saveDialog.message = message
        saveDialog.part = file.part
        saveDialog.name = file.name
        saveDialog.selectedFile = saveDialog.currentFolder + "/" + encodeURIComponent(attachmentFiles.safeName(file.name))
        saveDialog.open()
    }
    function save(message, part, name, target) {
        if (message < 0) return
        const here = String(fileState(message, part).source ?? "") !== ""
        patchFile(message, part, here ? { saving: true, target: target }
            : { phase: "waiting", op: "save", since: Date.now(), reason: "", saving: true, target: target })
        attachmentFiles.save(message, part, name, target)
    }
    // Copy: the file on the clipboard (a file that is not here downloads first).
    function copyFile(message, file) {
        const state = fileState(message, file.part)
        if (String(state.source ?? "") !== "") {
            attachmentFiles.copyFile(state.source, (state.info?.kind ?? kindOf(file)) === "image")
            fileToast({ message: qsTr("Copied %1").arg(file.name) })
        } else if (!offline) {
            patchFile(message, file.part, { phase: "waiting", op: "copy", since: Date.now(), reason: "" })
            attachmentFiles.fetch(message, file.part, file.name, file.mime_type ?? "")
        }
    }
    function saveAll(message) {
        folderDialog.message = message
        folderDialog.open()
    }
    function saveAllTo(message, folder) {
        const list = filesOf(message).map(f => ({ part: f.part, name: f.name }))
        attachmentFiles.saveAll(message, JSON.stringify(list), folder)
    }
    function retry(message, file) {
        const state = fileState(message, file.part)
        if (state.op === "save" && state.target) save(message, file.part, file.name, state.target)
        else if (state.op === "open") openFile(message, file)
        else fetchFile(message, file, "fetch")
    }
    // The folder of a file URL, for "Show in folder".
    function folderOf(file) { return file.toString().replace(/\/[^/]*$/, "") }
    function showInFolder(message, part) {
        const file = fileState(message, part).savedFile
        if (file) root.stack.folderRequested(file)
    }
    // A toast in the previewer when it is open, else over the reader.
    function fileToast(options, action) {
        if (previewer.visible) previewer.showToast(options.message, options.action, options.tone, action)
        else root.stack.toast(options, action)
    }

    // What a tile shows for one file.
    function tileOf(message, file) {
        const state = fileState(message, file.part)
        const here = String(state.source ?? "") !== ""
        const kind = state.info?.kind ?? kindOf(file)
        const failed = state.phase === "failed" && state.reason !== "offline"
        const share = progressOf(state)
        return {
            name: file.name, size: Format.size(file.size), kind: kind,
            source: here && !state.info?.damaged ? state.source : "",
            thumbnail: !state.info?.damaged ? (state.thumbnail ?? "") : "",
            progress: share >= 0 ? Math.round(share * 100) : -1,
            phase: state.reason === "gone" ? "gone" : failed ? "failed"
                : state.phase === "downloading" && !here ? "downloading"
                : state.phase === "saved" ? "saved" : "rest",
            offline: root.offline && !here, runsCode: attachmentFiles.runsCode(file.name),
            menuOpen: fileMenu.visible && fileMenu.message === message && fileMenu.part === file.part
        }
    }

    // The previewer on file `index` of `message` (the eye, Space, or "Preview" in the menu).
    property real previewMessage: -1
    property int previewIndex: -1
    readonly property var previewFiles: previewMessage >= 0 ? filesOf(previewMessage) : []
    readonly property var previewFile: previewFiles[previewIndex] ?? null
    function previewTile(message, index) {
        return stack.cardOf(message)?.attachmentTile(index) ?? null
    }
    function preview(message, index) {
        previewMessage = message
        showPreviewFile(index)
        previewer.origin = previewTile(message, index)
        previewer.open()
    }
    function showPreviewFile(index) {
        previewIndex = index
        const file = previewFile
        if (!file) return
        if (file.size > previewLimit) return
        const before = inFlight(fileState(previewMessage, file.part))
        fetchFile(previewMessage, file, "fetch")
        // Closing the previewer cancels the downloads it started (S2).
        if (!before && inFlight(fileState(previewMessage, file.part))) patchFile(previewMessage, file.part, { byPreview: true })
    }
    // The previewer closed: its downloads that nothing else asked for stop.
    function cancelPreviewDownloads(message) {
        for (const f of filesOf(message)) {
            const state = fileState(message, f.part)
            if (state.byPreview && inFlight(state) && state.op === "fetch" && !state.saving) {
                attachmentFiles.cancel(message, f.part)
                patchFile(message, f.part, { phase: "rest", byPreview: false, received: 0, total: 0 })
            }
        }
    }
    // The previewer's state for the file shown (attachments.md S1–S12).
    function previewPhase(file, state) {
        const here = String(state.source ?? "") !== ""
        const info = state.info
        if (here && info) return previewer.localPhase(info)
        if (state.reason === "gone") return "gone"
        if (state.reason === "busy") return "busy"
        if (state.phase === "failed" && state.reason !== "offline") return "failed"
        if (root.offline || state.reason === "offline") return "offline"
        if (file.size > previewLimit && !inFlight(state)) return "tooLarge"
        return "loading"
    }
    // For MessageStack.
    readonly property alias previewer: previewer
    readonly property alias saveDialog: saveDialog
    readonly property alias fileMenu: fileMenu
    readonly property alias folderDialog: folderDialog

    property list<QtObject> parts: [
        // Saved badges go after duration-toast-life; waiting transfers become "downloading".
        Timer {
            interval: 50
            repeat: true
            running: Object.values(root.files).some(f => f.phase === "waiting" || f.phase === "saved")
            onTriggered: {
                const now = Date.now()
                const next = Object.assign({}, root.files)
                for (const key in next) {
                    const f = next[key]
                    if (f.phase === "waiting" && f.since <= now - Theme.timing.delaySpinner)
                        next[key] = Object.assign({}, f, { phase: "downloading" })
                    else if (f.phase === "saved" && f.since <= now - Theme.timing.durationToastLife)
                        next[key] = Object.assign({}, f, { phase: "rest" })
                }
                root.files = next
            }
        },
        AttachmentPreview {
            id: previewer
            readonly property var state: root.previewFile ? root.fileState(root.previewMessage, root.previewFile.part) : ({})
            files: root.previewFiles.map(f => ({ name: f.name, size: Format.size(f.size) }))
            index: Math.max(0, root.previewIndex)
            kind: state.info?.kind ?? (root.previewFile ? root.kindOf(root.previewFile) : "other")
            phase: root.previewFile ? root.previewPhase(root.previewFile, state) : "loading"
            source: String(state.source ?? "") !== "" && state.info ? state.source : ""
            progress: Math.max(0, root.progressOf(state))
            progressText: state.total > 0 ? qsTr("%1 of %2").arg(Format.size(state.received)).arg(Format.size(state.total)) : ""
            format: state.info?.format ?? (root.previewFile && root.previewFile.name.includes(".") ? root.previewFile.name.split(".").pop().toUpperCase() : "")
            animated: format === "GIF" || format === "WebP"
            runsCode: root.previewFile ? attachmentFiles.runsCode(root.previewFile.name) : false
            savePending: state.saving === true && root.inFlight(state)
            saved: !!state.savedFile
            retryAt: state.retryAt ? new Date(state.retryAt * 1000).toLocaleTimeString(Format.locale, Locale.ShortFormat) : ""
            onNavigate: i => {
                root.showPreviewFile(i)
                origin = root.previewTile(root.previewMessage, i)
            }
            onClosed: {
                // Focus goes back to the tile of the file now shown, scrolled into view at once.
                const tile = root.previewTile(root.previewMessage, root.previewIndex)
                root.cancelPreviewDownloads(root.previewMessage)
                root.previewMessage = -1
                root.previewIndex = -1
                if (tile) {
                    root.stack.revealItem(tile)
                    tile.forceActiveFocus(Qt.TabFocusReason)
                }
            }
            onSaveRequested: root.saveFile(root.previewMessage, root.previewFile)
            onSaveAllRequested: root.saveAll(root.previewMessage)
            onOpenInAppRequested: root.openFile(root.previewMessage, root.previewFile)
            onOpenWithRequested: root.openFile(root.previewMessage, root.previewFile, true)
            onCopyRequested: root.copyFile(root.previewMessage, root.previewFile)
            onShowInFolderRequested: root.showInFolder(root.previewMessage, root.previewFile.part)
            onDownloadRequested: {
                const file = root.previewFile
                root.patchFile(root.previewMessage, file.part, { phase: "rest", reason: "" })
                root.patchFile(root.previewMessage, file.part, { phase: "waiting", op: "fetch", since: Date.now() })
                attachmentFiles.fetch(root.previewMessage, file.part, file.name, file.mime_type ?? "")
            }
            onLinkActivated: link => root.stack.link(link)
            onTextNeeded: source => attachmentFiles.readText(source)
            onMailNeeded: source => attachmentFiles.readMail(source)
            onNestedSaveRequested: (source, name) => {
                saveDialog.localSource = source
                saveDialog.name = name
                saveDialog.selectedFile = saveDialog.currentFolder + "/" + encodeURIComponent(attachmentFiles.safeName(name))
                saveDialog.open()
            }
        },
        // S3: the file shown downloads by itself when the network comes back.
        Connections {
            target: root
            function onOfflineChanged() {
                if (root.offline || !previewer.visible || !root.previewFile) return
                const file = root.previewFile
                if (root.fileState(root.previewMessage, file.part).reason === "offline")
                    root.patchFile(root.previewMessage, file.part, { phase: "rest", reason: "" })
                if (file.size <= root.previewLimit) root.fetchFile(root.previewMessage, file, "fetch")
            }
        },
        // S5: a busy server takes the file again at the time it gave.
        Timer {
            readonly property var state: root.previewFile ? root.fileState(root.previewMessage, root.previewFile.part) : ({})
            running: previewer.visible && state.reason === "busy" && state.retryAt > 0
            interval: Math.max(1000, (state.retryAt ?? 0) * 1000 - Date.now())
            onTriggered: {
                const file = root.previewFile
                root.patchFile(root.previewMessage, file.part, { phase: "rest", reason: "" })
                root.fetchFile(root.previewMessage, file, "fetch")
            }
        },
        // The file menu: the tile's "…", a right click, the Menu key (attachments.md "Chips").
        Menu {
            id: fileMenu
            parent: root.stack
            objectName: "attachmentMenu"
            property real message: -1
            property string part
            readonly property var file: root.filesOf(message).find(f => f.part === part) ?? null
            readonly property int index: root.filesOf(message).findIndex(f => f.part === part)
            readonly property var tile: file ? root.tileOf(message, file) : ({})
            readonly property string unavailable: tile.offline ? qsTr("Connect to the internet to download this file.")
                : tile.phase === "gone" ? qsTr("This file is no longer on the server.") : ""
            readonly property bool textFile: tile.kind === "text" || tile.kind === "code"
            function show(message, index, anchor, x, y, keyboard) {
                fileMenu.message = message
                fileMenu.part = root.filesOf(message)[index].part
                if (keyboard) popupFromKeyboard(anchor)
                else popup(anchor, x, y)
            }
            MenuItem {
                visible: !fileMenu.tile.runsCode || fileMenu.textFile
                height: visible ? implicitHeight : 0
                text: qsTr("Preview")
                icon.name: "eye"
                kbd: "Space"
                enabled: fileMenu.unavailable === ""
                reason: fileMenu.unavailable
                onTriggered: root.preview(fileMenu.message, fileMenu.index)
            }
            MenuItem {
                visible: !fileMenu.tile.runsCode
                height: visible ? implicitHeight : 0
                text: qsTr("Open in app")
                icon.name: "external"
                kbd: Keymap.hint("attachment.openInApp")
                enabled: fileMenu.unavailable === ""
                reason: fileMenu.unavailable
                onTriggered: root.openFile(fileMenu.message, fileMenu.file)
            }
            MenuItem {
                visible: !fileMenu.tile.runsCode
                height: visible ? implicitHeight : 0
                text: qsTr("Open with…")
                icon.name: "external"
                enabled: fileMenu.unavailable === ""
                reason: fileMenu.unavailable
                onTriggered: root.openFile(fileMenu.message, fileMenu.file, true)
            }
            MenuSeparator {}
            MenuItem {
                text: qsTr("Save")
                icon.name: "download"
                kbd: Keymap.hint("attachment.save")
                enabled: fileMenu.unavailable === ""
                reason: fileMenu.unavailable
                onTriggered: root.saveFile(fileMenu.message, fileMenu.file)
            }
            MenuItem {
                text: qsTr("Copy")
                icon.name: "copy"
                kbd: Keymap.hint("attachment.copy")
                enabled: fileMenu.unavailable === ""
                reason: fileMenu.unavailable
                onTriggered: root.copyFile(fileMenu.message, fileMenu.file)
            }
            MenuItem {
                visible: root.filesOf(fileMenu.message).length > 1
                height: visible ? implicitHeight : 0
                text: qsTr("Save all")
                icon.name: "download"
                onTriggered: root.saveAll(fileMenu.message)
            }
            MenuItem {
                visible: !!root.fileState(fileMenu.message, fileMenu.part).savedFile
                height: visible ? implicitHeight : 0
                text: qsTr("Show in folder")
                icon.name: "folder"
                onTriggered: root.showInFolder(fileMenu.message, fileMenu.part)
            }
        },
        AttachmentFiles {
            id: attachmentFiles
            onProgress: (message, part, received, total) => {
                if (root.inFlight(root.fileState(message, part))) root.patchFile(message, part, { received: received, total: total })
            }
            onCached: (message, part, file, thumbnail) => root.patchFile(message, part, { source: file, thumbnail: thumbnail })
            onFetched: (message, part, file, info) => {
                const state = root.fileState(message, part)
                const copy = state.op === "copy" && root.inFlight(state)
                root.patchFile(message, part, { source: file, info: JSON.parse(info),
                    phase: (state.op === "fetch" || copy) && root.inFlight(state) ? "rest" : state.phase,
                    op: copy ? "fetch" : state.op })
                const f = root.filesOf(message).find(a => a.part === part)
                if (copy && f) root.copyFile(message, f)
            }
            onOpened: (message, part, file) => {
                const ask = root.fileState(message, part).ask === true
                // `file` is the copy on this computer: from now on the tile is not offline.
                root.patchFile(message, part, { phase: "rest", source: file })
                root.stack.launchRequested(file, ask)
                // The copy is here now: its thumbnail and preview need no new download.
                const f = root.filesOf(message).find(a => a.part === part)
                if (f) attachmentFiles.fetch(message, part, f.name, f.mime_type ?? "")
            }
            onSaved: (message, part, file) => {
                if (message < 0) {
                    root.fileToast({ message: qsTr("Saved %1").arg(part), action: qsTr("Show in folder") }, () => root.stack.folderRequested(file))
                    return
                }
                root.patchFile(message, part, { phase: "saved", since: Date.now(), savedFile: file, saving: false })
                const f = root.filesOf(message).find(a => a.part === part)
                if (!f) return
                if (String(root.fileState(message, part).source ?? "") === "") attachmentFiles.fetch(message, part, f.name, f.mime_type ?? "")
                root.fileToast({ message: qsTr("Saved %1").arg(f.name), action: qsTr("Show in folder") },
                    () => root.stack.folderRequested(file))
            }
            onSavedAll: (message, count, missing, folder) => {
                const text = missing > 0
                    ? qsTr("Saved %1 files. %2 files are not on this computer yet.").arg(count).arg(missing)
                    : qsTr("Saved %1 files").arg(count)
                root.fileToast({ message: text, action: qsTr("Show in folder") }, () => root.stack.openUrl(folder))
            }
            onTextRead: (file, text, cut) => previewer.texts = root.stack.copyWith(previewer.texts, previewer.urlKey(file), { text: text, cut: cut })
            onMailRead: (file, mail) => previewer.mails = root.stack.copyWith(previewer.mails, previewer.urlKey(file), mail !== "" ? JSON.parse(mail) : null)
            onFailed: (message, part, reason, error, retryAt) => {
                if (message < 0) {
                    root.fileToast({ message: error, tone: "error" })
                    return
                }
                // A save that could not write says why in a toast; a download that failed shows on
                // its tile and in the previewer.
                if (reason === "write") {
                    root.patchFile(message, part, { phase: "rest", saving: false })
                    root.fileToast({ message: error, tone: "error" })
                } else {
                    root.patchFile(message, part, { phase: "failed", reason: reason, retryAt: retryAt, saving: false })
                }
            }
        },
        FileDialog {
            id: saveDialog
            property real message
            property string part
            property string name
            // A file of an attached message: already here, saved by a copy.
            property url localSource
            fileMode: FileDialog.SaveFile
            currentFolder: StandardPaths.writableLocation(StandardPaths.DownloadLocation)
            onAccepted: {
                if (String(localSource) !== "") attachmentFiles.saveLocal(localSource, name, selectedFile)
                else root.save(message, part, name, selectedFile)
            }
            onVisibleChanged: if (!visible) Qt.callLater(previewer.focusStage)
        },
        FolderDialog {
            id: folderDialog
            property real message
            currentFolder: StandardPaths.writableLocation(StandardPaths.DownloadLocation)
            onAccepted: root.saveAllTo(message, selectedFolder)
            onVisibleChanged: if (!visible) Qt.callLater(previewer.focusStage)
        }
    ]
}
