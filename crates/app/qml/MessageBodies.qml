import QtQuick
import Hyperbox

// The bodies of a MessageStack: which ones download now, the ones that failed, and when they
// download again. MessageStack makes one and keeps its inputs.
QtObject {
    id: root

    required property ThreadReader reader
    // The reader's scrolling page.
    required property Flickable flickable
    // The stack's cards (MessageStack.liveCards).
    required property var liveCards
    required property var openMessages
    required property var byId
    required property bool offline
    // The stack shows.
    required property bool visible
    // A new thread (MessageStack.firstId).
    required property real firstId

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
                    warmTried = Object.assign({}, warmTried, { [next]: true })
                    warmMessage = next
                } else if (!dwell.running) dwell.start()
            }
        }
        reader.requestBodies(reader.shown, JSON.stringify(expanded.slice(0, 4)), warmMessage)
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
    onOfflineChanged: {
        if (!offline) {
            failedBodies = {}
            warmTried = {}
        }
        Qt.callLater(requestExpandedBodies)
    }
    // The messages changed: a body that came in is no longer a failure.
    onByIdChanged: {
        const retained = Object.keys(failedBodies).filter(id => byId[id]?.loading)
        if (retained.length !== Object.keys(failedBodies).length) {
            const next = {}
            for (const id of retained) next[id] = failedBodies[id]
            failedBodies = next
        }
        Qt.callLater(requestExpandedBodies)
    }
    // A new thread: the failures and the warm downloads were for the last one.
    onFirstIdChanged: {
        priorityMessage = -1
        warmMessage = -1
        warmTried = {}
        failedBodies = {}
    }
    function retryBody(id) {
        if (!reader || !byId[id]?.loading) return
        const next = Object.assign({}, failedBodies)
        delete next[id]
        failedBodies = next
        priorityMessage = id
        requestExpandedBodies()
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

    property list<QtObject> parts: [
        Timer {
            id: dwell
            interval: 350
            onTriggered: root.requestExpandedBodies(true)
        },
        // A fast scroll can pass many cards. Wait for the viewport to settle before replacing
        // pending downloads, while explicit expansion and retry still start immediately.
        Timer {
            id: viewportSettle
            interval: 75
            onTriggered: root.requestExpandedBodies()
        },
        Connections {
            target: root.flickable
            function onMovingChanged() { root.viewportChanged() }
        },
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
        },
        // The network came back (old-mail.md R3): an offline body downloads by itself. The account
        // states change when its sync can reach the server again.
        Connections {
            target: MailService
            function onAccountStatesJsonChanged() {
                if (!root.offline) root.retryWhere((id, kind) => kind === "offline")
            }
        },
        Timer {
            id: busyWait
            readonly property var times: Object.keys(root.failedBodies)
                .filter(id => root.failedBodies[id] === "busy").map(id => root.bodyWaits[id] ?? 0)
            running: times.length > 0
            interval: Math.max(0, Math.min(...times) - Date.now())
            onTriggered: root.retryWhere((id, kind) => kind === "busy" && (root.bodyWaits[id] ?? 0) <= Date.now() + 50)
        }
    ]
}
