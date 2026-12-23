import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// One setting in a SettingCard: its name and a one-line description on the left, its control on
// the right, a 16 px inset line above (none on the card's first row). The control goes under the
// text when the text would get less than 260 px (160 px beside a leading item), and keeps its own
// width there.
//     SettingCard {
//         SettingRow { title: qsTr("Theme"); description: qsTr("System follows your desktop."); Segmented { … } }
//     }
// `leading` takes a 32 px item before the text (an avatar, an icon, a dot); `leadingSize` makes
// that column narrower for a plain icon (a warning). A row with
// `clickable` opens something: it shows a chevron and the card hover, inset 4 px.
// `status` puts an icon before the title: "warning" or "danger". `paused` draws the row as
// waiting for something outside Hyperbox: its text in the secondary colors (the control dims itself).
// `note` opens a full-width line under the row (an info icon and the text): its height over
// duration-push (ease-standard), its text from 60 ms; the control does not move.
// `details` takes content under the description (a list of release notes); the control then
// sits at the title's line. `tags` takes badges after the title ("Link only").
Item {
    id: root

    property string title
    property string description
    property bool clickable: false
    property bool paused: false
    // "" | warning | danger
    property string status: ""
    property string note
    // An inset line above the row: none on the card's first visible row.
    property bool divider: parent ? parent.visibleChildren[0] !== root : false
    default property alias controls: control.data
    property alias dragHandle: handleSlot.data
    property bool dragHandleVisible: false
    property bool dragActive: false
    property bool dragged: false
    // -1: drop indicator at the top edge; 1: at the bottom edge; 0: none.
    property int dropEdge: 0
    property alias leading: lead.data
    property int leadingSize: 32
    property alias details: detailsSlot.data
    property alias tags: tagsSlot.data
    readonly property alias hovered: hover.hovered
    readonly property alias titleLabel: titleLabel
    readonly property bool stacked: control.children.length > 0 && control.implicitWidth > 0
        && width - leftPad - rightPad - handleWidth - leadWidth - control.implicitWidth - 32 < minTextWidth
    // A row with a leading item names something short (an account, an event type): its text may
    // get narrower before the control goes under it.
    readonly property int minTextWidth: leadWidth > 0 ? 160 : 260

    readonly property int leftPad: root.dragHandleVisible ? 8 : 16
    readonly property int rightPad: 16
    readonly property int handleWidth: root.dragHandleVisible && handleSlot.implicitWidth > 0 ? handleSlot.implicitWidth + 6 : 0
    readonly property int leadWidth: lead.children.length > 0 ? leadingSize + 12 : 0

    signal clicked()

    Layout.fillWidth: true
    implicitWidth: leftPad + handleWidth + leadWidth + textColumn.implicitWidth + 32 + control.implicitWidth + rightPad
    implicitHeight: Math.max(64, grid.implicitHeight + 24) + noteBox.height
    activeFocusOnTab: clickable
    Accessible.role: clickable ? Accessible.Button : Accessible.Grouping
    Accessible.name: title
    Accessible.description: description
    Accessible.onPressAction: if (clickable) clicked()
    Keys.onPressed: event => {
        if (!clickable || (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)) return
        event.accepted = true
        clicked()
    }

    // The card hover, inset 4 px with radius 8, so it never touches the card's edge.
    Rectangle {
        anchors { fill: parent; margins: 4 }
        radius: Theme.radiusMd
        visible: root.clickable || root.dragged
        color: root.dragged ? Theme.surface : root.dragActive ? "transparent" : tap.pressed ? Theme.surfaceCardPressed : hover.hovered ? Theme.surfaceCardHover : "transparent"
        border.width: root.dragged ? 1 : 0
        border.color: root.dragged ? Theme.accent : "transparent"
        StateFade on color { instant: () => hover.hovered || tap.pressed || root.dragged }
        FocusRing { visible: root.activeFocus && root.clickable; radius: Theme.radiusMd }
    }
    Rectangle {
        visible: root.dropEdge !== 0
        anchors {
            left: parent.left; right: parent.right; leftMargin: 16; rightMargin: 16
            top: root.dropEdge < 0 ? parent.top : undefined
            bottom: root.dropEdge > 0 ? parent.bottom : undefined
        }
        height: 2
        radius: 1
        color: Theme.accent
    }
    HoverHandler { id: hover; enabled: root.clickable && !root.dragActive }
    TapHandler {
        id: tap
        enabled: root.clickable && !root.dragActive
        onTapped: eventPoint => {
            if (root.dragHandleVisible) {
                const p = root.mapToItem(handleSlot, eventPoint.position.x, eventPoint.position.y)
                if (p.x >= 0 && p.x <= handleSlot.width && p.y >= 0 && p.y <= handleSlot.height) return
            }
            root.clicked()
        }
    }

    Rectangle {
        visible: root.divider
        anchors { top: parent.top; left: parent.left; right: parent.right; leftMargin: 16; rightMargin: 16 }
        height: 1
        color: Theme.lineStrong
    }

    RowLayout {
        anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: root.leftPad; rightMargin: root.rightPad }
        height: root.height - noteBox.height
        spacing: 12

        RowLayout {
            id: handleSlot
            visible: root.dragHandleVisible && children.length > 0
            spacing: 0
            Layout.rightMargin: visible ? -6 : 0
            Layout.alignment: root.stacked ? Qt.AlignTop : Qt.AlignVCenter
            Layout.topMargin: root.stacked ? 4 : 0
        }

        Item {
            id: lead
            visible: children.length > 0
            Layout.preferredWidth: root.leadingSize
            Layout.preferredHeight: root.leadingSize
            // Stacked: beside the text, not between the text and the control.
            Layout.alignment: root.stacked ? Qt.AlignTop : Qt.AlignVCenter
            Layout.topMargin: root.stacked ? 4 : 0
        }

        GridLayout {
            id: grid
            Layout.fillWidth: true
            Layout.alignment: Qt.AlignVCenter
            columns: root.stacked ? 1 : 2
            columnSpacing: 32
            rowSpacing: 12

            ColumnLayout {
                id: textColumn
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                spacing: 2

                RowLayout {
                    spacing: 6
                    Layout.fillWidth: true
                    Icon {
                        visible: root.status !== ""
                        name: "alert"
                        size: 14
                        color: root.status === "danger" ? Theme.danger : Theme.warning
                    }
                    // The row title: 14/20 at 500 (the heading size at the label weight).
                    Label {
                        id: titleLabel
                        // With tags: the title at its own width (it elides when the row is short), the
                        // tags after it.
                        Layout.fillWidth: true
                        Layout.maximumWidth: tagsSlot.visible ? Math.ceil(implicitWidth) : -1
                        style: Theme.text.heading
                        font.weight: 500
                        color: root.paused ? Theme.fgMuted : Theme.fg
                        wrapMode: tagsSlot.visible ? Text.NoWrap : Text.WordWrap
                        elide: tagsSlot.visible ? Text.ElideRight : Text.ElideNone
                        text: root.title
                    }
                    RowLayout {
                        id: tagsSlot
                        visible: children.length > 0
                        spacing: 6
                    }
                    Item {
                        visible: tagsSlot.visible
                        Layout.fillWidth: true
                    }
                }
                Label {
                    Layout.fillWidth: true
                    Layout.maximumWidth: 560
                    visible: root.description !== ""
                    style: Theme.text.row
                    color: Theme.fgSubtle
                    wrapMode: Text.WordWrap
                    textFormat: Text.StyledText
                    linkColor: Theme.accent
                    text: root.description
                }
                ColumnLayout {
                    id: detailsSlot
                    visible: children.length > 0
                    Layout.fillWidth: true
                    Layout.topMargin: root.description !== "" ? 6 : 2
                    spacing: 2
                }
            }

            RowLayout {
                id: control
                Layout.alignment: (root.stacked ? Qt.AlignLeft : Qt.AlignRight) | (detailsSlot.visible ? Qt.AlignTop : Qt.AlignVCenter)
                spacing: 8
                visible: children.length > 0 || root.clickable
            }
        }

        Icon {
            visible: root.clickable
            Layout.alignment: Qt.AlignVCenter
            name: "chevron-right"
            size: 14
            color: Theme.fgSubtle
        }
    }

    // The note line: a clip that opens to the text's height.
    Item {
        id: noteBox
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom; leftMargin: root.leftPad + root.handleWidth + root.leadWidth; rightMargin: root.rightPad }
        clip: true
        height: root.note !== "" ? noteRow.implicitHeight + 12 : 0
        Behavior on height {
            NumberAnimation { duration: Theme.duration.push * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
        }
        RowLayout {
            id: noteRow
            anchors { left: parent.left; right: parent.right; top: parent.top }
            spacing: 6
            opacity: root.note !== "" ? 1 : 0
            Behavior on opacity {
                SequentialAnimation {
                    PauseAnimation { duration: 60 * Theme.motionScale }
                    NumberAnimation { duration: Theme.duration.base * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
                }
            }
            Icon { Layout.alignment: Qt.AlignTop; Layout.topMargin: 3; name: "info"; size: 12; color: Theme.fgSubtle }
            Label {
                Layout.fillWidth: true
                style: Theme.text.row
                color: Theme.fgSubtle
                wrapMode: Text.WordWrap
                text: root.note
            }
        }
    }
}
