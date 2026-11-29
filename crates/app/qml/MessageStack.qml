import QtCore
import QtQuick
import QtQml.Models
import QtQuick.Dialogs
import QtQuick.Layouts
import QtWebEngine
import Hyperbox
import Hyperbox.Ui

// The messages of the open thread as cards (HB-060): plain text in QML, HTML mail in a web view
// (docs/adr/0007) with its remote images (or, with `blockRemoteImages`, blocked until the user
// allows them), and attachments that open and save. Put it in a ReaderPane; it keeps the pane's 6 px gap between cards.
ColumnLayout {
    id: root

    // ThreadReader's messages (view::MessageView), oldest first.
    property var messages: []
    property real accountId: -1
    // Who answers for the thread's server, in "Gmail asked Hyperbox to wait." (the account name
    // for IMAP).
    property string provider: "Gmail"
    property bool gravatar: false
    property bool companyLogos: false
    property ThreadReader reader
    // The reader's scrolling page: web views exist only near its visible part.
    property Flickable flickable
    // The thread's account is offline: its files cannot download now.
    property bool offline: false
    // Cards and HTML show without motion (a compact window: the page push is the motion).
    property bool instantMotion: false
    // Remote images wait until the user allows them. Off by default (owner decision 2026-11-11);
    // Settings › Accounts sets it (HB-065).
    property bool blockRemoteImages: false
    // While blocked: domains and addresses (MessageView.images_from) whose remote images always
    // load; kept in the settings.
    property var imagesFrom: []

    // A short sentence for a toast.
    signal notice(string text)
    signal copied(string text)
    // Which messages show in full, by id (AppShell.openMessages); a click on a collapsed one asks.
    property var openMessages: ({})
    // Failed downloads belong to this visit. A metadata refresh may have completed some
    // messages in the same batch. Only the missing expanded ones can offer Retry.
    property var failedBodies: ({})
    property real priorityMessage: -1
    property real warmMessage: -1
    property var warmTried: ({})
    function requestExpandedBodies(allowWarm = false) {
        if (!reader) return
        const expanded = []
        const collapsed = []
        if (visible && !offline) {
            const shown = Array.from(liveCards).filter(card => card.inViewport).sort((a, b) => a.viewportTop() - b.viewportTop())
            for (const card of shown) {
                if (!card.message?.loading || failedBodies[card.messageId]) continue
                const id = card.messageId
                if (openMessages[id]) {
                    if (id === priorityMessage) expanded.unshift(id)
                    else expanded.push(id)
                } else if (!card.unfoldedRow) {
                    // A row shown from a fold downloads its body only when you open it, also on a
                    // later visit (R11).
                    collapsed.push(id)
                }
            }
        }
        const moving = flickable?.moving ?? false
        if (moving || expanded.length || !collapsed.includes(warmMessage)) warmMessage = -1
        if (!moving && !expanded.length && warmMessage < 0) {
            const next = collapsed.find(id => !warmTried[id])
            if (next !== undefined) {
                if (allowWarm) {
                    warmTried = copyWith(warmTried, next, true)
                    warmMessage = next
                } else if (!dwell.running) dwell.start()
            }
        }
        reader.requestBodies(reader.shown, JSON.stringify(expanded.slice(0, 4)), warmMessage)
    }
    Timer {
        id: dwell
        interval: 350
        onTriggered: root.requestExpandedBodies(true)
    }
    // A fast scroll can pass many cards. Wait for the viewport to settle before replacing
    // pending downloads, while explicit expansion and retry still start immediately.
    Timer {
        id: viewportSettle
        interval: 75
        onTriggered: root.requestExpandedBodies()
    }
    function viewportChanged() {
        dwell.stop()
        viewportSettle.restart()
    }
    onOpenMessagesChanged: {
        dwell.stop()
        Qt.callLater(requestExpandedBodies)
    }
    onVisibleChanged: Qt.callLater(requestExpandedBodies)
    Connections {
        target: root.flickable
        function onMovingChanged() { root.viewportChanged() }
    }
    onOfflineChanged: {
        if (!offline) {
            failedBodies = {}
            warmTried = {}
        }
        Qt.callLater(requestExpandedBodies)
    }
    function retryBody(id) {
        if (!reader || !byId[id]?.loading) return
        const next = Object.assign({}, failedBodies)
        delete next[id]
        failedBodies = next
        priorityMessage = id
        requestExpandedBodies()
    }
    Connections {
        target: root.reader
        function onPreloadFinished(thread, id) {
            if (root.reader.shown !== thread || root.warmMessage !== id) return
            root.warmMessage = -1
            Qt.callLater(root.requestExpandedBodies)
        }
        function onBodiesUnavailable(thread, json, kind, retryAt) {
            if (root.reader.shown !== thread) return
            const next = Object.assign({}, root.failedBodies)
            const waits = Object.assign({}, root.bodyWaits)
            for (const id of JSON.parse(json)) {
                if (!root.byId[id]?.loading) continue
                next[id] = kind
                if (kind === "busy") waits[id] = retryAt
            }
            root.failedBodies = next
            root.bodyWaits = waits
        }
    }
    // Busy bodies (the server asked to wait): when each downloads by itself (Unix ms).
    property var bodyWaits: ({})
    // Downloads again the failed bodies that `retry` says, if the thread is still open.
    function retryWhere(retry) {
        const next = {}
        for (const id in failedBodies)
            if (!retry(id, failedBodies[id])) next[id] = failedBodies[id]
        if (Object.keys(next).length === Object.keys(failedBodies).length) return
        failedBodies = next
        Qt.callLater(requestExpandedBodies)
    }
    // The network came back (old-mail.md R3): an offline body downloads by itself. The account
    // states change when its sync can reach the server again.
    Connections {
        target: MailService
        function onAccountStatesJsonChanged() {
            if (!root.offline) root.retryWhere((id, kind) => kind === "offline")
        }
    }
    Timer {
        id: busyWait
        readonly property var times: Object.keys(root.failedBodies)
            .filter(id => root.failedBodies[id] === "busy").map(id => root.bodyWaits[id] ?? 0)
        running: times.length > 0
        interval: Math.max(0, Math.min(...times) - Date.now())
        onTriggered: root.retryWhere((id, kind) => kind === "busy" && (root.bodyWaits[id] ?? 0) <= Date.now() + 50)
    }
    signal expandClicked(real id)
    signal collapseClicked(real id)

    // The reply box (HB-108): it joins the card of the message it answers (`replyMessage`). After
    // Esc, `replyLine` ({ message, to, text, mode }) shows as a 40 px draft line in that card.
    // The items live here, outside the cards, so a card that goes never takes them with it.
    readonly property InlineReply replyEditor: InlineReply {
        joined: true
        Layout.fillWidth: true
        // Not built yet: files and send later. Pop out moves the reply to the sheet.
        canAttach: false
        canSendLater: false
        canForward: true
        quoteMissing: root.offline && root.byId[root.replyMessage]?.loading === true
        forwardOffline: root.forwardBlocked(root.replyMessage) !== ""
    }
    // Forward needs the body and its files (old-mail.md Part 2): offline without the body, it
    // waits for the network. The reason, or "" when Forward works.
    function forwardBlocked(id) {
        return offline && byId[id]?.loading === true ? qsTr("Connect to the internet to forward this message.") : ""
    }
    readonly property ReplyDraftLine draftLine: ReplyDraftLine {
        joined: true
        Layout.fillWidth: true
        to: root.replyLine?.to ?? []
        mode: root.replyLine?.mode ?? "reply"
        text: root.replyLine?.text ?? ""
        onClicked: root.replyLineOpened()
        onDiscardClicked: root.replyLineDiscarded()
    }
    property real replyMessage: -1
    property var replyLine: null
    signal replyLineOpened()
    signal replyLineDiscarded()
    // Esc in the box with its card open: the card closes the box first.
    signal replyCloseRequested()
    readonly property bool replyFocus: replyEditor.showFocus
    // The message that R, Shift R and F answer: the one with keyboard focus, else the newest.
    function keyTarget() {
        for (let item = root.Window.activeFocusItem; item; item = item.parent)
            if (item.messageStackCard === true) return item.messageId
        return messages.length ? messages[messages.length - 1].id : -1
    }
    function cardOf(id) {
        for (const card of liveCards)
            if (card.messageId === id) return card
        return null
    }
    function focusReplyButton(id) { cardOf(id)?.focusReplyButton() }
    // The answered message's text (StyledText), for the folded quote.
    function quoteOf(id) {
        const m = byId[id]
        return m ? m.body.filter(b => b.kind !== "fold").map(b => b.text).join("<br><br>") : ""
    }
    function forwardedOf(id) {
        const m = byId[id]
        return m ? [m.from, Format.mailTime(m.date)].filter(Boolean).join(" · ") : ""
    }
    // The box opened: the reader scrolls in the same motion, only as far as needed to show the
    // whole box, with at least 64 px of the message above it; a box taller than the reader puts
    // its top 64 px under the reader top. A box already in view does not scroll.
    signal replyRevealed()
    // Reply on a collapsed message expands it; the box opens in the same motion.
    onReplyMessageChanged: {
        if (replyMessage < 0) return
        if (openMessages[replyMessage] !== true) expandClicked(replyMessage)
    }
    function revealReply() {
        const card = cardOf(replyMessage)
        const f = flickable
        if (!card || !f) return
        const top = card.mapToItem(f.contentItem, 0, 0).y
        const bottom = top + card.finalHeight
        const boxTop = bottom - card.replyTarget
        const viewTop = f.contentY
        if (boxTop >= viewTop && bottom <= viewTop + f.height) return
        const target = Math.max(f.originY, Math.min(bottom - f.height, boxTop - 64))
        replyRevealed()
        revealMotion.stop()
        if (instantMotion || Theme.motionScale === 0) {
            f.contentY = target
        } else {
            revealMotion.to = target
            revealMotion.start()
        }
    }
    NumberAnimation {
        id: revealMotion
        target: root.flickable
        property: "contentY"
        duration: Theme.duration.slow * Theme.motionScale
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.standard
    }
    signal messageMenuRequested(var message, Item anchor, real x, real y, bool keyboard)
    signal composeRequested(string kind, real message)
    signal senderSearchRequested(string address)
    signal senderComposeRequested(string address)
    property bool menusOpen: false
    readonly property bool senderOpen: senderPopup.visible
    property ReaderState history
    property var localDetails: ({})
    readonly property var expandedDetails: history ? (history.current?.details ?? {}) : localDetails
    function setDetails(id, visible) {
        if (history) history.setChoice("details", id, visible)
        else localDetails = copyWith(localDetails, id, visible)
    }
    function detailsVisible(id) { return expandedDetails[id] === true }
    function toggleDetails(id) {
        if (!byId[id]) return
        if (!openMessages[id]) expandClicked(id)
        setDetails(id, !detailsVisible(id))
    }
    // The focused card wins. Otherwise the newest open message is the reader's keyboard target.
    function contextId() {
        for (let item = root.Window.activeFocusItem; item; item = item.parent)
            if (item.messageStackCard === true) return item.messageId
        for (let i = messages.length - 1; i >= 0; --i)
            if (openMessages[messages[i].id]) return messages[i].id
        return -1
    }
    Shortcut {
        sequence: "I"
        enabled: root.visible && !root.menusOpen && !senderPopup.visible && root.messages.length > 0
                 && root.Window.activeFocusItem?.cursorPosition === undefined
        onActivated: root.toggleDetails(root.contextId())
    }
    function copyText(text) {
        if (!text) return
        clipboard.text = text
        clipboard.selectAll()
        clipboard.copy()
        clipboard.clear()
    }
    function copyMessageId(id) {
        const header = byId[id]?.message_id
        if (!header) return
        copyText("<" + header + ">")
        copied(qsTr("Message ID copied."))
    }
    TextEdit {
        id: clipboard
        visible: false
        textFormat: TextEdit.PlainText
    }
    SenderPopover {
        id: senderPopup
        onCopyAddress: { root.copyText(address); root.copied(qsTr("Address copied.")) }
        onCompose: root.senderComposeRequested(address)
        onSearch: root.senderSearchRequested(address)
    }
    // A link or an opened file, for the desktop (Qt.openUrlExternally).
    signal openUrl(url link)
    // "Open in calendar" on an invitation card.
    signal calendarRequested()
    // A toast over the reader ({ message, action, tone }); `action` runs on its action.
    signal toast(var options, var action)
    // A file that is here, for the desktop (the portal): its default app, or with `ask` the
    // app chooser ("Open with"). A saved file, shown selected in the file manager.
    signal launchRequested(url file, bool ask)
    signal folderRequested(url file)

    // Per thread: messages whose images load this time ("Show images").
    property var loadOnce: ({})
    // Open and save state per attachment ("<message>/<part>"): { phase, op, file, since }. A fetch
    // is "waiting" for delay-spinner, then "downloading", so a fast one never flickers.
    property var files: ({})
    // A responsive HTML page has a different height at each width. Keep only recent
    // measurements. Mutating the map does not refresh every card in the reader.
    readonly property var heights: new Map()
    function rememberHeight(key, height) {
        heights.delete(key)
        heights.set(key, height)
        if (heights.size > 128) heights.delete(heights.keys().next().value)
    }

    spacing: 6 // .hb-reader__scroll gap

    Settings {
        category: "privacy"
        property alias imagesFrom: root.imagesFrom
    }

    // One profile for every mail view. No storage name: off the record, so no cookies, cache or
    // storage reach the disk. Made with the first HTML card: Qt WebEngine starts only then
    // (docs/adr/0007).
    property var mailProfile: null
    Component {
        id: profileFactory
        WebEngineProfilePrototype {
            httpCacheType: WebEngineProfile.MemoryHttpCache
            persistentCookiesPolicy: WebEngineProfile.NoPersistentCookies
        }
    }

    ListModel { id: cards }
    // Every card of the stack, also the rows shown from a fold.
    readonly property var liveCards: new Set()
    property var byId: ({})
    // Addresses that send for several people in this thread (notifications@github.com): their
    // photo is the relay's, the same for everyone, so these people show their own initial.
    property var relays: new Set()
    function photoEmail(message) {
        const email = message?.sender?.email ?? ""
        return relays.has(email) ? "" : email
    }
    readonly property real firstId: messages.length > 0 ? messages[0].id : -1

    onMessagesChanged: {
        if (!mailProfile && messages.some(m => m.html)) mailProfile = profileFactory.createObject(root)
        const map = {}
        const names = new Map()
        for (const m of messages) {
            map[m.id] = m
            const email = m.sender?.email ?? ""
            if (!names.has(email)) names.set(email, new Set())
            names.get(email).add(m.from)
        }
        relays = new Set([...names].filter(([email, from]) => email && from.size > 1).map(([email]) => email))
        byId = map
        Qt.callLater(lookupFiles)
        const retained = Object.keys(failedBodies).filter(id => map[id]?.loading)
        if (retained.length !== Object.keys(failedBodies).length) {
            const next = {}
            for (const id of retained) next[id] = failedBodies[id]
            failedBodies = next
        }
        Qt.callLater(requestExpandedBodies)
        rebuild()
    }
    // HB-147 (reading.md R11): a long thread folds its read middle into ThreadFold rows. The plan
    // is ReaderState's for this visit (FoldRule); without a ReaderState every message shows.
    readonly property var plan: history ? history.plan : null
    readonly property var planUnread: new Set(plan?.unread ?? [])
    readonly property var planRows: new Set(plan?.rows ?? [])
    onPlanChanged: rebuild()
    // The stack, in thread order: { kind: "message" | "fold", key, messageId, foldIds }. Null while
    // the plan and the messages do not match yet (one changes before the other).
    function stackItems() {
        if (!messages.length) return []
        const message = id => ({ kind: "message", key: "m" + id, messageId: id, foldIds: "" })
        if (!history) return messages.map(m => message(m.id))
        if (!plan) return null
        const planned = new Set()
        const items = plan.items.map(item => {
            if (item.kind !== "fold") {
                planned.add(item.id)
                return message(item.id)
            }
            item.ids.forEach(id => planned.add(id))
            return { kind: "fold", key: "f" + item.ids[0] + "-" + item.ids.length + "-" + item.ids[item.ids.length - 1],
                     messageId: -1, foldIds: JSON.stringify(item.ids) }
        })
        if (planned.size !== messages.length || messages.some(m => !planned.has(m.id))) return null
        return items
    }
    property var items: []
    // The stack is items[firstCard…]: a new thread makes its newest cards in the first frame and
    // the older ones above them over the next frames (the pane follows the newest card, so
    // nothing on the screen moves). Made all at once, 29 cards took 70 ms on real mail. One
    // collapsed card takes about 1.8 ms (release, real mail): 6 per frame gave 12 frames over
    // 16.7 ms on a thread of 100 unread messages, 1 per frame doubled the time to make them all,
    // 3 per frame gave 20% more time in long frames on J/K. A reload (read, starred) keeps the
    // cards and only updates their data, so open web views keep their page.
    function rebuild() {
        const next = stackItems()
        if (next === null) return
        items = next
        const index = new Map(items.map((item, i) => [item.key, i]))
        const keys = Array.from({ length: cards.count }, (_, i) => cards.get(i).key)
        if (!keys.some(key => index.has(key))) {
            cards.clear()
            firstCard = Math.max(0, items.length - firstFrameCards)
        } else {
            // The same thread changed (a message came, went, or joined a fold): only the cards
            // that changed go or come, so open web views keep their page and the pane keeps its
            // place (it holds a card).
            for (let i = keys.length - 1; i >= 0; i--) if (!index.has(keys[i])) cards.remove(i)
            firstCard = index.get(cards.get(0).key)
        }
        for (let i = firstCard; i < items.length; i++)
            if (i - firstCard >= cards.count || cards.get(i - firstCard).key !== items[i].key) cards.insert(i - firstCard, items[i])
        newestCard = cardItems.itemAt(cards.count - 1)
        olderCards.running = firstCard > 0
    }
    property int firstCard: 0
    readonly property int firstFrameCards: 12
    FrameAnimation {
        id: olderCards
        onTriggered: {
            const from = Math.max(0, root.firstCard - 2)
            for (let i = root.firstCard - 1; i >= from; i--) cards.insert(0, root.items[i])
            root.firstCard = from
            running = from > 0
        }
    }
    // A new thread: "Show images" was for the last one.
    onFirstIdChanged: {
        priorityMessage = -1
        warmMessage = -1
        warmTried = {}
        failedBodies = {}
        loadOnce = {}
        localDetails = {}
        senderPopup.close()
    }

    // The card's look for HTML mail that is only text (html::document): theme colors, the body
    // font and the quote label, as CSS custom properties. A theme change reloads the pages.
    readonly property string look: {
        const rgb = c => `rgb(${Math.round(c.r * 255)} ${Math.round(c.g * 255)} ${Math.round(c.b * 255)} / ${c.a})`
        const quoted = text => `"${text.replace(/["\\]/g, "\\$&")}"`
        const body = Theme.text.body
        return [
            `--hb-surface:${rgb(Theme.surfaceCard)}`, `--hb-fg:${rgb(Theme.fg)}`, `--hb-muted:${rgb(Theme.fgMuted)}`, `--hb-subtle:${rgb(Theme.fgSubtle)}`,
            `--hb-link:${rgb(Theme.accent)}`, `--hb-quote:${rgb(Theme.controlOff)}`, `--hb-hover:${rgb(Theme.surfaceCardHover)}`, `--hb-pressed:${rgb(Theme.surfaceCardPressed)}`,
            `--hb-font:${quoted(body.font.family)}, sans-serif`, `--hb-size:${body.font.pixelSize}px`,
            `--hb-line:${body.lineHeight}px`, `--hb-scheme:${Theme.current.endsWith("dark") ? "dark" : "light"}`,
            `--hb-show:${quoted(qsTr("… Show quoted text"))}`
        ].join(";")
    }

    property bool matchHtmlMail: true
    property real activeThreadId: -1
    property var mailColorOverrides: ({})
    onActiveThreadIdChanged: mailColorOverrides = ({})
    onMatchHtmlMailChanged: mailColorOverrides = ({})
    function themedFor(messageId) {
        return mailColorOverrides[messageId] ?? matchHtmlMail
    }
    function toggleMailColors(messageId) {
        mailColorOverrides = copyWith(mailColorOverrides, messageId, !themedFor(messageId))
    }

    function copyWith(object, key, value) {
        const copy = Object.assign({}, object)
        copy[key] = value
        return copy
    }
    function link(url) {
        const scheme = url.toString().split(":")[0].toLowerCase()
        if (["http", "https", "mailto"].includes(scheme)) root.openUrl(url)
    }
    function allowImagesFrom(who) {
        if (who !== "" && !root.imagesFrom.includes(who)) root.imagesFrom = root.imagesFrom.concat([who])
    }

    // --- Attachments (HB-142) ---
    // Per file ("<message>/<part>"): { source, thumbnail, info } once it is on this computer (the
    // attachment cache keeps it across runs, HB-144), and the person's transfer: { phase: waiting
    // | downloading | saved | failed | rest, op: fetch | open | save, since, reason, retryAt,
    // savedFile, saving, received, total, byPreview }. A transfer is "waiting" for delay-spinner,
    // then "downloading", so a fast one never flickers.
    function fileKey(message, part) { return message + "/" + part }
    function fileState(message, part) { return files[fileKey(message, part)] ?? {} }
    function patchFile(message, part, change) {
        files = copyWith(files, fileKey(message, part), Object.assign({}, fileState(message, part), change))
    }
    function inFlight(state) { return state.phase === "waiting" || state.phase === "downloading" }
    // Over 25 MB, a preview asks first (S7, C11).
    readonly property real previewLimit: 25 * 1024 * 1024
    function kindOf(file) { return attachmentFiles.kind(file.name, file.mime_type ?? "") }
    // The private copy, from the server when it is not here yet.
    function fetchFile(message, file, op) {
        const state = fileState(message, file.part)
        if ((String(state.source ?? "") !== "" && state.info) || inFlight(state)) return
        if (offline) return
        patchFile(message, file.part, { phase: "waiting", op: op, since: Date.now(), reason: "", received: 0, total: 0 })
        attachmentFiles.fetch(message, file.part, file.name, file.mime_type ?? "")
    }
    // The files of each Message shown that are on this computer already, with their thumbnails
    // (after a restart, or downloaded in the background), once per Message.
    property var looked: ({})
    function lookupFiles() {
        for (const m of messages) {
            if (!(m.attachments?.length > 0) || looked[m.id]) continue
            looked[m.id] = true
            attachmentFiles.lookup(m.id, JSON.stringify(m.attachments.map(a => ({ part: a.part, name: a.name, mime_type: a.mime_type ?? "" }))))
        }
    }
    // "1.2 MB of 4.0 MB" and 0 … 1, while the size is known.
    function progressOf(state) { return state.total > 0 ? Math.min(1, state.received / state.total) : -1 }
    function openFile(message, file, ask = false) {
        // A file that can run a program is never handed to the desktop.
        if (attachmentFiles.runsCode(file.name)) return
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
        const list = (byId[message]?.attachments ?? []).map(f => ({ part: f.part, name: f.name }))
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
        if (file) root.folderRequested(file)
    }
    // A toast in the previewer when it is open, else over the reader.
    function fileToast(options, action) {
        if (previewer.visible) previewer.showToast(options.message, options.action, options.tone, action)
        else root.toast(options, action)
    }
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
    readonly property var previewFiles: previewMessage >= 0 ? (byId[previewMessage]?.attachments ?? []) : []
    readonly property var previewFile: previewFiles[previewIndex] ?? null
    function previewTile(message, index) {
        return cardOf(message)?.attachmentTile(index) ?? null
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
        for (const f of byId[message]?.attachments ?? []) {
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
                root.revealItem(tile)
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
        onLinkActivated: link => root.link(link)
        onTextNeeded: source => attachmentFiles.readText(source)
        onMailNeeded: source => attachmentFiles.readMail(source)
        onNestedSaveRequested: (source, name) => {
            saveDialog.localSource = source
            saveDialog.name = name
            saveDialog.selectedFile = saveDialog.currentFolder + "/" + encodeURIComponent(attachmentFiles.safeName(name))
            saveDialog.open()
        }
    }
    readonly property alias previewer: previewer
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
    }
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
    }
    // Brings an item of the reader into view at once (no animation): the tile focus returns to.
    function revealItem(item) {
        const f = root.flickable
        if (!f || !item) return
        const top = item.mapToItem(f.contentItem, 0, 0).y
        if (top < f.contentY) f.contentY = top - 12
        else if (top + item.height > f.contentY + f.height) f.contentY = top + item.height - f.height + 12
    }

    // The file menu: the tile's "…", a right click, the Menu key (attachments.md "Chips").
    Menu {
        id: fileMenu
        objectName: "attachmentMenu"
        property real message: -1
        property string part
        readonly property var file: (root.byId[message]?.attachments ?? []).find(f => f.part === part) ?? null
        readonly property int index: (root.byId[message]?.attachments ?? []).findIndex(f => f.part === part)
        readonly property var tile: file ? root.tileOf(message, file) : ({})
        readonly property string unavailable: tile.offline ? qsTr("Connect to the internet to download this file.")
            : tile.phase === "gone" ? qsTr("This file is no longer on the server.") : ""
        readonly property bool textFile: tile.kind === "text" || tile.kind === "code"
        function show(message, index, anchor, x, y, keyboard) {
            fileMenu.message = message
            fileMenu.part = root.byId[message].attachments[index].part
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
            kbd: "Ctrl O"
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
            kbd: "Ctrl S"
            enabled: fileMenu.unavailable === ""
            reason: fileMenu.unavailable
            onTriggered: root.saveFile(fileMenu.message, fileMenu.file)
        }
        MenuItem {
            text: qsTr("Copy")
            icon.name: "copy"
            kbd: "Ctrl C"
            enabled: fileMenu.unavailable === ""
            reason: fileMenu.unavailable
            onTriggered: root.copyFile(fileMenu.message, fileMenu.file)
        }
        MenuItem {
            visible: (root.byId[fileMenu.message]?.attachments.length ?? 0) > 1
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
    }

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
            const f = (root.byId[message]?.attachments ?? []).find(a => a.part === part)
            if (copy && f) root.copyFile(message, f)
        }
        onOpened: (message, part, file) => {
            const ask = root.fileState(message, part).ask === true
            // `file` is the copy on this computer: from now on the tile is not offline.
            root.patchFile(message, part, { phase: "rest", source: file })
            root.launchRequested(file, ask)
            // The copy is here now: its thumbnail and preview need no new download.
            const f = (root.byId[message]?.attachments ?? []).find(a => a.part === part)
            if (f) attachmentFiles.fetch(message, part, f.name, f.mime_type ?? "")
        }
        onSaved: (message, part, file) => {
            if (message < 0) {
                root.fileToast({ message: qsTr("Saved %1").arg(part), action: qsTr("Show in folder") }, () => root.folderRequested(file))
                return
            }
            root.patchFile(message, part, { phase: "saved", since: Date.now(), savedFile: file, saving: false })
            const f = (root.byId[message]?.attachments ?? []).find(a => a.part === part)
            if (!f) return
            if (String(root.fileState(message, part).source ?? "") === "") attachmentFiles.fetch(message, part, f.name, f.mime_type ?? "")
            root.fileToast({ message: qsTr("Saved %1").arg(f.name), action: qsTr("Show in folder") },
                () => root.folderRequested(file))
        }
        onSavedAll: (message, count, missing, folder) => {
            const text = missing > 0
                ? qsTr("Saved %1 files. %2 files are not on this computer yet.").arg(count).arg(missing)
                : qsTr("Saved %1 files").arg(count)
            root.fileToast({ message: text, action: qsTr("Show in folder") }, () => root.openUrl(folder))
        }
        onTextRead: (file, text, cut) => previewer.texts = root.copyWith(previewer.texts, String(file), { text: text, cut: cut })
        onMailRead: (file, mail) => previewer.mails = root.copyWith(previewer.mails, String(file), mail !== "" ? JSON.parse(mail) : null)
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
    }

    // The save dialog and the folder dialog of Save all, for tests.
    readonly property alias saveDialog: saveDialog
    readonly property alias fileMenu: fileMenu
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
    }
    readonly property alias folderDialog: folderDialog
    FolderDialog {
        id: folderDialog
        property real message
        currentFolder: StandardPaths.writableLocation(StandardPaths.DownloadLocation)
        onAccepted: root.saveAllTo(message, selectedFolder)
        onVisibleChanged: if (!visible) Qt.callLater(previewer.focusStage)
    }

    // The card of the newest message, which an opened thread shows (ReaderPane.anchor).
    property Item newestCard: null
    // The card, fold or row (in a fold's block) at `y` of the flickable's content, or the first
    // one below it.
    function itemAt(y) {
        if (!flickable || cardItems.count === 0) return null
        const top = y - root.mapToItem(flickable.contentItem, 0, 0).y
        let low = 0
        let high = cardItems.count - 1
        while (low < high) {
            const mid = (low + high) >> 1
            const item = cardItems.itemAt(mid)
            if (item.y + item.height > top) high = mid
            else low = mid + 1
        }
        const item = cardItems.itemAt(low)
        return item.rowAt ? item.rowAt(top - item.y) : item
    }
    Repeater {
        id: cardItems
        model: cards
        onItemAdded: (index, item) => { if (index === cards.count - 1) root.newestCard = item }
        onItemRemoved: (index, item) => { if (item === root.newestCard) root.newestCard = null }
        delegate: DelegateChooser {
            role: "kind"
            DelegateChoice { roleValue: "message"; delegate: cardComponent }
            DelegateChoice { roleValue: "fold"; delegate: foldGroup }
        }
    }

    // One message: a card in the stack, or a row shown from a fold.
    Component {
        id: cardComponent
        MessageCard {
            id: card
            instantMotion: root.instantMotion

            required property real messageId
            required property int index
            readonly property bool messageStackCard: true
            // The rows of a fold's block, when this card is one of them.
            readonly property Item rows: parent?.foldRows === true ? parent : null
            // A row shown from a fold, on this visit or an earlier one (R11): its body waits until
            // you open it.
            readonly property bool unfoldedRow: rows !== null || root.planRows.has(messageId)
            Component.onCompleted: {
                root.liveCards.add(card)
                kept = near
            }
            Component.onDestruction: root.liveCards.delete(card)
            readonly property var message: root.byId[messageId] ?? null
            readonly property bool images: message !== null && (!root.blockRemoteImages
                || root.loadOnce[messageId] === true || root.imagesFrom.includes(message.images_from))
            function viewportTop() {
                const f = root.flickable
                return f ? card.mapToItem(f.contentItem, 0, 0).y - f.contentY : 0
            }
            // A card of the stack follows the scroll itself. A row asks its block, which works out
            // the rows that show once for all of them (Show all can make hundreds).
            readonly property real stackTop: {
                if (!root.flickable || rows) return 0
                card.y; root.y // mapToItem does not track layout changes
                return viewportTop()
            }
            readonly property bool inViewport: !root.flickable || (rows ? index >= rows.shownFrom && index < rows.shownTo
                : stackTop < root.flickable.height && stackTop + height > 0)
            readonly property bool near: !root.flickable || (rows ? index >= rows.nearFrom && index < rows.nearTo
                : stackTop < 2 * root.flickable.height && stackTop + height > -root.flickable.height)
            onInViewportChanged: root.viewportChanged()
            // `near` can read false for one layout pass while the reader keeps its place (cards
            // above get their new y before ReaderPane.keep() moves the page): the web view and
            // the photo go only when the card stays far.
            property bool kept: false
            onNearChanged: if (near) kept = true; else Qt.callLater(card.dropFar)
            function dropFar() { if (!near) kept = false }
            // The first row of the step that empties a fold shows its words only after the fold's
            // went out.
            contentItem.opacity: rows && index === 0 ? rows.firstFade : 1

            Layout.fillWidth: true
            visible: message !== null
            collapsed: root.openMessages[messageId] !== true
            unread: root.planUnread.has(messageId)
            from: message ? message.from : ""
            photoSource: senderPhoto.source
            SenderPhoto {
                id: senderPhoto
                accountId: root.accountId
                email: card.kept ? root.photoEmail(card.message) : ""
                gravatar: root.gravatar
                companyLogos: root.companyLogos
            }
            email: message ? message.to_line : ""
            time: message ? Format.displayTime(message.date) : ""
            exactTime: message ? Format.exactTime(message.date) : ""
            starred: message?.starred ?? false
            snippet: message ? message.snippet : ""
            attachments: message ? message.attachments.map(a => root.tileOf(messageId, a)) : []
            narrowFiles: root.Window.width < Theme.widthMedium
            readonly property bool imagesBlocked: !!(message && message.html && message.remote_content && !images)
            // The invitation card (HB-266) over the body, and the blocked images banner.
            notice: message && !message.loading ? notices : imagesBlocked ? imagesNotice : null
            // A body not here yet (HB-082, old-mail.md R2–R6): the snippet and a line about it.
            readonly property string bodyFailure: message?.loading
                ? (root.offline ? "offline" : root.failedBodies[messageId] ?? "") : ""
            bodyState: !message?.loading ? "" : bodyFailure || "downloading"
            bodyProvider: root.provider
            bodyRetryAt: root.bodyWaits[messageId] ?? 0
            onBodyRetryClicked: root.retryBody(messageId)
            // Every body, plain text too, is a page in the card's padding (docs/adr/0015); a wide
            // page is scaled to fit (HtmlBody).
            bodyComponent: !message || message.loading ? null : message.html ? htmlBody : message.body.length === 0 ? noText : null

            details: message && root.detailsVisible(messageId) ? detailPanel : null
            onDetailsClicked: root.toggleDetails(messageId)
            onSenderClicked: anchor => senderPopup.show(anchor, message)
            onMoreClicked: anchor => root.messageMenuRequested(message, anchor, 0, anchor.height, anchor.visualFocus)
            onContextRequested: (anchor, x, y, keyboard) => root.messageMenuRequested(message, anchor, x, y, keyboard)
            canReplyAll: message?.can_reply_all === true
            onReplyClicked: root.composeRequested("reply", messageId)
            onReplyAllClicked: root.composeRequested("replyAll", messageId)
            replying: messageId === root.replyMessage
            replyFocus: replying && root.replyFocus
            reply: collapsed ? null : replying ? root.replyEditor
                : root.replyLine?.message === messageId ? root.draftLine : null
            onReplyChanged: if (reply === root.replyEditor) Qt.callLater(root.revealReply)
            onExpandClicked: {
                root.priorityMessage = messageId
                root.expandClicked(messageId)
            }
            onCollapseClicked: {
                if (replying) root.replyCloseRequested()
                if (root.detailsVisible(messageId))
                    root.setDetails(messageId, false)
                root.collapseClicked(messageId)
            }
            onLinkActivated: link => root.link(link)
            onAttachmentPreviewClicked: i => root.preview(messageId, i)
            onAttachmentDownloadClicked: i => root.saveFile(messageId, message.attachments[i])
            onAttachmentRetryClicked: i => root.retry(messageId, message.attachments[i])
            onAttachmentShowClicked: i => root.showInFolder(messageId, message.attachments[i].part)
            onAttachmentOpenInAppRequested: i => root.openFile(messageId, message.attachments[i])
            onAttachmentMenuRequested: (i, anchor, x, y, keyboard) => fileMenu.show(messageId, i, anchor, x, y, keyboard)
            onSaveAllClicked: root.saveAll(messageId)
            onAttachmentCopyRequested: i => root.copyFile(messageId, message.attachments[i])
            onAttachmentDragStarted: i => root.fetchFile(messageId, message.attachments[i], "fetch")

            Component {
                id: detailPanel
                MessageDetails {
                    id: info
                    readonly property var msg: card.message
                    property var expanded: ({})
                    canViewOriginal: false
                    canCopyId: !!msg?.message_id
                    function people(label, addresses) {
                        const shown = expanded[label] ? addresses.length : Math.min(addresses.length, 3)
                        return { label, value: addresses.slice(0, shown), more: addresses.length - shown,
                                 copy: true, full: addresses.map(a => a.email).join(", ") }
                    }
                    rows: {
                        if (!msg) return []
                        const output = []
                        if (msg.sender) output.push(people(qsTr("From"), [msg.sender]))
                        if (msg.to?.length) output.push(people(qsTr("To"), msg.to))
                        if (msg.cc?.length) output.push(people(qsTr("Cc"), msg.cc))
                        if (msg.bcc?.length) output.push(people(qsTr("Bcc"), msg.bcc))
                        if (msg.date) {
                            const date = new Date(msg.date * 1000)
                            output.push({ label: qsTr("Date"), value: qsTr("%1 at %2").arg(date.toLocaleDateString(Format.locale, Locale.LongFormat)).arg(date.toLocaleTimeString(Format.locale, Locale.ShortFormat)) })
                        }
                        if (msg.account_name) output.push({ label: qsTr("In"), value: [msg.account_name, (msg.folders ?? []).join(", ")].filter(Boolean).join(" · ") })
                        return output
                    }
                    onCopyClicked: label => root.copyText(rows.find(row => row.label === label)?.full)
                    onMoreClicked: label => expanded = root.copyWith(expanded, label, true)
                    onCopyIdClicked: root.copyMessageId(card.messageId)
                }
            }

            Component {
                id: notices
                ColumnLayout {
                    readonly property bool shown: invitation.shown || card.imagesBlocked
                    spacing: card.bodyGap
                    InvitationView {
                        id: invitation
                        Layout.fillWidth: true
                        // .inv: 18 px to the body under it.
                        Layout.bottomMargin: 18 - card.bodyGap
                        visible: shown
                        messageId: card.messageId ?? -1
                        accountId: root.accountId
                        offline: root.offline
                        onLinkActivated: link => root.link(link)
                        onOpenCalendarRequested: root.calendarRequested()
                    }
                    Loader {
                        Layout.fillWidth: true
                        active: card.imagesBlocked
                        visible: active
                        sourceComponent: imagesNotice
                    }
                }
            }
            Component {
                id: imagesNotice
                Banner {
                    icon: "image"
                    text: qsTr("Remote images are blocked.")
                    action: qsTr("Show images")
                    // No "Always from" for a sender without an address.
                    secondaryAction: card.message && card.message.images_from !== ""
                        ? qsTr("Always from %1").arg(card.message.images_from) : ""
                    onActionClicked: root.loadOnce = root.copyWith(root.loadOnce, card.messageId, true)
                    onSecondaryActionClicked: root.allowImagesFrom(card.message.images_from)
                }
            }
            // A message with no text at all (reading.md R9).
            Component {
                id: noText
                Label {
                    style: Theme.text.body
                    color: Theme.fgMuted
                    text: qsTr("This message has no text.")
                }
            }
            Component {
                id: htmlBody
                HtmlBody {
                    instant: root.instantMotion
                    reader: root.reader
                    messageId: card.message?.html && !card.message.loading ? card.messageId : -1
                    look: root.look
                    themed: root.themedFor(card.messageId)
                    images: card.images
                    plain: card.message?.plain ?? false
                    // A plain-text diff box scrolls up to the card edge (.hb-plain__diff).
                    bleed: plain ? card.inset : 0
                    near: card.kept
                    readonly property string heightKey: card.messageId + "/" + Math.round(width)
                    knownHeight: root.heights.get(heightKey) ?? 0
                    bytes: card.message ? card.message.size : 0
                    profile: root.mailProfile ? root.mailProfile.instance() : null
                    onContextRequested: (anchor, x, y) => card.contextRequested(anchor, x, y, false)
                    onMeasured: height => root.rememberHeight(heightKey, height)
                    onLinkActivated: url => root.link(url)
                }
            }
        }
    }

    // Rows shown from a fold, in its blocks; rule 5 (the reader never jumps) for each step: the
    // reader holds `fold` (the fold group) where it is.
    signal unfolded(Item fold)

    // A fold (ThreadFold README): the fold row over its place in the stack, and under it the
    // block of rows each step showed, the newest step first. A step's block grows from height 0
    // directly under the fold and fades in, as one block, and the cards below move down with it.
    // Nothing above the fold moves: its top is the scroll anchor. The step that empties the fold
    // starts its block at the fold's height, so its first row takes the fold's place while the
    // fold crossfades into it.
    Component {
        id: foldGroup
        Item {
            id: group

            required property string foldIds
            readonly property var ids: JSON.parse(foldIds)
            // The newest `shown` of `ids` are rows; the rest are folded.
            property int shown: 0
            readonly property int hidden: ids.length - shown
            readonly property bool instant: root.instantMotion || Theme.motionScale === 0
            // What the fold says. It keeps its last count and names while it fades out.
            property int foldCount: 0
            property var foldSenders: []
            function describe() {
                if (hidden <= 0) return
                foldCount = hidden
                const senders = []
                for (const id of ids.slice(0, hidden)) {
                    const m = root.byId[id]
                    if (m && !senders.some(s => s.name === m.from)) senders.push({ name: m.from, email: root.photoEmail(m) })
                }
                foldSenders = senders
            }
            onHiddenChanged: describe()
            // The row at `y` of the group, or the group (its fold).
            function rowAt(y) {
                for (let i = 0; i < blockItems.count; i++) {
                    const block = blockItems.itemAt(i)
                    const top = block.mapToItem(group, 0, 0).y
                    if (y >= top && y < top + block.height) return block.rowAt(y - top) ?? group
                }
                return group
            }
            Component.onCompleted: {
                // Rows you showed earlier in this visit (the stack was made again).
                const unfolded = root.history?.current?.unfolded ?? {}
                let n = 0
                while (n < ids.length && unfolded[ids[ids.length - 1 - n]]) n++
                shown = n
                describe()
                if (n > 0) blocks.append({ first: ids.length - n, count: n, last: hidden === 0, from: 0, animate: false })
            }

            Layout.fillWidth: true
            implicitHeight: column.implicitHeight

            // The step that empties the fold crossfades it into the first new row, inside
            // duration-base. The fold goes out over the first `handOver` of it; the block (the row
            // surfaces, the rows below) fades in from the first frame; only the first row's words
            // wait for the fold's to go, then come in over the rest. So two texts never share the
            // place, and there is no empty frame between them.
            readonly property real handOver: 0.3
            readonly property int foldOutTime: Math.round(Theme.duration.base * handOver)
            readonly property int wordsInTime: Theme.duration.base - foldOutTime

            // Shows the next `step` (or every) folded message as rows under the fold.
            function unfold(all) {
                if (hidden <= 0) return
                const count = all || !fold.partial ? hidden : fold.step
                const first = hidden - count
                const last = count === hidden
                const focused = fold.button.activeFocus || fold.showAllButton.activeFocus
                const keyboard = fold.button.visualFocus || fold.showAllButton.visualFocus
                const f = root.flickable
                // A fold out of view (focus left on it, then a scroll) comes into view first: the
                // step shows where the person can see it.
                const at = () => f ? group.mapToItem(f.contentItem, 0, 0).y - f.contentY : 0
                if (f && (at() + fold.height < 0 || at() > f.height)) root.revealItem(fold)
                // The fold's top on screen, before anything moves.
                const top = at()
                root.unfolded(group)
                root.history?.unfold(ids.slice(first, hidden))
                shown += count
                blocks.insert(0, { first: first, count: count, last: last, from: last ? fold.height : 0, animate: !instant })
                const block = blockItems.itemAt(0)
                // A step during the last one's motion: only the new block scrolls the reader.
                for (let i = 1; i < blockItems.count; i++) blockItems.itemAt(i).scrollBy = 0
                // One exception to the anchor: a fold in the reader's bottom 64 px scrolls only so far
                // that the first new row shows, in the same motion.
                let scrollBy = 0
                if (f && top > f.height - 64)
                    scrollBy = Math.max(0, (last ? top : top + fold.height + 6) + block.rowHeight - f.height)
                block.start(scrollBy, last && focused && keyboard)
                if (last) {
                    guard.restart()
                    if (instant) fold.opacity = 0
                    else foldOut.start()
                    if (focused) block.focusFirst(keyboard ? Qt.TabFocusReason : Qt.MouseFocusReason)
                }
                fold.button.Accessible.announce(last ? qsTr("All %1 messages shown.").arg(count)
                    : qsTr("%1 messages shown. %2 are still folded.").arg(count).arg(fold.countText.replace("\u00a0", " ")))
            }

            ThreadFold {
                id: fold
                anchors { left: parent.left; right: parent.right; top: parent.top }
                z: 1
                visible: group.hidden > 0 || opacity > 0
                enabled: group.hidden > 0
                count: group.foldCount
                senders: group.foldSenders.map(s => s.name)
                photos: [face0.source, face1.source, face2.source]
                onUnfoldClicked: group.unfold(false)
                onUnfoldAllClicked: group.unfold(true)
            }
            SenderPhoto { id: face0; accountId: root.accountId; email: group.foldSenders[0]?.email ?? ""; gravatar: root.gravatar; companyLogos: root.companyLogos }
            SenderPhoto { id: face1; accountId: root.accountId; email: group.foldSenders[1]?.email ?? ""; gravatar: root.gravatar; companyLogos: root.companyLogos }
            SenderPhoto { id: face2; accountId: root.accountId; email: group.foldSenders[2]?.email ?? ""; gravatar: root.gravatar; companyLogos: root.companyLogos }
            NumberAnimation {
                id: foldOut
                target: fold
                property: "opacity"
                to: 0
                duration: group.foldOutTime * Theme.motionScale
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.easing.standard
            }
            // A double click on the fold that empties it does not open the row in its place.
            MouseArea {
                anchors.fill: fold
                z: 2
                enabled: guard.running
                visible: enabled
                acceptedButtons: Qt.AllButtons
            }
            Timer {
                id: guard
                interval: Qt.styleHints.mouseDoubleClickInterval
            }

            ListModel { id: blocks }
            ColumnLayout {
                id: column
                anchors { left: parent.left; right: parent.right; top: parent.top }
                spacing: 0
                // The fold's place; the fold draws over it.
                Item {
                    Layout.fillWidth: true
                    implicitHeight: fold.implicitHeight
                    visible: group.hidden > 0
                }
                Repeater {
                    id: blockItems
                    model: blocks
                    delegate: foldBlock
                }
            }

            Component {
                id: foldBlock
                Item {
                    id: block

                    required property int first
                    required property int count
                    // This step emptied the fold: no gap above, the first row in the fold's place.
                    required property bool last
                    // The height it starts from: the fold's, when it takes the fold's place.
                    required property real from
                    required property bool animate
                    readonly property int pad: last ? 0 : 6
                    // The motion, 0 … 1: the height grows with it, so one eased value drives the
                    // block, the cards below it and the reader's scroll.
                    property real progress: 1
                    property real fade: 1
                    property real firstFade: 1
                    // While rows are still being made, the height they will take.
                    property real planned: 0
                    readonly property real rowHeight: rowItems.count > 0 ? rowItems.itemAt(0).implicitHeight : 0
                    readonly property real full: pad + Math.max(rows.implicitHeight, planned)
                    property bool handoff: false

                    Layout.fillWidth: true
                    implicitHeight: Math.round(from + (full - from) * progress)

                    function make(n) {
                        const end = Math.min(count, rowModel.count + n)
                        for (let i = rowModel.count; i < end; i++) rowModel.append({ messageId: group.ids[first + i] })
                    }
                    // The row at `y` of the block, or the first one below it.
                    function rowAt(y) {
                        const top = rows.mapToItem(block, 0, 0).y
                        return rowItems.itemAt(firstRow(row => top + row.y + row.height > y))
                    }
                    // The first row for which `test(row)` holds, or the count: the rows are in order.
                    function firstRow(test) {
                        let low = 0
                        let high = rowItems.count
                        while (low < high) {
                            const mid = (low + high) >> 1
                            if (test(rowItems.itemAt(mid))) high = mid
                            else low = mid + 1
                        }
                        return low
                    }
                    // The rows in the reader, and near it (a reader's height above and below), as
                    // index ranges [from, to): worked out here once, not by each row.
                    readonly property var span: {
                        const f = root.flickable
                        if (!f) return [0, count, 0, count]
                        root.y; group.y; block.y; rows.implicitHeight // mapToItem and the rows' places are not tracked
                        const top = rows.mapToItem(f.contentItem, 0, 0).y - f.contentY
                        const after = at => firstRow(row => row.y + row.height > at)
                        const before = at => firstRow(row => row.y >= at)
                        return [after(-top), before(f.height - top), after(-top - f.height), before(2 * f.height - top)]
                    }
                    readonly property int shownFrom: span[0]
                    readonly property int shownTo: span[1]
                    readonly property int nearFrom: span[2]
                    readonly property int nearTo: span[3]
                    // The rows that can show in the reader are made at once; the rest over the next
                    // frames (Show all on 300 messages). Each is a collapsed card of the same height.
                    Component.onCompleted: {
                        const f = root.flickable
                        make(f ? Math.max(1, Math.ceil((f.height - Math.max(0, group.mapToItem(f, 0, 0).y)) / 65) + 1) : count)
                        if (rowModel.count < count) {
                            planned = count * rowHeight + (count - 1) * rows.spacing
                            making.running = true
                        }
                    }
                    // At most 1.5 ms of each frame (a third of a 240 Hz frame), and one row at least.
                    FrameAnimation {
                        id: making
                        onTriggered: {
                            const start = Clock.micros()
                            do block.make(1)
                            while (rowModel.count < block.count && Clock.micros() - start < 1500)
                            if (rowModel.count < block.count) return
                            running = false
                            block.planned = 0
                        }
                    }

                    // The step's scroll so far: it adds to the page's own moves (ReaderPane keeps
                    // its place when a card above grows), never sets a place.
                    property real scrollDone: 0
                    property real scrollBy: 0
                    function start(by, ring) {
                        const f = root.flickable
                        scrollDone = 0
                        scrollBy = by
                        handoff = ring
                        if (!animate) {
                            if (f && by > 0) f.contentY += by
                            return
                        }
                        progress = 0
                        fade = 0
                        firstFade = last ? 0 : 1
                        grow.start()
                    }
                    // The page grows after the layout runs, later in the same frame: the scroll is
                    // set again then, or the reader would clamp it to the old page height.
                    function scroll() {
                        const f = root.flickable
                        if (scrollBy <= 0 || !f) return
                        // The person took the page during the motion: it is theirs.
                        if (f.dragging || f.flicking) {
                            scrollBy = 0
                            return
                        }
                        // A part the page's end held back is owed, and moves when the page grows.
                        // In whole pixels: the Flickable rounds contentY when the page height
                        // changes, and that move is not counted, so fractions would add up.
                        const before = f.contentY
                        f.contentY = Math.round(before + scrollBy * progress - scrollDone)
                        scrollDone += f.contentY - before
                        // The motion ended and the page holds it: later changes of the page (a card
                        // that opens) are not this step's.
                        if (progress === 1 && scrollDone >= scrollBy - 0.5) scrollBy = 0
                    }
                    onProgressChanged: scroll()
                    Connections {
                        target: block.scrollBy > 0 ? root.flickable : null
                        function onContentHeightChanged() { block.scroll() }
                    }
                    // The app moves the focus here, under a pointer that did not move: no tooltip.
                    function focusFirst(reason) { rowItems.itemAt(0)?.focusHeader(reason, true) }

                    ParallelAnimation {
                        id: grow
                        NumberAnimation {
                            target: block; property: "progress"; to: 1
                            duration: Theme.duration.slow * Theme.motionScale
                            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
                        }
                        // The last step is a crossfade with the fold, over duration-base.
                        NumberAnimation {
                            target: block; property: "fade"; to: 1
                            duration: (block.last ? Theme.duration.base : Theme.duration.slow) * Theme.motionScale
                            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
                        }
                        SequentialAnimation {
                            PauseAnimation { duration: (block.last ? group.foldOutTime : 0) * Theme.motionScale }
                            NumberAnimation {
                                target: block; property: "firstFade"; to: 1
                                duration: (block.last ? group.wordsInTime : 0) * Theme.motionScale
                                easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
                            }
                        }
                    }

                    // The rows show only inside the block's height while it grows. The clip reaches
                    // past the sides and the top, so card shadows and focus rings stay whole, and
                    // past the bottom by the card shadow as the motion ends.
                    Item {
                        anchors { fill: parent; topMargin: -8; leftMargin: -8; rightMargin: -8; bottomMargin: -3 * block.progress }
                        clip: block.progress < 1
                        opacity: block.fade
                        ColumnLayout {
                            id: rows
                            anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 8; rightMargin: 8; topMargin: 8 + block.pad }
                            spacing: 6
                            readonly property bool foldRows: true
                            readonly property real firstFade: block.firstFade
                            readonly property int shownFrom: block.shownFrom
                            readonly property int shownTo: block.shownTo
                            readonly property int nearFrom: block.nearFrom
                            readonly property int nearTo: block.nearTo
                            Repeater {
                                id: rowItems
                                model: ListModel { id: rowModel }
                                delegate: cardComponent
                            }
                        }
                    }
                    // The fold's focus ring becomes the first row's at the same place. While the fold
                    // crossfades into the row, the ring hugs the part of the row that shows.
                    Item {
                        anchors { left: parent.left; right: parent.right; top: parent.top }
                        height: Math.min(block.height, block.rowHeight)
                        visible: block.handoff && block.fade < 1
                        FocusRing { radius: Theme.radiusLg }
                    }
                }
            }
        }
    }
}
