import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The full headers of one message, inside its card: label and value rows, then View original and
// Copy message ID. MessageDetails { rows: [{ label: qsTr("From"), value: { name: "…", email: "…" }, copy: true }] }
// A row: { label, value, more, verified, warning, copy, copied }. `value` is a string, a person
// { name, email }, or a list of them. `more` adds "+N more"; `verified` (success) and `warning` add
// a status; `copy` shows a Copy button on hover or focus, and "Copied" for a moment after a copy.
// Header values come from mail: they are shown as plain text, never as markup.
T.Control {
    id: root

    property var rows: []
    property bool canViewOriginal: true
    property bool canCopyId: true
    // Draws the hover of one row without input, for the gallery: its index, or -1.
    property int forceHoverRow: -1

    signal copyClicked(string label)
    signal moreClicked(string label)
    signal viewOriginalClicked()
    signal copyIdClicked()

    // The row that shows "Copied" after its Copy button, for durationCopied.
    property int copiedRow: -1

    // Escapes text from mail for a StyledText label.
    function escaped(text) {
        return String(text).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;")
    }
    // A value as the parts that its line shows: each alias of the person is one, with its mark and
    // the real address in a tooltip; the text between them is one part.
    function parts(value) {
        const list = typeof value === "string" || value.length === undefined ? [value] : Array.from(value)
        const parts = []
        list.forEach((v, i) => {
            const alias = AliasBook.find(v.email)
            const text = valueText(v) + (i < list.length - 1 ? "," : "")
            const last = parts[parts.length - 1]
            if (last && !last.alias && !alias) last.text += " " + text
            else parts.push({ alias, text })
        })
        return parts
    }
    // One part as StyledText: each person is the name in fg and the address in fg-muted, one
    // unbreakable unit (no-break spaces); lines break after the commas. Only
    // characters that the font has: one from another font moves the line 1 px down.
    function valueText(v) {
        const unit = text => escaped(text).replace(/ /g, "&nbsp;")
        return typeof v === "string" ? escaped(v)
            : (v.name ? unit(v.name) : "") + (v.email ? `${v.name ? "&nbsp;" : ""}<font color="${Theme.fgMuted}">${unit(v.email)}</font>` : "")
    }

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-details: margin -2px 0 2px in the message card's column.
    Layout.topMargin: -2
    Layout.bottomMargin: 2
    // .hb-details: padding 12px 14px 8px; the footer reaches the side edges (margin 0 -14px).
    topPadding: 12
    bottomPadding: 8
    leftPadding: 0
    rightPadding: 0
    Accessible.role: Accessible.Grouping
    Accessible.name: qsTr("Message details")

    background: Rectangle {
        radius: Theme.radiusMd
        color: Theme.surface
    }

    // Opens with a fade over duration-base; at once under reduced motion.
    OpacityAnimator on opacity {
        running: Theme.motionScale > 0
        from: 0
        to: 1
        duration: Theme.duration.base * Theme.motionScale
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.standard
    }

    Timer {
        id: copiedTimer
        interval: Theme.timing.durationCopied
        onTriggered: root.copiedRow = -1
    }

    contentItem: ColumnLayout {
        spacing: 0

        // .hb-details__grid: columns 92px and the rest, gap 6px 12px, 400 12px/16px.
        GridLayout {
            Layout.fillWidth: true
            Layout.fillHeight: false
            Layout.leftMargin: 14
            Layout.rightMargin: 14
            columns: 2
            columnSpacing: 12
            rowSpacing: 6

            Repeater {
                model: root.rows
                delegate: Label {
                    required property var modelData
                    required property int index
                    Layout.row: index
                    Layout.column: 0
                    Layout.alignment: Qt.AlignTop
                    Layout.preferredWidth: 92
                    Layout.minimumWidth: 92
                    Layout.maximumWidth: 92
                    style: Theme.text.caption
                    color: Theme.fgSubtle
                    text: modelData.label
                }
            }
            Repeater {
                model: root.rows
                // dd: the value, then "+N more", the status and the copy action. They wrap as one
                // flex line does: 8 px apart (the 2 px spacing plus a 6 px trailing pad on each
                // part), 2 px between lines.
                delegate: Flow {
                    id: value
                    required property var modelData
                    required property int index
                    readonly property bool showHover: hover.hovered || root.forceHoverRow === index
                    readonly property int gap: 6
                    Layout.row: index
                    Layout.column: 1
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    spacing: 2

                    HoverHandler { id: hover }

                    Repeater {
                        id: people
                        model: root.parts(value.modelData.value)
                        delegate: Row {
                            id: part
                            required property var modelData
                            required property int index
                            spacing: 4
                            // A word space to the next person, the gap to what follows the last one.
                            rightPadding: index < people.count - 1 ? 1 : value.gap
                            HoverHandler { id: partHover; enabled: part.modelData.alias !== null }
                            Icon {
                                id: mark
                                visible: part.modelData.alias !== null
                                anchors.verticalCenter: parent.verticalCenter
                                name: "alias"
                                size: 14
                                color: Theme.fgSubtle
                            }
                            Label {
                                // A long list wraps at the column edge (a content rule: the text's own width).
                                width: Math.min(implicitWidth, value.width - part.rightPadding - (mark.visible ? mark.width + part.spacing : 0))
                                style: Theme.text.caption
                                textFormat: Text.StyledText
                                wrapMode: Text.Wrap
                                text: part.modelData.text
                                Accessible.description: tip.text
                            }
                            Tooltip {
                                id: tip
                                visible: text !== "" && partHover.hovered
                                text: AliasBook.about(part.modelData.alias)
                            }
                        }
                    }
                    // .hb-details__more: 500 12px/16px, fg-muted, underlined.
                    T.AbstractButton {
                        id: more
                        visible: (value.modelData.more ?? 0) > 0
                        implicitWidth: Math.round(implicitContentWidth + leftPadding + rightPadding)
                        implicitHeight: Math.round(implicitContentHeight + topPadding + bottomPadding)
                        rightPadding: value.gap
                        text: qsTr("+%1 more").arg(value.modelData.more)
                        Accessible.role: Accessible.Button
                        Accessible.name: text
                        onClicked: root.moreClicked(value.modelData.label)
                        contentItem: Label {
                            style: Theme.text.labelSm
                            color: Theme.fgMuted
                            font.underline: true
                            text: more.text
                        }
                        background: Item {
                            FocusRing {
                                visible: more.visualFocus
                                anchors.rightMargin: value.gap
                                radius: Theme.radiusXs
                            }
                        }
                    }
                    // .hb-details__ok / __warn / __copied: icon and words, 4 px apart, at 500.
                    Repeater {
                        model: [
                            { on: !!value.modelData.verified, icon: "check", stroke: 2.5, color: Theme.success, text: value.modelData.verified ?? "" },
                            { on: !!value.modelData.warning, icon: "alert", stroke: 2.25, color: Theme.warning, text: value.modelData.warning ?? "" },
                            { on: !!value.modelData.copied || root.copiedRow === value.index, icon: "check", stroke: 2.5, color: Theme.success, text: qsTr("Copied") },
                        ]
                        delegate: Row {
                            id: status
                            required property var modelData
                            visible: modelData.on
                            rightPadding: value.gap
                            spacing: 4
                            Accessible.role: Accessible.StaticText
                            Accessible.name: modelData.text
                            Icon {
                                anchors.verticalCenter: parent.verticalCenter
                                name: status.modelData.icon
                                size: 12
                                stroke: status.modelData.stroke
                                color: status.modelData.color
                            }
                            Label {
                                anchors.verticalCenter: parent.verticalCenter
                                style: Theme.text.labelSm
                                color: status.modelData.color
                                text: status.modelData.text
                            }
                        }
                    }
                    // .hb-details__copy: margin -6px 0, so the 26 px button keeps the 16 px line;
                    // shown on hover of the row or on keyboard focus.
                    Item {
                        visible: !!value.modelData.copy && !value.modelData.copied && root.copiedRow !== value.index
                        implicitWidth: copy.implicitWidth + value.gap
                        implicitHeight: 16
                        IconButton {
                            id: copy
                            anchors.verticalCenter: parent.verticalCenter
                            size: "sm"
                            onCard: true
                            icon.name: "copy"
                            text: qsTr("Copy %1").arg(String(value.modelData.label).toLowerCase())
                            opacity: value.showHover || copy.visualFocus ? 1 : 0
                            Behavior on opacity {
                                NumberAnimation { duration: Theme.duration.fast * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
                            }
                            onClicked: {
                                root.copiedRow = value.index
                                copiedTimer.restart()
                                root.copyClicked(value.modelData.label)
                            }
                        }
                    }
                }
            }
        }

        // .hb-details__foot: margin-top 8px, a line, padding 6px 6px 0, gap 2px.
        Separator {
            visible: root.canViewOriginal || root.canCopyId
            Layout.topMargin: 8
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: false
            visible: root.canViewOriginal || root.canCopyId
            Layout.topMargin: 6
            Layout.leftMargin: 6
            Layout.rightMargin: 6
            spacing: 2
            Button {
                variant: "ghost"
                size: "sm"
                onCard: true
                visible: root.canViewOriginal
                icon.name: "code"
                text: qsTr("View original")
                onClicked: root.viewOriginalClicked()
            }
            Button {
                variant: "ghost"
                size: "sm"
                onCard: true
                icon.name: "copy"
                visible: root.canCopyId
                text: qsTr("Copy message ID")
                onClicked: root.copyIdClicked()
            }
            Item { Layout.fillWidth: true }
        }
    }
}
