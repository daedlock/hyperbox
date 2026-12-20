import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The access table of Settings › AI (Hyperbox Screens, board SettingsAgents: AgentPage,
// AgentPreset, AgentFocus, AgentBulk, AgentOne, AgentNarrow and the AgentMotion boards): the
// Preset row, then one row for each action and one column for each account, with "All" (the
// accounts now) and "Later" (what an account gets when it is added). Search and read and See
// events are each group's base: with the base off, the column's other boxes of the group are
// locked. A group row and the All column set many boxes; they show a dash when some are on.
// The Hyperbox group holds the settings that are not an account's: one box per row, in the first
// column (All, or the only account), and no base.
//     AgentAccessTable { columns: […]; access: agent.access; onEdited: (access, note) => … }
// A change of more than one box leaves a note under the card with Undo (10 s, or until the
// next change). Keyboard: Tab enters the table once; the arrows move by cell, Home and End go
// to the row's first and last box, Space or Enter sets the box.
ColumnLayout {
    id: root

    // The accounts now: [{ id, name, tone, calendar }].
    property var columns: []
    // { accounts: { "<id>": [action] }, later: [action], hyperbox: [action] }.
    property var access: ({ accounts: {}, later: [], hyperbox: [] })
    // What the table shows: its own change at once, then the access its owner saved.
    property var current: access
    onAccessChanged: current = access
    // False for the new agent's table: no note under it.
    property bool notes: true
    // The page's Flickable: the note sticks to its bottom while the table runs below it.
    property Flickable flickable

    // A change: the new access, and the note it leaves ("" for one box).
    signal edited(var access, string note)

    spacing: 0

    readonly property var groups: [
        { key: "mail", name: qsTr("Mail"), base: "read", actions: [
            { key: "read", name: qsTr("Search and read") }, { key: "flags", name: qsTr("Mark read and star") },
            { key: "move", name: qsTr("Archive and move") }, { key: "trash", name: qsTr("Delete") },
            { key: "draft", name: qsTr("Write drafts") }, { key: "signatures", name: qsTr("Change signatures") },
            { key: "send", name: qsTr("Send"), ask: qsTr("Asks you") }] },
        { key: "cal", name: qsTr("Calendar"), base: "see", actions: [
            { key: "see", name: qsTr("See events and free times") }, { key: "add", name: qsTr("Add events") },
            { key: "change", name: qsTr("Change events"), ask: qsTr("Asks you if it has guests") },
            { key: "delete", name: qsTr("Delete events"), ask: qsTr("Asks you if it has guests") },
            { key: "answer", name: qsTr("Answer invitations"), ask: qsTr("Asks you") },
            { key: "invite", name: qsTr("Invite people"), ask: qsTr("Asks you") }] },
        { key: "app", name: qsTr("Hyperbox"), base: "", app: true, actions: [
            { key: "appearance", name: qsTr("Appearance and themes") },
            { key: "compose", name: qsTr("Compose, mail list and snippets") },
            { key: "privacy", name: qsTr("Privacy and notifications") }] }
    ]
    readonly property var presets: [
        { value: "read", label: qsTr("Read only"), detail: qsTr("Search and read mail, see events"), actions: ["read", "see"], app: [] },
        { value: "organize", label: qsTr("Read and organize"), detail: qsTr("Also mark, archive, move and write drafts"),
          actions: ["read", "flags", "move", "draft", "see"], app: [] },
        // Privacy and notifications is in no preset: the person ticks it alone.
        { value: "all", label: qsTr("Everything"), detail: qsTr("All actions. Anything sent to others asks you first"),
          actions: ["read", "flags", "move", "trash", "draft", "signatures", "send", "see", "add", "change", "delete", "answer", "invite"],
          app: ["appearance", "compose"] },
        { value: "custom", label: qsTr("Custom"), detail: qsTr("Your own choice of boxes") }
    ]
    // With one account, the All column would say the same as it.
    readonly property bool allColumn: columns.length > 1
    // The table's columns: All, each account, Later.
    readonly property var cols: (allColumn ? [{ key: "all", name: qsTr("All") }] : [])
        .concat(columns.map(c => ({ key: String(c.id), name: c.name, tone: c.tone, calendar: c.calendar })))
        .concat([{ key: "later", name: qsTr("Later"), calendar: true }])
    // One row for each group and each action.
    readonly property var rows: {
        const out = []
        for (const g of groups) {
            out.push({ group: g, key: g.key, name: g.name })
            for (const a of g.actions) out.push({ group: g, key: a.key, name: a.name, ask: a.ask ?? "", action: true })
        }
        return out
    }
    readonly property bool narrow: width < 560
    // The column of the Hyperbox group's boxes.
    readonly property string appCol: cols[0]?.key ?? ""

    // ---- The model ----

    function have(access, col) {
        return (col === "later" ? access.later : access.accounts[col]) ?? []
    }
    function column(key) {
        return cols.find(c => c.key === key)
    }
    function applies(group, col) {
        if (group.app) return col === appCol
        return group.key === "mail" || (column(col)?.calendar ?? true)
    }
    // A box of one column: on | off | locked | na.
    function cell(access, row, col) {
        if (!applies(row.group, col)) return "na"
        if (row.group.app) return (access.hyperbox ?? []).includes(row.key) ? "on" : "off"
        const h = have(access, col)
        if (row.key !== row.group.base && !h.includes(row.group.base)) return "locked"
        return h.includes(row.key) ? "on" : "off"
    }
    function aggregate(states) {
        const s = states.filter(x => x !== "na")
        if (s.length === 0) return "na"
        if (s.every(x => x === "on")) return "on"
        if (s.every(x => x === "off" || x === "locked")) return "off"
        return "mixed"
    }
    readonly property var accountKeys: columns.map(c => String(c.id))
    // What a box shows: for a group row the group's boxes together; for All the accounts now.
    function state(access, row, col) {
        if (row.group.app && !row.action) return aggregate(row.group.actions.map(a => cell(access, rowOf(a.key), col)))
        if (row.group.app) return cell(access, row, col)
        if (col === "all") {
            const per = accountKeys.map(k => state(access, row, k))
            return aggregate(per.map(x => x === "locked" ? "off" : x))
        }
        if (!row.action) return aggregate(row.group.actions.map(a => cell(access, rowOf(a.key), col)))
        return cell(access, row, col)
    }
    function rowOf(key) {
        return rows.find(r => r.action && r.key === key)
    }
    function copy(access) {
        const accounts = {}
        for (const k in access.accounts) accounts[k] = access.accounts[k].slice()
        return { accounts: accounts, later: (access.later ?? []).slice(), hyperbox: (access.hyperbox ?? []).slice() }
    }
    function setApp(access, key, on) {
        access.hyperbox = (access.hyperbox ?? []).filter(k => k !== key).concat(on ? [key] : [])
    }
    function set(access, col, key, on) {
        const h = have(access, col).filter(k => k !== key)
        if (on) h.push(key)
        if (col === "later") access.later = h
        else access.accounts[col] = h
    }
    function presetOf(access) {
        for (const p of presets.slice(0, 3)) {
            if (JSON.stringify(p.app.slice().sort()) === JSON.stringify((access.hyperbox ?? []).slice().sort()) && columns.every(c => {
                const want = p.actions.filter(a => applies(groupOf(a), String(c.id))).sort()
                const h = have(access, String(c.id))
                const now = h.filter(a => h.includes(groupOf(a).base) && applies(groupOf(a), String(c.id))).sort()
                return JSON.stringify(want) === JSON.stringify(now)
            })) return p.value
        }
        return "custom"
    }
    function groupOf(action) {
        return groups.find(g => g.actions.some(a => a.key === action))
    }
    readonly property string preset: presetOf(current)

    // ---- Changes, with the motion of each box ----

    // The delay of each box that changes ("row/col": ms), for the cascades.
    property var delays: ({})
    function delayOf(row, col) {
        return delays[row + "/" + col] ?? 0
    }
    // The boxes whose shown state differs between two accesses, in table order.
    function changed(before, after) {
        const out = []
        for (let r = 0; r < rows.length; r++)
            for (const c of cols)
                if (state(before, rows[r], c.key) !== state(after, rows[r], c.key)) out.push({ r: r, row: rows[r], col: c.key })
        return out
    }
    // Applies `after`: the boxes change with `delayFor(change, index)`, the note comes after them.
    function commit(after, note, delayFor, noteDelay) {
        const moves = changed(current, after)
        const d = {}
        moves.forEach((m, i) => d[m.row.key + "/" + m.col] = delayFor(m, i))
        delays = d
        clearDelays.restart()
        undo.previous = notes && note !== "" ? current : null
        current = after
        root.edited(after, notes ? note : "")
        if (notes && note !== "") bulk.show(note, noteDelay)
        else bulk.hide()
    }
    Timer {
        id: clearDelays
        // After the longest cascade, at any motion speed.
        interval: 1000 * Math.max(1, Theme.motionScale)
        onTriggered: root.delays = ({})
    }

    // A click on one box.
    function activate(row, col) {
        const st = state(current, row, col)
        if (st === "na" || st === "locked") return
        const after = copy(current)
        if (row.group.app) {
            const turnOn = st !== "on"
            const targets = row.action ? [row] : row.group.actions
            for (const t of targets) setApp(after, t.key, turnOn)
            const n = targets.length
            commit(after, row.action ? "" : (turnOn ? qsTr("%n actions are now on for %1", "", n) : qsTr("%n actions are now off for %1", "", n)).arg(row.name),
                   m => row.action ? 0 : 80 + 24 * Math.max(0, m.r - rows.indexOf(row)), row.action ? 0 : 260)
            return
        }
        const label = col === "all" ? qsTr("every account") : column(col).name
        if (col === "all") {
            const targets = row.action ? [row] : row.group.actions.map(a => rowOf(a.key))
            // Off where any box can still turn on, else on everywhere.
            const turnOn = st !== "on"
            let changes = 0
            for (const k of accountKeys) {
                for (const t of targets) {
                    if (!applies(t.group, k)) continue
                    const base = t.group.base
                    if (turnOn && t.key !== base && !have(after, k).includes(base) && row.action) continue
                    if (turnOn && !row.action && !have(after, k).includes(base)) set(after, k, base, true)
                    if (have(after, k).includes(t.key) !== turnOn) {
                        set(after, k, t.key, turnOn)
                        changes += 1
                    }
                }
            }
            const n = row.action ? changes : accountKeys.filter(k => applies(row.group, k)).length
            const note = row.action
                ? (turnOn ? qsTr("%1 is now on for %n more accounts", "", n) : qsTr("%1 is now off for %n accounts", "", n)).arg(row.name)
                : (turnOn ? qsTr("%1 is now on for every account") : qsTr("%1 is now off for every account")).arg(row.name)
            // The All box first (the press), then each account box that changes, in turn, left
            // to right, 40 ms after it.
            const order = accountKeys.filter(k => targets.some(t => state(current, t, k) !== state(after, t, k)))
            commit(after, changes > 1 || !row.action ? note : "", m => m.col === "all" ? 80
                : 120 + 24 * Math.max(0, order.indexOf(m.col)) + (row.action ? 0 : 16 * (m.r - rows.indexOf(row))), 260)
            return
        }
        if (!row.action) {
            const turnOn = st !== "on"
            for (const a of row.group.actions) set(after, col, a.key, turnOn)
            const n = row.group.actions.length
            commit(after, (turnOn ? qsTr("%n actions are now on for %1", "", n) : qsTr("%n actions are now off for %1", "", n)).arg(label),
                   m => 80 + 24 * Math.max(0, m.r - rows.indexOf(row)), 260)
            return
        }
        const on = st !== "on"
        set(after, col, row.key, on)
        if (!on && row.key === row.group.base) {
            // The base off: the column's other boxes of the group go off with it, from the top.
            const others = row.group.actions.filter(a => a.key !== row.key && have(after, col).includes(a.key))
            for (const a of others) set(after, col, a.key, false)
            const n = others.length
            commit(after, n > 0 ? qsTr("%n actions are now off for %1", "", n).arg(label) : "",
                   m => m.row === row || m.col === "all" ? 80 : 80 + 24 * Math.max(0, m.r - rows.indexOf(row)), 260)
            return
        }
        commit(after, "", () => 0, 0)
    }

    function choosePreset(value) {
        const p = presets.find(x => x.value === value)
        if (!p?.actions) return
        const after = copy(current)
        for (const c of columns) {
            const k = String(c.id)
            after.accounts[k] = p.actions.filter(a => applies(groupOf(a), k))
        }
        after.hyperbox = p.app.slice()
        const n = columns.length
        presetSelect.swapFrom = presets.find(x => x.value === preset)?.label ?? ""
        // Each box that changes, with its row, from the top, 16 ms apart.
        commit(after, qsTr("%1 is set for %n accounts", "", n).arg(p.label), m => 40 + m.r * 16, 300)
        presetSelect.swap.restart()
    }

    // ---- Keyboard: one stop for the whole table ----

    property int currentRow: 1
    property int currentCol: 0
    function moveTo(r, c) {
        currentRow = Math.max(0, Math.min(rows.length - 1, r))
        currentCol = Math.max(0, Math.min(cols.length - 1, c))
    }

    // ---- The card ----

    SettingCard {
        id: card
        Layout.fillWidth: true

        SettingRow {
            id: presetRow
            title: qsTr("Preset")
            description: qsTr("Sets the accounts you have now. You can then change each box.")
            Item {
                id: presetSelect
                implicitWidth: 240
                implicitHeight: select.implicitHeight
                Layout.preferredWidth: Theme.px(240)
                property string swapFrom
                // The value swaps: the old one out over duration-fast, the new one in, 2 px up.
                property alias swap: swap
                Select {
                    id: select
                    objectName: "agentPreset"
                    anchors.fill: parent
                    label: qsTr("Preset")
                    hideLabel: true
                    listWidth: 360
                    listAtEnd: true
                    options: root.presets.map(p => ({ value: p.value, label: p.label, detail: p.detail }))
                    value: root.preset
                    onActivated: v => root.choosePreset(v)
                }
                // The old value over the new one while it goes.
                Label {
                    id: oldValue
                    x: 11
                    anchors.verticalCenter: parent.verticalCenter
                    opacity: 0
                    style: Theme.text.control
                    color: Theme.fg
                    text: presetSelect.swapFrom
                }
                ParallelAnimation {
                    id: swap
                    NumberAnimation { target: oldValue; property: "opacity"; from: 1; to: 0; duration: Theme.fade(Theme.duration.fast); easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit }
                    SequentialAnimation {
                        PropertyAction { target: select.trigger.contentItem; property: "opacity"; value: 0 }
                        PauseAnimation { duration: Theme.duration.fast * Theme.motionScale }
                        NumberAnimation { target: select.trigger.contentItem; property: "opacity"; to: 1; duration: Theme.fade(Theme.duration.base); easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
                    }
                }
            }
        }

        // The table.
        Item {
            id: matrix
            Layout.fillWidth: true
            implicitHeight: grid.implicitHeight + 4 + 8
            readonly property int cell: root.narrow ? 52 : 64
            readonly property int padLeft: root.narrow ? 12 : 16
            readonly property int padRight: root.narrow ? 4 : 8

            // The Preset row's line, inset 16 px.
            Rectangle {
                anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 16; rightMargin: 16 }
                height: 1
                color: Theme.lineStrong
            }
            // The lines after All and before Later.
            Rectangle {
                visible: root.allColumn
                anchors { top: parent.top; bottom: parent.bottom; topMargin: 12; bottomMargin: 8; right: parent.right
                          rightMargin: matrix.padRight + (root.cols.length - 1) * matrix.cell }
                width: 1
                color: Theme.lineStrong
            }
            Rectangle {
                anchors { top: parent.top; bottom: parent.bottom; topMargin: 12; bottomMargin: 8; right: parent.right
                          rightMargin: matrix.padRight + matrix.cell }
                width: 1
                color: Theme.lineStrong
            }

            FocusScope {
                id: grid
                objectName: "agentAccessGrid"
                anchors { left: parent.left; right: parent.right; top: parent.top; topMargin: 4 }
                implicitHeight: body.implicitHeight
                activeFocusOnTab: true
                Accessible.role: Accessible.Table
                Accessible.name: qsTr("Access for each account")

                Keys.onPressed: event => {
                    switch (event.key) {
                    case Qt.Key_Left: root.moveTo(root.currentRow, root.currentCol - 1); break
                    case Qt.Key_Right: root.moveTo(root.currentRow, root.currentCol + 1); break
                    case Qt.Key_Up: root.moveTo(root.currentRow - 1, root.currentCol); break
                    case Qt.Key_Down: root.moveTo(root.currentRow + 1, root.currentCol); break
                    case Qt.Key_Home: root.moveTo(event.modifiers & Qt.ControlModifier ? 0 : root.currentRow, 0); break
                    case Qt.Key_End: root.moveTo(event.modifiers & Qt.ControlModifier ? root.rows.length - 1 : root.currentRow, root.cols.length - 1); break
                    case Qt.Key_Space:
                    case Qt.Key_Return:
                    case Qt.Key_Enter:
                        root.activate(root.rows[root.currentRow], root.cols[root.currentCol].key)
                        break
                    default:
                        return
                    }
                    event.accepted = true
                }

                ColumnLayout {
                    id: body
                    width: parent.width
                    spacing: 0

                    // The head: each column's mark and name.
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.leftMargin: matrix.padLeft
                        Layout.rightMargin: matrix.padRight
                        Layout.topMargin: 12
                        Layout.bottomMargin: 6
                        spacing: 0
                        Item { Layout.fillWidth: true }
                        Repeater {
                            model: root.cols.length
                            delegate: ColumnLayout {
                                id: head
                                required property int index
                                readonly property var col: root.cols[index]
                                readonly property bool current: grid.activeFocus && root.currentCol === index
                                Layout.preferredWidth: matrix.cell
                                Layout.minimumWidth: matrix.cell
                                Layout.maximumWidth: matrix.cell
                                Layout.alignment: Qt.AlignBottom
                                spacing: 6
                                Item {
                                    Layout.alignment: Qt.AlignHCenter
                                    implicitWidth: 28
                                    implicitHeight: 28
                                    AccountAvatar {
                                        visible: head.col.tone !== undefined
                                        anchors.fill: parent
                                        size: 28
                                        name: head.col.name
                                        tone: head.col.tone ?? 1
                                    }
                                    AgentTile {
                                        visible: head.col.tone === undefined
                                        size: 28
                                        icon: head.col.key === "all" ? "layers" : "clock"
                                    }
                                }
                                Label {
                                    Layout.alignment: Qt.AlignHCenter
                                    Layout.maximumWidth: matrix.cell
                                    style: Theme.text.labelSm
                                    font.weight: head.current ? Font.DemiBold : Font.Medium
                                    color: head.current ? Theme.fg : Theme.fgMuted
                                    elide: Text.ElideRight
                                    text: head.col.name
                                }
                            }
                        }
                    }

                    Repeater {
                        model: root.rows.length
                        delegate: Rectangle {
                            id: line
                            required property int index
                            readonly property var row: root.rows[index]
                            readonly property bool group: !row.action
                            readonly property var noCalendar: group && row.group.key === "cal"
                                ? root.columns.filter(c => !c.calendar).map(c => c.name) : []
                            readonly property string ask: group ? (noCalendar.length > 0 ? qsTr("%1 has no calendar").arg(noCalendar.join(qsTr(" and "))) : "") : row.ask
                            Layout.fillWidth: true
                            Layout.topMargin: group && index > 0 ? 8 : 0
                            implicitHeight: Math.max(group ? 44 : 36, labels.implicitHeight + (root.narrow ? 12 : 0))
                            color: !group && rowHover.hovered ? Theme.surfaceCardHover : "transparent"

                            HoverHandler { id: rowHover }
                            // A group's line, inset 16 px.
                            Rectangle {
                                visible: line.group
                                anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 16; rightMargin: 16 }
                                height: 1
                                color: Theme.lineStrong
                            }

                            RowLayout {
                                anchors { fill: parent; leftMargin: matrix.padLeft; rightMargin: matrix.padRight }
                                spacing: 0
                                GridLayout {
                                    id: labels
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                    // Its parts' maximum widths would cap it, and the boxes would spread.
                                    Layout.maximumWidth: Number.POSITIVE_INFINITY
                                    columns: root.narrow ? 1 : 2
                                    columnSpacing: 8
                                    rowSpacing: 0
                                    Label {
                                        Layout.minimumWidth: 0
                                        // Whole pixels: a fraction short elides the last letter.
                                        Layout.preferredWidth: Math.ceil(implicitWidth)
                                        Layout.maximumWidth: Math.ceil(implicitWidth)
                                        Layout.fillWidth: true
                                        style: Theme.text.row
                                        font.weight: line.group ? Font.Medium : Font.Normal
                                        color: Theme.fg
                                        elide: Text.ElideRight
                                        text: line.row.name
                                    }
                                    Label {
                                        visible: line.ask !== ""
                                        Layout.fillWidth: true
                                        Layout.minimumWidth: 0
                                        style: Theme.text.caption
                                        color: Theme.fgSubtle
                                        elide: Text.ElideRight
                                        text: line.ask
                                    }
                                }
                                Repeater {
                                    model: root.cols.length
                                    delegate: Item {
                                        id: slot
                                        required property int index
                                        readonly property var col: root.cols[index]
                                        readonly property string st: root.state(root.current, line.row, col.key)
                                        Layout.preferredWidth: matrix.cell
                                        Layout.minimumWidth: matrix.cell
                                        Layout.maximumWidth: matrix.cell
                                        Layout.fillHeight: true
                                        Checkbox {
                                            objectName: "box:" + line.row.key + "/" + slot.col.key
                                            anchors.centerIn: parent
                                            visible: slot.st !== "na"
                                            activeFocusOnTab: false
                                            focusPolicy: Qt.NoFocus
                                            checkable: false
                                            animated: true
                                            delay: root.delayOf(line.row.key, slot.col.key)
                                            text: qsTr("%1, %2").arg(line.row.name).arg(slot.col.key === "all" ? qsTr("all accounts") : slot.col.name)
                                            checked: slot.st === "on"
                                            mixed: slot.st === "mixed"
                                            locked: slot.st === "locked"
                                            reason: !line.row.group.base ? ""
                                                : slot.col.key === "later"
                                                ? qsTr("Turn on %1 in the Later column first").arg(root.rowOf(line.row.group.base).name)
                                                : qsTr("Turn on %1 for %2 first").arg(root.rowOf(line.row.group.base).name).arg(slot.col.name)
                                            forceState: grid.activeFocus && root.currentRow === line.index && root.currentCol === slot.index ? "focus" : ""
                                            onClicked: {
                                                root.moveTo(line.index, slot.index)
                                                root.activate(line.row, slot.col.key)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Label {
            Layout.fillWidth: true
            Layout.leftMargin: 16
            Layout.rightMargin: 16
            Layout.topMargin: 10
            Layout.bottomMargin: 14
            style: Theme.text.caption
            color: Theme.fgSubtle
            wrapMode: Text.WordWrap
            textFormat: Text.RichText
            // The column names in fg-muted, 500.
            readonly property string strong: "<span style=\"font-weight:500; color:" + Theme.fgMuted + "\">%1</span>"
            text: (root.allColumn ? qsTr("%1 sets every account you have now.").arg(strong.arg(qsTr("All"))) + " " : "")
                + qsTr("%1 sets what an account gets when you add it.").arg(strong.arg(qsTr("Later")))
        }
    }

    // The note of a change of many boxes, with Undo: 10 s, or until the next change.
    QtObject {
        id: undo
        property var previous: null
    }
    AgentBulkNote {
        id: bulk
        Layout.fillWidth: true
        flickable: root.flickable
        onUndoClicked: {
            if (undo.previous === null) return
            const before = undo.previous
            undo.previous = null
            root.commit(before, "", () => 0, 0)
        }
    }
}
