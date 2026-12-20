import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// A value the person hands to someone else (design system CopyField; artboard FixAdminConsent):
// the admin approval link. It looks like a read-only TextField: the label, a box with the value
// in one mono line cut at its end, a ghost "Copy link", and an optional hint.
//     CopyField { label: qsTr("Approval link for your admin"); value: url; hint: qsTr("…") }
// A copy puts the whole value on the clipboard; the button says "Copied" with a check for
// duration-copied and keeps the wider label's width. Only the button takes focus.
T.Control {
    id: root

    property string label
    property string value
    property string hint
    // The compact form for a value inside a row (updates.md P2, the update command): no label, a
    // 32 px box at the value's own width, a 24 px button whose focus ring stays inside the box.
    property bool compact: false
    property string action: qsTr("Copy link")
    // The box's height (a command under its own row title: 36 px).
    property int boxHeight: compact ? 32 : 40
    // Where a long value is cut: at its end, or in the middle for a value whose both ends tell
    // it apart (a client ID: its number and its domain).
    property int elide: Text.ElideRight

    readonly property bool showCopied: copiedTimer.running
    readonly property alias button: button

    signal copied()

    function copy() {
        clipboard.text = value
        clipboard.selectAll()
        clipboard.copy()
        clipboard.text = ""
        copiedTimer.restart()
        root.copied()
    }

    implicitWidth: Math.round(implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.round(implicitContentHeight + topPadding + bottomPadding)
    padding: 0

    Timer {
        id: copiedTimer
        interval: Theme.timing.durationCopied
    }
    // QClipboard through a text edit's copy(): QML has no clipboard API.
    TextEdit {
        id: clipboard
        visible: false
    }

    // .hb-field: a column with gap 6px: the label, the box, the hint.
    contentItem: ColumnLayout {
        spacing: 6

        Label {
            visible: root.label !== ""
            Layout.fillWidth: true
            style: Theme.text.label
            color: Theme.fg
            elide: Text.ElideRight
            text: root.label
        }

        // .hb-copyfield .hb-field__box: 40px, surface, control-off border, padding 0 4px 0 12px.
        Rectangle {
            Layout.fillWidth: !root.compact
            implicitWidth: boxRow.implicitWidth + boxRow.anchors.leftMargin + boxRow.anchors.rightMargin
            implicitHeight: root.boxHeight
            radius: Theme.radiusMd
            color: Theme.surface
            border.width: 1
            border.color: Theme.controlOff

            RowLayout {
                id: boxRow
                anchors.fill: parent
                anchors.leftMargin: root.compact ? 11 : 13
                anchors.rightMargin: root.compact ? 4 : 5
                spacing: 8

                // .hb-copyfield__value: 400 12px/16px Geist Mono, cut at its end.
                Label {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    style: Theme.TextStyle {
                        font: Qt.font({ family: Theme.fontMono, pixelSize: Theme.px(12), weight: 400 })
                        lineHeight: Theme.px(16)
                    }
                    color: Theme.fg
                    elide: root.elide
                    text: root.value
                    HoverHandler { id: valueHover }
                    Tooltip {
                        visible: valueHover.hovered && parent.truncated
                        text: root.value
                    }
                }
                // min-width 92px: "Copied" keeps the width of "Copy link".
                Button {
                    id: button
                    Layout.minimumWidth: 92
                    Binding on implicitHeight { when: root.compact; value: 24 }
                    variant: "ghost"
                    size: "sm"
                    icon.name: root.showCopied ? "check" : "copy"
                    text: root.showCopied ? qsTr("Copied") : root.action
                    Accessible.name: root.label !== "" ? root.action + ": " + root.label : root.action
                    Accessible.description: root.showCopied ? qsTr("Copied") : ""
                    Keys.onPressed: event => {
                        if (event.matches(StandardKey.Copy)) {
                            event.accepted = true
                            root.copy()
                        }
                    }
                    onClicked: root.copy()
                }
            }
        }

        Label {
            visible: root.hint !== ""
            Layout.fillWidth: true
            style: Theme.text.caption
            color: Theme.fgMuted
            wrapMode: Text.WordWrap
            text: root.hint
        }
    }
}
