import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The search popover: one surface under a SearchField, only while the field has focus.
//     SearchAssist {
//         field: search                 // it opens 8 px under the field, as wide as the field
//         shown: mode !== ""            // not `visible`: a press outside closes it by itself
//         mode: "filters"               // filters | options | problem
//         filters: [{ label: "From", icon: "people" }, …]
//         recent: [{ words: [{ kind: "From", value: "Lina Haddad" }], text: "" }]
//         options: [{ label: "Lina Haddad", hint: "lina@example.com", person: true, account: 1 }]
//         problem: "“after:soon” is not a date. …"
//         teachLead: "Type it:"; teachCode: "from:name"
//     }
// The focus stays in the field; the owner moves `currentIndex` with the keys (in filters mode,
// the filters come first, then the recent searches). A click picks (`filterPicked`,
// `recentPicked`, `optionPicked`). `teachIndex` is the item under the pointer, else the keyboard's:
// the owner shows its query text in the teach line. No scrim: the list under it never moves.
// A press outside the popover and the field closes it and emits `pressedOutside()` (the owner
// takes the focus out of the field); the press still goes on to what is under it.
T.Popup {
    id: control

    required property Item field
    property string mode
    property var filters: []
    property var recent: []
    property var options: []
    property string problem
    property string teachLead
    property string teachCode
    property int currentIndex: -1
    readonly property int teachIndex: hoverIndex >= 0 ? hoverIndex : currentIndex
    property int hoverIndex: -1

    signal filterPicked(int index)
    signal recentPicked(int index)
    signal optionPicked(int index)
    signal pressedOutside()

    property bool shown: false
    onShownChanged: shown ? open() : close()
    Component.onCompleted: if (shown) open()
    // A close while it should show is a press outside, unless it opens again at once: Qt ends a
    // running exit transition with `closed` when open() comes during it.
    onClosed: if (shown) Qt.callLater(() => { if (shown && !visible) pressedOutside() })

    onModeChanged: hoverIndex = -1
    function escaped(text) { return String(text).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;") }

    parent: field
    x: 0
    y: field.height + Theme.space2
    width: field.width
    implicitHeight: Math.round(implicitContentHeight + topPadding + bottomPadding)
    padding: 0
    focus: false
    closePolicy: T.Popup.CloseOnPressOutsideParent

    background: Surface {
        level: Theme.shadow.popover
        radius: Theme.radiusLg
        color: Theme.surfaceRaised
        transformOrigin: Item.Top
    }

    contentItem: ColumnLayout {
        spacing: 0
        transformOrigin: Item.Top
        clip: true

        // The parser's message, over the values that work.
        RowLayout {
            visible: control.mode === "problem"
            Layout.fillWidth: true
            Layout.margins: 12
            Layout.bottomMargin: 10
            spacing: 8
            Icon {
                Layout.alignment: Qt.AlignTop
                Layout.topMargin: 2
                name: "alert"
                size: 14
                color: Theme.danger
            }
            Label {
                Layout.fillWidth: true
                style: Theme.text.row
                color: Theme.fg
                wrapMode: Text.WordWrap
                text: control.problem
            }
        }

        // Every filter, in words.
        ColumnLayout {
            visible: control.mode === "filters" && control.filters.length > 0
            Layout.fillWidth: true
            Layout.margins: 12
            Layout.topMargin: 10
            spacing: 8
            Label {
                visible: control.recent.length > 0
                style: Theme.text.caption
                color: Theme.fgSubtle
                text: qsTr("Filter by")
            }
            Flow {
                Layout.fillWidth: true
                spacing: 6
                Repeater {
                    model: control.filters
                    delegate: T.AbstractButton {
                        id: filter
                        required property var modelData
                        required property int index
                        readonly property bool current: control.currentIndex === index
                        implicitWidth: Math.round(implicitContentWidth + leftPadding + rightPadding)
                        implicitHeight: 26
                        leftPadding: 8
                        rightPadding: 10
                        focusPolicy: Qt.NoFocus
                        hoverEnabled: true
                        text: modelData.label
                        Accessible.role: Accessible.Button
                        Accessible.name: text
                        onHoveredChanged: if (hovered) control.hoverIndex = index
                            else if (control.hoverIndex === index) control.hoverIndex = -1
                        onClicked: control.filterPicked(index)
                        background: Rectangle {
                            radius: Theme.radiusMd
                            color: filter.current || filter.hovered ? Theme.surfaceRaisedSelected : Theme.surfaceRaisedHover
                            FocusRing {
                                visible: filter.current
                                radius: Theme.radiusMd
                            }
                        }
                        contentItem: RowLayout {
                            spacing: 6
                            Icon {
                                name: filter.modelData.icon
                                size: 13
                                color: Theme.fgSubtle
                            }
                            Label {
                                style: Theme.text.labelSm
                                color: filter.current || filter.hovered ? Theme.fg : Theme.fgMuted
                                text: filter.text
                            }
                        }
                    }
                }
            }
        }

        // The recent searches, or the values a filter takes.
        Rectangle {
            visible: rows.visible && (control.mode === "problem" || control.mode === "filters" && control.filters.length > 0)
            Layout.fillWidth: true
            implicitHeight: 1
            color: Theme.line
        }
        ColumnLayout {
            id: rows
            readonly property bool recentRows: control.mode === "filters"
            readonly property var items: recentRows ? control.recent : control.options
            readonly property int first: recentRows ? control.filters.length : 0
            visible: items.length > 0
            Layout.fillWidth: true
            Layout.margins: 4
            spacing: 0
            Label {
                visible: rows.recentRows
                Layout.leftMargin: 8
                Layout.topMargin: 6
                Layout.bottomMargin: 4
                style: Theme.text.caption
                color: Theme.fgSubtle
                text: qsTr("Recent")
            }
            Repeater {
                model: rows.items
                delegate: T.AbstractButton {
                    id: row
                    required property var modelData
                    required property int index
                    readonly property int at: rows.first + index
                    readonly property bool current: control.currentIndex === at
                    Layout.fillWidth: true
                    implicitHeight: 34
                    leftPadding: 8
                    rightPadding: 8
                    focusPolicy: Qt.NoFocus
                    hoverEnabled: true
                    Accessible.role: Accessible.ListItem
                    Accessible.name: modelData.label ?? (modelData.words ?? []).map(w => w.kind + " " + w.value).concat(modelData.text ? [modelData.text] : []).join(", ")
                    onHoveredChanged: if (hovered) control.hoverIndex = at
                        else if (control.hoverIndex === at) control.hoverIndex = -1
                    onClicked: rows.recentRows ? control.recentPicked(index) : control.optionPicked(index)
                    background: Rectangle {
                        radius: Theme.radiusMd
                        color: row.current ? Theme.surfaceRaisedSelected : row.hovered ? Theme.surfaceRaisedHover : "transparent"
                    }
                    contentItem: RowLayout {
                        spacing: 10
                        // A person: initials; else the option's icon.
                        Avatar {
                            visible: row.modelData.person === true
                            name: row.modelData.label ?? ""
                            size: 20
                            color: row.current ? Theme.chromePressed : Theme.surfaceRaisedSelected
                        }
                        Icon {
                            visible: row.modelData.person !== true
                            name: rows.recentRows ? "clock" : row.modelData.icon ?? "search"
                            size: 14
                            color: Theme.fgSubtle
                        }
                        // A recent search: its chips and its text.
                        Repeater {
                            model: rows.recentRows ? row.modelData.words : []
                            delegate: Rectangle {
                                required property var modelData
                                implicitWidth: chipText.implicitWidth + 14
                                implicitHeight: 20
                                radius: Theme.radiusMd
                                color: Theme.accentSoft
                                Label {
                                    id: chipText
                                    anchors.centerIn: parent
                                    style: Theme.text.labelSm
                                    color: Theme.accentOnSoft
                                    textFormat: Text.StyledText
                                    text: modelData.value ? modelData.kind + " <font color=\"" + Theme.fg + "\">" + control.escaped(modelData.value) + "</font>" : modelData.kind
                                }
                            }
                        }
                        // Its own width; a long name elides before the hint goes under 80 px.
                        Label {
                            visible: text !== ""
                            Layout.maximumWidth: Math.max(0, row.availableWidth - 120)
                            style: Theme.text.row
                            color: Theme.fg
                            elide: Text.ElideRight
                            text: rows.recentRows ? row.modelData.text ?? "" : row.modelData.label ?? ""
                        }
                        Label {
                            Layout.fillWidth: true
                            style: Theme.text.caption
                            color: Theme.fgSubtle
                            elide: Text.ElideRight
                            text: rows.recentRows ? "" : row.modelData.hint ?? ""
                        }
                        AccountMark {
                            visible: (row.modelData.account ?? 0) > 0
                            tone: row.modelData.account ?? 1
                        }
                        Kbd {
                            visible: row.current && !rows.recentRows
                            keys: "↵"
                            keyColor: Theme.surfaceRaisedHover
                        }
                    }
                }
            }
        }

        // The teach line: the query text of what has the focus, so a click teaches the typing.
        Rectangle {
            visible: control.teachCode !== ""
            Layout.fillWidth: true
            implicitHeight: 1
            color: Theme.line
        }
        Item {
            visible: control.teachCode !== ""
            Layout.fillWidth: true
            implicitHeight: 32
            // The popover's bottom corners, square at the top.
            Rectangle {
                anchors.fill: parent
                radius: Theme.radiusLg
                color: Theme.surfaceRaisedHover
            }
            Rectangle {
                width: parent.width
                height: Theme.radiusLg
                color: Theme.surfaceRaisedHover
            }
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                spacing: 8
                Label {
                    style: Theme.text.caption
                    color: Theme.fgSubtle
                    text: control.teachLead
                }
                Label {
                    Layout.fillWidth: true
                    style: Theme.text.monoQuery
                    color: Theme.fg
                    elide: Text.ElideRight
                    text: control.teachCode
                }
            }
        }
    }

    // The menu motion when it opens; never while its content changes.
    enter: Transition {
        PopIn { target: control.background }
        PopIn { target: control.contentItem }
    }
    exit: Transition {
        PopOut { target: control.background }
        PopOut { target: control.contentItem }
    }
}
