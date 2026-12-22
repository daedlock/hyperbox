import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The list footer offers details only while this view has sync work.
T.AbstractButton {
    id: trigger

    property var activities: []
    property color textColor: Theme.fgSubtle
    // The text is at the top of its pane (the Board): the details open under it.
    property bool below: false
    readonly property bool syncing: activities.length > 0
    readonly property alias panel: panel

    // Opening by hover must leave keyboard focus in the mail list or search field.
    focusPolicy: Qt.TabFocus
    hoverEnabled: syncing
    enabled: syncing
    padding: 0
    implicitWidth: Math.ceil(implicitContentWidth)
    implicitHeight: implicitContentHeight
    Accessible.role: syncing ? Accessible.Button : Accessible.StaticText
    Accessible.name: text
    Accessible.description: activities.map(a => a.name + ". " + a.detail).join(". ")
    onHoveredChanged: {
        if (hovered && syncing) reveal.restart()
        else reveal.stop()
    }
    onVisualFocusChanged: if (visualFocus && syncing) panel.open()
    onSyncingChanged: if (!syncing) {
        reveal.stop()
        panel.close()
    }
    Keys.onEscapePressed: event => {
        event.accepted = panel.visible
        if (event.accepted) panel.close()
    }
    onClicked: {
        panel.pinned = true
        panel.open()
    }

    contentItem: RowLayout {
        spacing: 6
        Spinner {
            visible: trigger.syncing && moving
            size: 12
            decorative: true
            color: Theme.fgMuted
        }
        Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            style: Theme.text.caption
            color: trigger.hovered || trigger.visualFocus ? Theme.fg : trigger.textColor
            text: trigger.text
            // A long footer (a search footer, the narrowest list) takes two lines (.hb-listpane__footstart).
            wrapMode: Text.WordWrap
            maximumLineCount: 2
            elide: Text.ElideRight
        }
    }
    background: FocusRing { visible: trigger.visualFocus; radius: Theme.radiusXs }

    Shortcut {
        sequence: "Escape"
        enabled: panel.visible
        onActivated: panel.close()
    }

    Timer {
        id: reveal
        interval: Theme.timing.delayTooltip
        onTriggered: if (trigger.hovered && trigger.syncing) panel.open()
    }
    Timer {
        // Allow the pointer to cross the 8 px gap to the popover.
        interval: 180
        running: panel.visible && !panel.pinned && !trigger.hovered && !trigger.visualFocus && !inside.hovered
        onTriggered: panel.close()
    }

    T.Popup {
        id: panel
        property bool pinned: false
        parent: trigger
        x: 0
        y: trigger.below ? trigger.height + Theme.space2 : -height - Theme.space2
        margins: Theme.space2
        padding: 0
        width: Math.min(264, Math.max(1, (trigger.Window.width || 264) - 2 * margins))
        height: Math.min(content.implicitHeight, Math.max(1, (trigger.Window.height || content.implicitHeight) - 2 * margins))
        focus: false
        closePolicy: T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutside
        onAboutToHide: {
            reveal.stop()
            pinned = false
        }

        contentItem: T.Control {
            id: content
            padding: 12
            implicitHeight: items.implicitHeight + topPadding + bottomPadding
            Accessible.role: Accessible.Pane
            Accessible.name: qsTr("Sync activity")
            transformOrigin: trigger.below ? Item.TopLeft : Item.BottomLeft
            background: Surface {
                color: Theme.surfaceRaised
                radius: Theme.radiusLg
                level: Theme.shadow.popover
            }
            HoverHandler { id: inside }
            contentItem: Flickable {
                id: scroll
                clip: true
                interactive: contentHeight > height
                boundsBehavior: Flickable.StopAtBounds
                contentHeight: items.implicitHeight
                contentWidth: width
                ColumnLayout {
                    id: items
                    width: scroll.width
                    spacing: Theme.space2
                    Label {
                        Layout.fillWidth: true
                        style: Theme.text.row
                        font.weight: Font.DemiBold
                        text: qsTr("Sync activity")
                    }
                    Repeater {
                        model: trigger.activities
                        RowLayout {
                            required property var modelData
                            Layout.fillWidth: true
                            spacing: 6
                            AccountMark {
                                Layout.alignment: Qt.AlignTop
                                Layout.topMargin: 5
                                tone: modelData.tone
                                Accessible.ignored: true
                            }
                            ColumnLayout {
                                Layout.fillWidth: true
                                Layout.minimumWidth: 0
                                spacing: 0
                                Label {
                                    Layout.fillWidth: true
                                    style: Theme.text.row
                                    text: modelData.name
                                    elide: Text.ElideRight
                                }
                                Label {
                                    Layout.fillWidth: true
                                    style: Theme.text.caption
                                    color: Theme.fgMuted
                                    text: modelData.detail
                                    wrapMode: Text.Wrap
                                }
                            }
                        }
                    }
                }
            }
        }
        enter: Transition { PopIn { target: content; fromY: 3 } }
        exit: Transition { PopOut { target: content } }
    }
}
