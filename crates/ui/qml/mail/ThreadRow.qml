import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// One thread in a mail list. Compact (one line): unread dot, avatar, sender, subject and snippet, then
// attachment, star, account dot and time. Comfortable: an avatar with the account dot, then sender over
// subject and snippet. Full width in its list; the 12 px side margin is an inset.
// ThreadRow { from: "Lina Haddad"; subject: "…"; snippet: "…"; time: "09:41" }
// Multi-select: `multiselect` shows a checkbox in the lead column; `checked` is the selection.
// The checkbox also shows on the row under the pointer; a click on it emits `checkClicked`.
// `inCheckArea` tells the list where a drag over the checkboxes starts (ListPane).
// `clickModifiers` holds the keys of the last press, for Ctrl and Shift clicks (ActionBar README).
// Outbox and drafts: `status: "sending" | "failed" | "waiting" | "draft"`; `waiting`: the
// account needs sign-in before it sends. `noReply`: a "Remind me if no reply" reminder brought
// the thread back; "No reply yet" in warning leads the subject.
ThreadRowLayout {
    id: row

    property url photoSource
    property string from
    property string subject
    property string snippet
    property string time
    property string exactTime
    // The account's tone, 1 … 4.
    property int account: 1
    // Messages in the thread; shown when above 1.
    property int count: 1
    property bool unread: false
    property bool dimReadThreads: true
    // An Automated Message: dimmed so people stand out.
    property bool automated: false
    property bool attachment: false
    // A filled star in the meta column; full strength in a dimmed row, as the account dot.
    property bool starred: false
    // The list is in multi-select: the lead column shows a checkbox, and `checked` selects.
    property bool multiselect: false
    // "" | sending | failed | waiting | draft | noReply
    property string status: ""
    // The keyboard cursor while multi-selecting.
    property bool focused: false
    // Every row is from one account: the dot keeps its space but hides.
    property bool oneAccount: false
    // Moved aside by a swipe (RowSwipe): the row draws its fill, so the actions under it stay hidden.
    property bool lifted: false
    // Draws a state without input, for the gallery and the state matrix: hover | active.
    property string forceState: ""

    signal checkClicked()
    // T.ItemDelegate's `clicked` has no modifiers: the press notes them first.
    property int clickModifiers: Qt.NoModifier
    // The last press was in the checkbox area, outside the box: its click checks, not opens.
    property bool pressInCheck: false

    // The keyboard cursor shows as the hover fill, not a ring (owner, 2026-11-12).
    readonly property bool showHover: hovered || focused || forceState === "hover"
    readonly property bool showActive: down || forceState === "active"
    // Selected (the open thread) or checked (multi-select) share one fill.
    readonly property bool showSelected: highlighted || (multiselect && checked)
    // The checkbox takes the unread dot's place: in multi-select, and under the pointer.
    readonly property bool checkVisible: multiselect || hovered || forceState === "hover"
    readonly property bool dimmed: dimReadThreads && !unread && status === ""
    readonly property bool dimContent: dimmed && !showHover && !showActive && !showSelected
    // Dims the text only: the checkbox, the avatar and the account dot keep 3:1. The foreground
    // and opacity are paired to preserve text contrast on each list surface.
    readonly property real textOpacity: dimContent ? ({
        "dark": 0.625, "system-dark": 0.635, "light": 0.69, "system-light": 0.745
    })[Theme.current] ?? 1 : 1
    readonly property color secondaryTextColor: dimContent ? Theme.fg : Theme.fgSubtle
    readonly property color nameColor: automated || dimmed ? secondaryTextColor : Theme.fg
    readonly property color subjectColor: automated || dimmed ? secondaryTextColor : unread ? Theme.fg : Theme.fgMuted
    readonly property int nameWeight: unread && !automated ? 600 : 400
    // --row-bg: the row's own fill, which rings the account dot on the avatar.
    readonly property color rowFill: showActive ? Theme.surfacePressed : showSelected ? Theme.surfaceSelected : showHover ? Theme.surfaceHover : Theme.islands ? Theme.island : Theme.surface

    hoverEnabled: true
    focusPolicy: Qt.NoFocus // the list holds focus; rows are options of its listbox
    Accessible.role: Accessible.ListItem
    Accessible.name: (unread ? qsTr("Unread. ") : "") + row.from + ", " + row.subject
        + (status === "failed" ? qsTr(". Not sent") : status === "sending" ? qsTr(". Sending") : status === "draft" ? qsTr(". Draft")
            : status === "waiting" ? qsTr(". Waiting for sign-in") : status === "noReply" ? qsTr(". No reply yet") : "")
    Accessible.description: row.exactTime
    Accessible.selected: multiselect ? checked : highlighted

    background: Rectangle {
        radius: Theme.radiusMd
        color: row.lifted || row.showHover || row.showSelected || row.showActive ? row.rowFill : "transparent"
        StateFade on color { instant: () => row.lifted || row.showHover || row.showActive || row.showSelected }
    }

    // The dot and the checkbox crossfade over duration-fast, with no width change.
    leadItems: [
        Rectangle {
            visible: row.unread && opacity > 0
            opacity: row.checkVisible ? 0 : 1
            Behavior on opacity { NumberAnimation { duration: Theme.duration.fast * Theme.motionScale } }
            anchors.centerIn: parent
            width: 8
            height: 8
            radius: 4
            color: Theme.accentSolid
        },
        // Loaded only in multi-select and under the pointer, so a normal list row stays light
        // (docs/adr/0004).
        Loader {
            id: checkSlot
            anchors.centerIn: parent
            active: row.checkVisible
            sourceComponent: checkMark
        }
    ]

    TapHandler {
        acceptedButtons: Qt.LeftButton
        onPressedChanged: if (pressed) {
            row.clickModifiers = point.modifiers
            row.pressInCheck = row.inCheckArea(row, point.position.x, point.position.y)
        }
    }

    // The checkbox area: the lead column, with the row's inset before it and half the gap after
    // it, the row's full height, while the checkbox shows. A drag that starts here checks rows;
    // the rest of the row is free for other drags.
    function inCheckArea(item, x, y) {
        if (!checkSlot.item) return false
        const p = mapFromItem(item, x, y)
        const lead = checkSlot.parent
        const end = lead.mapToItem(row, lead.width + spacing / 2, 0).x
        return p.y >= 0 && p.y < height && p.x >= leftInset && p.x < end
    }

    avatarComponent: avatar

    senderItems: [
        Label {
            // Shrinks with an ellipsis when the column is short; never grows.
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.maximumWidth: Math.ceil(implicitWidth)
            style: Theme.text.row
            font.weight: row.nameWeight
            color: row.nameColor
            opacity: row.textOpacity
            elide: Text.ElideRight
            text: row.from
        },
        Label {
            visible: row.count > 1
            Layout.leftMargin: 6
            style: Theme.text.caption
            color: row.secondaryTextColor
            opacity: row.textOpacity
            font.features: { "tnum": 1 }
            text: row.count
        },
        Item { Layout.fillWidth: true }
    ]

    // As CSS: the snippet keeps at least 6ch plus its 6 px margin; when the status, the
    // whole subject and that much snippet do not fit, the snippet wraps to the hidden
    // second line. In whole pixels, as the layout gives them: the subject's width rounds
    // up (Label), the snippet's minimum rounds down.
    readonly property int snippetMinimum: Math.floor(6 * rowMetrics.ch)
    readonly property int statusWidth: statusSlot.active ? Math.ceil(statusSlot.implicitWidth) + 6 : 0
    readonly property bool snippetFits: row.snippet !== "" && statusWidth + Math.ceil(subjectLabel.implicitWidth) + 6 + snippetMinimum <= subjectCellWidth
    subjectItems: [
        StyleMetrics {
            id: rowMetrics
            style: Theme.text.row
        },
        // .hb-thread__status: margin-right 6px; never shrinks.
        Loader {
            id: statusSlot
            opacity: row.textOpacity
            active: row.status === "sending" || row.status === "draft" || row.status === "noReply"
            visible: active
            Layout.rightMargin: 6
            sourceComponent: row.status === "sending" ? sending : row.status === "noReply" ? noReply : draft
        },
        Label {
            id: subjectLabel
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.maximumWidth: Math.ceil(implicitWidth)
            style: Theme.text.row
            font.weight: row.nameWeight
            color: row.subjectColor
            opacity: row.textOpacity
            elide: Text.ElideRight
            text: row.subject
        },
        Label {
            visible: row.snippetFits
            Layout.fillWidth: true
            Layout.preferredWidth: 0 // flex-basis 0: the snippet takes what the subject leaves
            Layout.minimumWidth: row.snippetMinimum
            Layout.leftMargin: 6
            style: Theme.text.row
            color: row.secondaryTextColor
            opacity: row.textOpacity
            elide: Text.ElideRight
            text: row.snippet
        },
        Item {
            visible: !row.snippetFits
            Layout.fillWidth: true
        }
    ]

    metaItems: [
        Icon {
            visible: row.attachment
            name: "paperclip"
            size: 13
            color: Theme.fgSubtle
            opacity: row.textOpacity
        },
        Icon {
            objectName: "rowStar"
            visible: row.starred
            name: "star-fill"
            size: 13
        },
        AccountMark {
            visible: !row.comfortable
            tone: row.account
            dotSize: 6
            opacity: row.oneAccount ? 0 : 1
        },
        // .hb-thread__time--waiting: an alert icon 4 px before "Sign in", in warning.
        Icon {
            visible: row.status === "waiting"
            Layout.rightMargin: -4 // .hb-thread__meta gap 8 px; the icon sits 4 px from its text
            name: "alert"
            size: 12
            color: Theme.warning
        },
        MailTimestamp {
            exactTime: row.status === "failed" || row.status === "waiting" ? "" : row.exactTime
            Layout.minimumWidth: row.timeWidth // .hb-thread__time: min-width 38px, right-aligned
            horizontalAlignment: Text.AlignRight
            opacity: row.textOpacity
            style: Theme.text.caption
            // Failed: "Not sent" in danger at 500 replaces the time; waiting: "Sign in" in warning.
            font.weight: row.status === "failed" || row.status === "waiting" ? 500 : 400
            color: row.status === "failed" ? Theme.danger : row.status === "waiting" ? Theme.warning
                : row.unread ? Theme.fg : row.secondaryTextColor
            font.features: { "tnum": 1 }
            text: row.status === "failed" ? qsTr("Not sent") : row.status === "waiting" ? qsTr("Sign in") : row.time
        }
    ]

    // The multi-select checkbox (.hb-check, 14 px). The row is the option and carries the state
    // for screen readers; the box follows `checked` and only reports the click.
    Component {
        id: checkMark
        Checkbox {
            objectName: "rowCheckbox"
            checkable: false
            checked: row.checked
            focusPolicy: Qt.NoFocus
            text: qsTr("Select thread")
            Accessible.ignored: true
            opacity: 0
            Behavior on opacity { NumberAnimation { duration: Theme.duration.fast * Theme.motionScale } }
            Component.onCompleted: opacity = 1
            onClicked: row.checkClicked()
        }
    }

    // .hb-avatar-wrap: the 10 px account dot at the avatar's corner (right and bottom -1 px), ringed
    // 2 px in the row's own fill.
    Component {
        id: avatar
        Avatar {
            photoSource: row.photoSource
            name: row.from
            size: row.avatarSize
            Rectangle {
                visible: row.comfortable && !row.oneAccount
                anchors { right: parent.right; bottom: parent.bottom; rightMargin: -3; bottomMargin: -3 }
                width: 14
                height: 14
                radius: 7
                color: row.rowFill
                AccountMark {
                    anchors.centerIn: parent
                    tone: row.account
                    dotSize: 10
                }
            }
        }
    }

    // .hb-thread__status--sending: a 12 px spinner; "Sending…" under reduced motion.
    Component {
        id: sending
        Spinner {
            size: 12
            color: Theme.fgSubtle
            label: qsTr("Sending…")
        }
    }

    // "No reply yet": a bell and the words in warning, as the draft status.
    Component {
        id: noReply
        RowLayout {
            objectName: "noReplyStatus"
            spacing: 4
            Icon {
                name: "bell"
                size: 12
                color: Theme.warning
            }
            Label {
                style: Theme.text.labelSm
                color: Theme.warning
                text: qsTr("No reply yet")
            }
        }
    }

    // .hb-thread__status--draft: 500 12px/16px, fg-subtle.
    Component {
        id: draft
        Label {
            style: Theme.text.labelSm
            color: Theme.fgSubtle
            text: qsTr("Draft")
        }
    }
}
