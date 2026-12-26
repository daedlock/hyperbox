import QtQuick
import QtQuick.Pdf
import QtQuick.Shapes
import Hyperbox.Ui

// A PDF in the previewer (attachments.md P2), with Qt PDF (PDFium: no scripts, no network): the
// pages in a vertical scroll, fit (zoom 0: the whole first page in view) or at a scale, 16px apart, each with
// shadow-card. A drag selects text (Ctrl C copies it); a link shows its address on hover and a
// click asks for it (`linkActivated`): the previewer never opens it itself, and a link to a
// page of this PDF goes there. Pages render off the GUI thread.
//     PreviewPdf { anchors.fill: parent; source: localCopy; password: field.text }
FocusScope {
    id: root

    property url source
    // Tried when the PDF asks for one (S9); never stored.
    property string password
    // 0: fit to width; else the scale (1 = 100%, one PDF point per pixel).
    property real zoom: 0
    readonly property alias document: pdf
    readonly property int pageCount: pdf.pageCount
    // The page at the top of the view, from 0.
    readonly property int currentPage: Math.max(0, pages.indexAt(pages.width / 2, pages.contentY + 24))
    readonly property bool needsPassword: pdf.status === PdfDocument.Error && passwordAsked
    readonly property bool failed: pdf.status === PdfDocument.Error && !passwordAsked
    readonly property bool ready: pdf.status === PdfDocument.Ready
    property bool passwordAsked: false
    readonly property bool wrongPassword: needsPassword && password !== ""
    readonly property bool tooLarge: false
    // Fit: the whole first page in view, as the AttachmentPreview artboard shows it (P2).
    readonly property real fitScale: pdf.maxPageWidth > 0 && pageCount > 0
        ? Math.min((pages.width - 2 * margin) / pdf.maxPageWidth, (pages.height - 2 * margin) / pdf.pagePointSize(0).height) : 1
    readonly property real scale: zoom > 0 ? zoom : fitScale
    readonly property string zoomLabel: zoom > 0 ? qsTr("%1%").arg(Math.round(zoom * 100)) : qsTr("Fit")
    // The selected text of the page that has it.
    property string selectedText
    // .hb-qv__stage padding: the pages keep 24px from the stage's sides (the stage gives none).
    readonly property int margin: 24
    readonly property list<real> steps: [0.25, 0.33, 0.5, 0.67, 0.75, 1, 1.25, 1.5, 2, 3, 4]

    signal linkActivated(url link)

    function setZoom(next) {
        const top = pages.contentY / Math.max(1, pages.contentHeight)
        zoom = Math.max(steps[0], Math.min(steps[steps.length - 1], next))
        pages.forceLayout()
        pages.contentY = top * pages.contentHeight
    }
    function zoomIn() { setZoom(steps.find(s => s > scale + 0.001) ?? steps[steps.length - 1]) }
    function zoomOut() { setZoom([...steps].reverse().find(s => s < scale - 0.001) ?? steps[0]) }
    function fit() { zoom = 0 }
    function actualSize() { setZoom(1) }
    function goToPage(page) {
        pages.positionViewAtIndex(Math.max(0, Math.min(pageCount - 1, page)), ListView.Beginning)
    }
    function pageDown() { pages.contentY = Math.min(pages.contentHeight - pages.height, pages.contentY + pages.height * 0.9) }
    function pageUp() { pages.contentY = Math.max(0, pages.contentY - pages.height * 0.9) }
    function copySelection() {
        const page = pages.itemAtIndex(selectionPage)
        if (page) page.selection.copyToClipboard()
    }
    property int selectionPage: -1

    PdfDocument {
        id: pdf
        // Kept while the previewer moves to a file that is not here yet (no "Cannot open").
        Binding on source {
            when: String(root.source) !== ""
            value: root.source
            restoreMode: Binding.RestoreNone
        }
        password: root.password
        onPasswordRequired: root.passwordAsked = true
    }

    LockedPdfPages {
        id: locked
        source: root.password === "" ? "" : pdf.source
        password: root.password
    }

    ListView {
        id: pages
        anchors.fill: parent
        clip: true
        model: root.ready ? root.pageCount : 0
        spacing: 16
        topMargin: root.margin
        bottomMargin: root.margin
        // Wider than the view when zoomed: the pages pan sideways too.
        contentWidth: Math.max(width, pdf.maxPageWidth * root.scale + 2 * root.margin)
        flickableDirection: Flickable.AutoFlickIfNeeded
        boundsBehavior: Flickable.StopAtBounds
        // A drag selects text; the wheel, the touchpad and the keys scroll.
        interactive: false
        reuseItems: true
        highlightFollowsCurrentItem: false
        // A new scale or width resizes every page; ListView would keep the wrong page in view,
        // so the page that was at the top goes back to the top.
        property int topPage: 0
        onContentYChanged: if (!relayout.pending) topPage = root.currentPage
        cacheBuffer: height

        delegate: Item {
            id: pageItem
            required property int index
            readonly property size points: pdf.pagePointSize(index)
            readonly property alias selection: selection
            width: Math.max(pages.width, pages.contentWidth)
            height: Math.round(points.height * root.scale)

            Surface {
                id: paper
                anchors.horizontalCenter: parent.horizontalCenter
                width: Math.round(pageItem.points.width * root.scale)
                height: parent.height
                level: Theme.shadow.card
                radius: 0
                color: "white" // the page's own paper, content: not a theme color

                Loader {
                    anchors.fill: parent
                    sourceComponent: root.password === "" ? pageOfFile : lockedPage
                }
                // Qt PDF's image plugin opens its own copy of the file and its own document for each
                // job. PdfPageImage hands `pdf` and its file to the image reader thread, which went on
                // reading both after the previewer had closed.
                Component {
                    id: pageOfFile
                    Image {
                        source: pdf.source
                        currentFrame: pageItem.index
                        asynchronous: true
                        fillMode: Image.PreserveAspectFit
                        sourceSize.width: Math.round(paper.width * Screen.devicePixelRatio)
                    }
                }
                // The plugin takes no password. This page opens its own document too. No cache: no other
                // viewer asks for its address again.
                Component {
                    id: lockedPage
                    Image {
                        source: locked.address === "" ? "" : locked.address + pageItem.index
                        cache: false
                        asynchronous: true
                        fillMode: Image.PreserveAspectFit
                        sourceSize.width: Math.round(paper.width * Screen.devicePixelRatio)
                    }
                }
                Shape {
                    anchors.fill: parent
                    ShapePath {
                        strokeWidth: -1
                        fillColor: Theme.highlight
                        scale: Qt.size(root.scale, root.scale)
                        PathMultiline { paths: selection.geometry }
                    }
                }
                DragHandler {
                    id: drag
                    acceptedDevices: PointerDevice.Mouse | PointerDevice.Stylus
                    target: null
                    cursorShape: Qt.IBeamCursor
                    onActiveChanged: if (active) root.selectionPage = pageItem.index
                }
                PdfSelection {
                    id: selection
                    anchors.fill: parent
                    document: pdf
                    page: pageItem.index
                    renderScale: root.scale
                    from: drag.centroid.pressPosition
                    to: drag.centroid.position
                    hold: !drag.active
                    onTextChanged: if (root.selectionPage === pageItem.index) root.selectedText = text
                }
                Repeater {
                    model: PdfLinkModel {
                        document: pdf
                        page: pageItem.index
                    }
                    delegate: Item {
                        id: link
                        required property rect rectangle
                        required property url url
                        required property int page
                        x: rectangle.x * root.scale
                        y: rectangle.y * root.scale
                        width: rectangle.width * root.scale
                        height: rectangle.height * root.scale
                        HoverHandler {
                            id: linkHover
                            cursorShape: Qt.PointingHandCursor
                        }
                        TapHandler {
                            gesturePolicy: TapHandler.ReleaseWithinBounds
                            onTapped: link.page >= 0 && String(link.url) === "" ? root.goToPage(link.page) : root.linkActivated(link.url)
                        }
                        // Where a link goes, at the pointer (reading.md R6).
                        Tooltip {
                            visible: linkHover.hovered && String(link.url) !== ""
                            text: Format.link(String(link.url))
                        }
                    }
                }
            }
        }
    }
    QtObject {
        id: relayout
        property bool pending: false
        readonly property real scale: root.scale
        onScaleChanged: {
            pending = true
            Qt.callLater(() => {
                pages.positionViewAtIndex(pages.topPage, ListView.Beginning)
                if (pages.topPage === 0) pages.contentY = pages.originY - pages.topMargin
                pending = false
            })
        }
    }
    WheelScroller {
        flickable: pages
    }
}
