import QtQuick
import Hyperbox

// Drag and keyboard reorder state for Settings › Accounts.
//
// Hidden Item rather than QtObject: Qt 6.12.0 incremental GC can drop declared properties
// on non-visual objects created while a collection runs (QTBUG-152364).
Item {
    id: root
    visible: false

    required property var accounts
    required property Repeater repeater
    property bool shown: false

    property int fromIndex: -1
    property int toIndex: -1
    property real offsetY: 0
    property real rowHeight: 0
    property real minOffsetY: 0
    property real maxOffsetY: 0
    property real startPointerY: 0
    property int pendingFocusId: -1
    property bool pending: false
    property bool inFlight: false
    property var sentIds: null
    property var queuedIds: null
    readonly property bool active: fromIndex >= 0 && !pending
    readonly property bool holding: fromIndex >= 0

    signal saveFailed(string error)

    function sameIds(a, b) {
        return Array.isArray(a) && Array.isArray(b) && a.length === b.length
            && a.every((v, i) => v === b[i])
    }

    function rows() {
        const list = []
        for (let i = 0; i < repeater.count; ++i) {
            const item = repeater.itemAt(i)
            if (item) list.push(item)
        }
        return list
    }

    function dispatch(ids) {
        if (inFlight) {
            queuedIds = ids.slice()
            return
        }
        inFlight = true
        sentIds = ids.slice()
        queuedIds = null
        MailService.reorderAccounts(JSON.stringify(ids))
    }

    function begin(index, row, pointerInRowY) {
        if (pending || inFlight) return
        const list = rows()
        if (list.length < 2 || index < 0 || index >= list.length || !row) return
        pending = false
        fromIndex = index
        toIndex = index
        rowHeight = row.height
        const first = list[0]
        const last = list[list.length - 1]
        minOffsetY = first.y - row.y
        maxOffsetY = (last.y + last.height) - (row.y + row.height)
        startPointerY = row.y + pointerInRowY
        offsetY = 0
    }

    function update(deltaY) {
        if (!active) return
        offsetY = Math.max(minOffsetY, Math.min(maxOffsetY, deltaY))
        const list = rows()
        const pointerY = startPointerY + deltaY
        let target = 0
        for (let i = 0; i < list.length; ++i) {
            if (i === fromIndex) continue
            const mid = list[i].y + list[i].height / 2
            if (i > fromIndex ? pointerY >= mid : pointerY > mid) target++
        }
        toIndex = Math.max(0, Math.min(list.length - 1, target))
    }

    function commit() {
        if (!active) return
        const from = fromIndex
        const to = toIndex
        if (from === to || from < 0 || to < 0 || from >= accounts.length || to >= accounts.length) {
            cancel()
            return
        }
        // Hold the settled visual positions until the async SQLite write updates `accounts`.
        const list = rows()
        if (from < list.length && to < list.length) {
            const settled = to > from
                ? (list[to].y + list[to].height) - (list[from].y + list[from].height)
                : list[to].y - list[from].y
            offsetY = Math.max(minOffsetY, Math.min(maxOffsetY, settled))
        }
        pending = true
        const ids = accounts.map(a => a.id)
        const moved = ids.splice(from, 1)[0]
        ids.splice(to, 0, moved)
        dispatch(ids)
    }

    function clearDrag() {
        fromIndex = -1
        toIndex = -1
        offsetY = 0
        rowHeight = 0
        pending = false
    }

    function cancel() {
        clearDrag()
    }

    function resetForLeave() {
        clearDrag()
        queuedIds = null
        pendingFocusId = -1
    }

    function focusHandle(id) {
        if (id < 0 || !shown) return false
        const idx = accounts.findIndex(a => a.id === id)
        const row = idx >= 0 ? repeater.itemAt(idx) : null
        if (row && row.dragHandleItem) {
            row.dragHandleItem.forceActiveFocus(Qt.TabFocusReason)
            return true
        }
        return false
    }

    function restoreFocus(item) {
        if (pendingFocusId >= 0 && item && item.modelData
                && item.modelData.id === pendingFocusId
                && item.dragHandleItem && shown) {
            item.dragHandleItem.forceActiveFocus(Qt.TabFocusReason)
        }
    }

    function rowOffset(index) {
        if (!holding) return 0
        if (fromIndex === index) return offsetY
        if (fromIndex < toIndex && index > fromIndex && index <= toIndex) return -rowHeight
        if (fromIndex > toIndex && index >= toIndex && index < fromIndex) return rowHeight
        return 0
    }

    function rowDropEdge(index) {
        if (!active || fromIndex === index || index !== toIndex) return 0
        return toIndex < fromIndex ? -1 : toIndex > fromIndex ? 1 : 0
    }

    function moveBy(accountId, delta) {
        const base = (queuedIds ?? sentIds ?? accounts.map(a => a.id)).slice()
        const from = base.indexOf(accountId)
        const to = from + delta
        if (from < 0 || to < 0 || to >= base.length) return
        const moved = base.splice(from, 1)[0]
        base.splice(to, 0, moved)
        pendingFocusId = moved
        dispatch(base)
    }

    function onSaved(error) {
        inFlight = false
        if (error !== "") {
            sentIds = null
            queuedIds = null
            pendingFocusId = -1
            clearDrag()
            saveFailed(error)
            return
        }
        if (queuedIds !== null) {
            const next = queuedIds
            queuedIds = null
            dispatch(next)
            return
        }
        const currentIds = accounts.map(a => a.id)
        if (sentIds === null || sameIds(currentIds, sentIds)) {
            sentIds = null
            clearDrag()
            pendingFocusId = -1
        }
    }

    onShownChanged: if (!shown) resetForLeave()

    onAccountsChanged: {
        clearDrag()
        const currentIds = accounts.map(a => a.id)
        if (sentIds !== null) {
            if (sameIds(currentIds, sentIds)) {
                sentIds = null
            } else if (currentIds.length !== sentIds.length
                    || !currentIds.every(id => sentIds.includes(id))) {
                sentIds = null
                queuedIds = null
                pendingFocusId = -1
            }
        }
        if (pendingFocusId >= 0) {
            const id = pendingFocusId
            focusHandle(id)
            Qt.callLater(() => {
                if (pendingFocusId !== id) return
                focusHandle(id)
                if (!inFlight && queuedIds === null && sentIds === null)
                    pendingFocusId = -1
            })
        }
    }
}
