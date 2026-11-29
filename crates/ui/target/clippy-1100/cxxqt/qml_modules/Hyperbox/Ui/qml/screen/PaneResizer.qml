import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// The handle on a pane's right border that changes the pane's width (the ARIA window-splitter
// pattern). Drag it; with keyboard focus, Left and Right step 16 px (Shift: 64 px), Home and End go
// to the limits; Enter or a double-click resets. It sets `value`; the screen's layout keeps every
// pane within its own limits, and after each change the stored value snaps to the width on screen.
//
//     PaneResizer { value: pane.paneWidth; shownValue: pane.width; from: Theme.listWidthMin
//                   to: Theme.listWidthMax; defaultValue: Theme.listWidth; onMoved: v => pane.paneWidth = v }
T.Control {
    id: root

    // The pane's chosen width in px, and its limits.
    property real value
    property real from
    property real to
    property real defaultValue
    // The width the pane really has. Drags and steps start from it; the layout can give less than
    // `value` when the window is narrow.
    property real shownValue: value
    // Draws a state without input, for the gallery and the state matrix: hover | active | focus.
    property string forceState: ""
    readonly property int step: 16
    readonly property int bigStep: 64

    readonly property bool dragging: drag.active || tap.pressed || forceState === "active"
    readonly property bool showHover: hovered || forceState === "hover"
    readonly property bool showFocus: (visualFocus || forceState === "focus") && !dragging
    // The tooltip stays away during and right after a drag, until the pointer leaves.
    property bool tipDone: false

    signal moved(real value)

    function moveTo(v) {
        moved(Math.max(from, Math.min(to, Math.round(v))))
        settle.restart()
    }
    function reset() {
        moved(defaultValue)
        settle.restart()
    }

    // .hb-resizer: 9 px over the right border (right: -5px), full height.
    anchors { top: parent.top; bottom: parent.bottom; right: parent.right; rightMargin: -5 }
    implicitWidth: 9
    padding: 0
    hoverEnabled: true
    focusPolicy: Qt.TabFocus
    Accessible.role: Accessible.Separator
    Accessible.name: qsTr("Resize list")
    Accessible.description: qsTr("List width %1 pixels").arg(Math.round(shownValue))

    onHoveredChanged: if (!hovered) tipDone = false

    Keys.onPressed: event => {
        const step = event.modifiers & Qt.ShiftModifier ? bigStep : root.step
        switch (event.key) {
        case Qt.Key_Left: moveTo(shownValue - step); break
        case Qt.Key_Right: moveTo(shownValue + step); break
        case Qt.Key_Home: moveTo(from); break
        case Qt.Key_End: moveTo(to); break
        case Qt.Key_Return:
        case Qt.Key_Enter: reset(); break
        default: return
        }
        event.accepted = true
    }

    // After a change, store only the width the layout could show (never a wider one).
    Timer {
        id: settle
        interval: 50
        onTriggered: if (root.value > root.shownValue + 0.5) root.moved(Math.round(root.shownValue))
    }

    HoverHandler {
        id: hover
        cursorShape: Qt.SplitHCursor
    }
    TapHandler {
        id: tap
        onDoubleTapped: root.reset()
        // A click hides the tooltip too, until the pointer leaves.
        onPressedChanged: if (pressed) root.tipDone = true
    }
    DragHandler {
        id: drag
        target: null
        xAxis.enabled: true
        yAxis.enabled: false
        // Follow the pointer from the first pixels (2 px still lets a double-click reset).
        dragThreshold: 2
        cursorShape: Qt.SplitHCursor
        property real start
        onActiveChanged: {
            if (active) {
                start = root.shownValue
                root.tipDone = true
            } else {
                settle.restart()
            }
        }
        onTranslationChanged: if (active) root.moved(Math.max(root.from, Math.min(root.to, Math.round(start + translation.x))))
    }

    // .hb-resizer__line: 2 px, 3 px in. Hover: control-off. Dragging: accent. Focus: one 4 px accent
    // bar with a 2 px canvas gap.
    background: Item {
        Rectangle {
            anchors { top: parent.top; bottom: parent.bottom; left: parent.left; leftMargin: root.showFocus ? 2 : 3 }
            width: root.showFocus ? 4 : 2
            radius: width / 2
            color: root.dragging || root.showFocus ? Theme.accentSolid : root.showHover ? Theme.controlOff : "transparent"
            StateFade on color { instant: () => root.showHover || root.dragging || root.showFocus }
            // The canvas gap on the left and right only (CSS box-shadow ends with the bar's own ends,
            // which sit at the pane's top and bottom edges).
            Rectangle {
                visible: root.showFocus
                z: -1
                anchors { top: parent.top; bottom: parent.bottom; horizontalCenter: parent.horizontalCenter }
                width: parent.width + 4
                radius: width / 2
                color: Theme.pageGround
            }
        }
    }

    Tooltip {
        id: tip
        // Beside the handle, at the pointer's height (the middle for keyboard focus), frozen while shown.
        property real anchorY: root.height / 2
        onAboutToShow: anchorY = root.hovered ? hover.point.position.y : root.height / 2
        // 8 px from the visible line (it ends 5 px into the 9 px hit area).
        x: 5 + Theme.space2
        y: Math.round(anchorY - height / 2)
        visible: (root.hovered || root.visualFocus) && !root.dragging && !root.tipDone
        text: qsTr("Resize list")
        // Keys as words, as everywhere in Hyperbox (the Geist latin subset has no arrow glyphs).
        kbd: "Left Right"
    }
}
