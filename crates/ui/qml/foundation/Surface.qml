import QtQuick
import QtQuick.Shapes
import Hyperbox.Ui

// A rounded background with an elevation level, drawn as the CSS box-shadow tokens draw it:
// the blur layers, the sharp rings, the fill, then the inset top highlight. Children sit on the fill.
//
//     Surface { level: Theme.shadow.card; radius: Theme.radiusLg; color: Theme.surfaceCard }
Item {
    id: root

    // Theme.shadow.card or Theme.shadow.popover; null for a flat surface.
    property QtObject level: null
    property int radius: Theme.radiusLg
    property color color: Theme.surfaceCard
    default property alias content: body.data

    // CSS paints the first layer on top, so each list is drawn in reverse.
    Repeater {
        // Shadows, rings and the highlight exist once the surface shows (`shown`): hidden popups
        // (menus, the palette) hold surfaces from the start.
        model: root.shown && root.level ? root.level.layers.slice().reverse() : []
        delegate: BoxShadow {
            required property var modelData
            shadow: modelData
            radius: root.radius
        }
    }

    Rings {
        rings: root.level ? root.level.rings : []
        radius: root.radius
    }

    Rectangle {
        anchors.fill: parent
        radius: root.radius
        color: root.color
    }

    // Made the first time the surface shows, then kept, as Icon: a page that hides and shows again
    // does not build its surfaces again.
    property bool shown: false
    onVisibleChanged: if (visible) shown = true
    Component.onCompleted: if (visible) shown = true
    // inset 0 1px 0: the part of the shape that the shape moved down 1px does not cover.
    Loader {
        anchors.fill: parent
        active: root.shown && root.level !== null && root.level.highlight.a > 0
        sourceComponent: Shape {
            id: highlight

            readonly property real r: Math.min(root.radius, root.width / 2, root.height / 2)

            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeWidth: -1
                fillColor: root.level ? root.level.highlight : "transparent"
                startX: 0
                startY: highlight.r
                PathArc { x: highlight.r; y: 0; radiusX: highlight.r; radiusY: highlight.r }
                PathLine { x: root.width - highlight.r; y: 0 }
                PathArc { x: root.width; y: highlight.r; radiusX: highlight.r; radiusY: highlight.r }
                PathLine { x: root.width; y: highlight.r + 1 }
                PathArc { x: root.width - highlight.r; y: 1; radiusX: highlight.r; radiusY: highlight.r; direction: PathArc.Counterclockwise }
                PathLine { x: highlight.r; y: 1 }
                PathArc { x: 0; y: highlight.r + 1; radiusX: highlight.r; radiusY: highlight.r; direction: PathArc.Counterclockwise }
            }
        }
    }

    Item {
        id: body
        anchors.fill: parent
    }
}
