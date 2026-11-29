import QtQuick
import Hyperbox.Ui

// An image in the previewer (attachments.md P1): fit to the space (never above 100%), centered,
// with shadow-card. Zoom: zoomIn(), zoomOut(), fit(), actualSize(); Ctrl wheel and pinch zoom
// around the pointer, double-click toggles fit and 100%. Zoomed, a drag, the wheel, the touchpad
// or Ctrl arrows pan. Decoded off the GUI thread; animated GIF and WebP play.
//     PreviewImage { anchors.fill: parent; source: localCopy }
FocusScope {
    id: root

    property url source
    // GIF or WebP: it may move.
    property bool animated: false
    // 0: fit; else the scale (1 = 100%).
    property real zoom: 0
    readonly property real fitScale: image.natural.width > 0
        ? Math.min(1, width / image.natural.width, height / image.natural.height) : 1
    readonly property real scale: zoom > 0 ? zoom : fitScale
    readonly property bool zoomed: zoom > 0 && (image.natural.width * zoom > width + 0.5 || image.natural.height * zoom > height + 0.5)
    // "Fit" or the percent, for the footer.
    readonly property string zoomLabel: zoom > 0 ? qsTr("%1%").arg(Math.round(zoom * 100)) : qsTr("Fit")
    readonly property int status: image.status
    readonly property size pixels: Qt.size(image.natural.width, image.natural.height)
    // The previewer's viewer interface (PreviewPdf has the same).
    readonly property bool failed: status === Image.Error
    readonly property bool needsPassword: false
    readonly property bool wrongPassword: false
    readonly property bool tooLarge: false
    readonly property string selectedText: ""

    // Zoom steps, as image viewers: 25% … 800%.
    readonly property list<real> steps: [0.25, 0.33, 0.5, 0.67, 1, 1.5, 2, 3, 4, 6, 8]

    function setZoom(next, cx, cy) {
        next = Math.max(steps[0], Math.min(steps[steps.length - 1], next))
        // The content point under (cx, cy) stays under it.
        const px = (view.contentX + cx - image.x) / scale
        const py = (view.contentY + cy - image.y) / scale
        zoom = Math.abs(next - fitScale) < 0.001 && zoom === 0 ? 0 : next
        view.contentX = Math.max(0, Math.min(view.contentWidth - view.width, px * scale + image.x - cx))
        view.contentY = Math.max(0, Math.min(view.contentHeight - view.height, py * scale + image.y - cy))
    }
    function zoomIn() { setZoom(steps.find(s => s > scale + 0.001) ?? steps[steps.length - 1], width / 2, height / 2) }
    function zoomOut() { setZoom([...steps].reverse().find(s => s < scale - 0.001) ?? steps[0], width / 2, height / 2) }
    function fit() { zoom = 0 }
    function actualSize() { setZoom(1, width / 2, height / 2) }
    // Ctrl arrows pan a zoomed image by a tenth of the view.
    function pan(dx, dy) {
        view.contentX = Math.max(0, Math.min(view.contentWidth - view.width, view.contentX + dx * width / 10))
        view.contentY = Math.max(0, Math.min(view.contentHeight - view.height, view.contentY + dy * height / 10))
    }

    Keys.onPressed: event => {
        if (!(event.modifiers & Qt.ControlModifier) || !root.zoomed) return
        const d = { [Qt.Key_Left]: [-1, 0], [Qt.Key_Right]: [1, 0], [Qt.Key_Up]: [0, -1], [Qt.Key_Down]: [0, 1] }[event.key]
        if (!d) return
        root.pan(d[0], d[1])
        event.accepted = true
    }

    Flickable {
        id: view
        anchors.fill: parent
        clip: true
        contentWidth: Math.max(width, image.width)
        contentHeight: Math.max(height, image.height)
        boundsBehavior: Flickable.StopAtBounds
        // A drag pans only a zoomed image; fit, nothing moves.
        interactive: root.zoomed

        // shadow-card, radius-sm (.hb-qv__content--image > :first-child).
        Surface {
            x: image.x
            y: image.y
            width: image.width
            height: image.height
            visible: image.status === Image.Ready
            level: Theme.shadow.card
            radius: Theme.radiusSm
            color: "transparent"
        }
        // Stills decode on a thread (Image); GIF and WebP play (AnimatedImage).
        Loader {
            id: image
            readonly property int status: item ? item.status : Image.Null
            // The pixels of the file (Image reports them as its sourceSize once loaded).
            readonly property size natural: item && item.status === Image.Ready ? item.sourceSize : Qt.size(0, 0)
            // A modal places its content (docs/adr/0003): centered while smaller than the view.
            x: Math.max(0, (view.width - width) / 2)
            y: Math.max(0, (view.height - height) / 2)
            width: Math.round(natural.width * root.scale)
            height: Math.round(natural.height * root.scale)
            sourceComponent: root.animated ? moving : still
        }
        TapHandler {
            onDoubleTapped: eventPoint => {
                const p = root.mapFromItem(view.contentItem, eventPoint.position)
                if (root.zoom > 0) root.fit()
                else root.setZoom(1, p.x, p.y)
            }
        }
    }
    Component {
        id: still
        Image {
            asynchronous: true
            smooth: true
            mipmap: true
            source: root.source
        }
    }
    Component {
        id: moving
        AnimatedImage {
            smooth: true
            source: root.source
        }
    }
    WheelScroller {
        flickable: view
        enabled: root.zoomed
    }
    WheelHandler {
        acceptedModifiers: Qt.ControlModifier
        onWheel: event => root.setZoom(root.scale * Math.pow(1.0015, event.angleDelta.y), point.position.x, point.position.y)
    }
    PinchHandler {
        target: null
        property real base: 1
        onActiveChanged: if (active) base = root.scale
        onActiveScaleChanged: root.setZoom(base * activeScale, centroid.position.x, centroid.position.y)
    }
}
