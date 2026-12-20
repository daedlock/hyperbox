import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// A row that opens or picks something, in a card's list or a pane's list (the Booking app's
// .bk-sc, .bk-et__main, .bk-next__row, .bkl__row): an optional leading part, the title (with
// `extras` after it on its line) and a line under it, an optional trailing part and a chevron.
//     ListRow { text: qsTr("Working hours"); meta: qsTr("Mon–Fri, 9 AM – 5 PM"); onClicked: … }
//     ListRow { onCard: false; radius: Theme.radiusMd; chevron: false; selected: true; leading: [Avatar { … }] }
// In a card (`onCard`) it spans the card and takes the card's hover and pressed fills; in a pane it
// is rounded and takes the pane's fills, and `selected` the selected fill. `checkable` rows are
// check boxes for screen readers.
T.AbstractButton {
    id: control

    property string meta
    // The line under the title wraps (.bk-next__d) instead of eliding.
    property bool metaWraps: false
    property bool chevron: true
    property bool selected: false
    property bool onCard: true
    property int radius: 0
    // .bk-sc and .bk-et: 60 px; .bkl__row and .bk-next__row: 56 px; a check row: 32 px.
    property int minimumHeight: 60
    // The space between the parts: 14 px (.bk-sc), 12 (.bkl__row), 10 (a check row).
    property int gap: 14
    // .bk-sc__t: 500 14px/20px; there is no token for it.
    readonly property QtObject rowTitle: Theme.TextStyle {
        font: Qt.font({ family: Theme.fontSans, pixelSize: Theme.px(14), weight: 500 })
        lineHeight: Theme.px(20)
    }
    property QtObject titleStyle: rowTitle
    // 0: the style's line height.
    property int titleLineHeight: 0
    property color titleColor: Theme.fg
    property alias leading: lead.data
    property alias extras: extraRow.data
    property alias trailing: tail.data
    property string forceState: ""

    readonly property bool showHover: hovered || forceState === "hover"
    readonly property bool showActive: down || forceState === "active"

    implicitWidth: Math.round(implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.round(Math.max(minimumHeight, implicitContentHeight + topPadding + bottomPadding))
    leftPadding: 16
    rightPadding: 12
    topPadding: 10
    bottomPadding: 10
    hoverEnabled: true
    Accessible.role: checkable ? Accessible.CheckBox : Accessible.Button
    Accessible.name: text
    Accessible.description: meta
    Accessible.checked: checked
    Accessible.selected: selected

    // The gaps are margins, not spacing, so a trailing part with nothing shown takes no gap.
    contentItem: RowLayout {
        spacing: 0
        Item {
            id: lead
            visible: children.length > 0
            Layout.rightMargin: control.gap
            implicitWidth: childrenRect.width
            implicitHeight: childrenRect.height
        }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            spacing: 2
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Label {
                    Layout.minimumWidth: 0
                    style: control.titleStyle
                    lineHeight: control.titleLineHeight > 0 ? control.titleLineHeight : control.titleStyle.lineHeight
                    color: control.titleColor
                    elide: Text.ElideRight
                    text: control.text
                }
                Row { id: extraRow; spacing: 8; visible: children.length > 0 }
                Item { Layout.fillWidth: true }
            }
            Label {
                visible: control.meta !== ""
                Layout.fillWidth: true
                style: Theme.text.caption
                color: Theme.fgMuted
                wrapMode: control.metaWraps ? Text.WordWrap : Text.NoWrap
                elide: control.metaWraps ? Text.ElideNone : Text.ElideRight
                text: control.meta
            }
        }
        // A hidden part takes no room: a badge that only some rows show. The tail stays visible
        // (a child of a hidden item reads as hidden) and takes the width of what shows.
        Item {
            id: tail
            readonly property real shownWidth: Math.max(0, ...Array.from(children).filter(c => c.visible).map(c => c.x + c.width))
            visible: children.length > 0
            Layout.leftMargin: shownWidth > 0 ? control.gap : 0
            implicitWidth: shownWidth
            implicitHeight: childrenRect.height
        }
        Icon {
            visible: control.chevron
            Layout.leftMargin: control.gap
            name: "chevron-right"
            size: 16
            color: Theme.fgSubtle
        }
    }

    background: Rectangle {
        radius: control.radius
        color: control.onCard
            ? (control.showActive ? Theme.surfaceCardPressed : control.showHover || control.selected ? Theme.surfaceCardHover : "transparent")
            : (control.showActive ? Theme.surfacePressed : control.selected ? Theme.surfaceSelected : control.showHover ? Theme.surfaceHover : "transparent")
        StateFade on color { instant: () => control.showHover || control.showActive || control.selected }
        FocusRing {
            visible: control.visualFocus || control.forceState === "focus"
            radius: Math.max(control.radius, Theme.radiusSm)
        }
    }
}
