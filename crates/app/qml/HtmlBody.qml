import QtQuick
import Hyperbox
import Hyperbox.Ui

// The HTML body of one open message (docs/adr/0007, 0022): the app's own page, as tall as its
// content. The reader scrolls; the page never does. The page exists only while the card is near
// the screen (`near`); otherwise the body keeps its last measured height (`knownHeight`), so the
// reader never changes size while it scrolls.
Item {
    id: root

    // The document to show (ThreadReader.html): the mail behind its content policy.
    property string html: rendered
    property var reader: null
    property real messageId: -1
    property string look: ""
    // How far the page runs past this item's right edge, into the card's padding. The text keeps
    // this item's width; a plain-text diff box scrolls up to the card edge (.hb-plain__diff).
    property int bleed: 0
    readonly property string pageLook: bleed > 0 ? look + ";--hb-bleed:" + bleed + "px" : look
    // No fade-in: in a compact window the page push is the only motion.
    property bool instant: false
    property bool themed: false
    property string rendered
    property bool renderFailed: false
    readonly property var request: reader && messageId >= 0 && near
        ? [messageId, reader.htmlRevision, images, pageLook, themed] : null
    // The page's inputs follow the request while there is one. With none (the card went far, or
    // its message went as the thread changed), the page keeps its document and its images on its
    // way to the shelf: a page that lost them there was of no use, and the next thread's read-ahead
    // laid the same document out again in a page of its own.
    readonly property bool pageImages: reader ? requestedImages : images
    property bool requestedImages: false
    // After the bindings of this turn: as the card's message goes, `images` and `messageId` change
    // one after the other, and the request between them would fetch the document with the wrong
    // policy. A timer, not `Qt.callLater`: a body that goes in the same turn takes it along.
    onRequestChanged: requestSettled.restart()
    Timer { id: requestSettled; interval: 0; onTriggered: root.applyRequest() }
    function applyRequest() {
        if (!request) return
        requestedImages = images
        renderFailed = false
        fallbackReady = false
        fallbackText = ""
        // Drop the previous document immediately when image permission changes.
        rendered = reader.html(messageId, images, pageLook, themed)
        requestFallback()
    }
    // Read the native plain-text alternative only when preparing or loading the page fails.
    property string fallbackText
    property bool fallbackReady: false
    readonly property bool usingText: renderFailed || (page?.failed ?? false)
    onUsingTextChanged: {
        requestFallback()
        // The usage report counts each message whose page could not be laid out once.
        if (usingText && messageId >= 0 && fallbackCounted !== messageId) {
            fallbackCounted = messageId
            Analytics.renderFallback()
        }
    }
    property real fallbackCounted: -1
    function requestFallback() {
        if (usingText && request) {
            fallbackText = reader.bodyAsText(messageId)
            fallbackReady = fallbackText.length > 0
        }
    }
    Connections {
        target: root.reader
        function onHtmlReady(message, images, look, themed, document) {
            if (!root.request || message !== root.messageId || images !== root.images
                    || look !== root.pageLook || themed !== root.themed) return
            root.rendered = document
            root.renderFailed = document.length === 0
        }
        function onTextReady(message, document) {
            if (root.usingText && root.request && message === root.messageId) {
                root.fallbackText = document
                root.fallbackReady = true
            }
        }
    }
    // Remote images may load; the document's policy must allow them too.
    property bool images: false
    // The card is within one screen of the visible part of the reader.
    property bool near: true
    // The page's last measured height for this message, 0 when not known yet.
    property real knownHeight: 0
    // The message's size in bytes, for the accessible loading status.
    property real bytes: 0
    // The page is the plain text (view::MessageView plain): it sits on the card, in its colors.
    // HTML mail has its own background (docs/adr/0015).
    property bool plain: false
    // The page pool (MessageStack: `takePage`, `givePage`): a page made before the click for this
    // exact document (prepared, or kept from the thread before) shows at once; this body's page
    // goes back to it when the card goes, so the next open of this message is instant too.
    property var pool: null

    // The page in the card, null until it is made or taken from the pool.
    property MailPage page: null
    // The reader's text zoom: its pages, and the text that stands in for a page.
    property real textZoom: 1
    // The page has loaded and has its height.
    readonly property bool ready: usingText ? (!reader || fallbackReady) : (page !== null && page.measured)
    // The height of the page as last measured here.
    property real pageHeight: 0

    // The link under the pointer, empty when none.
    property url hoveredLink

    signal measured(real height)
    // The text selected in the page, to `done` ("" when nothing is, or the page is not shown).
    function selection(done) {
        done(page && !usingText && page.measured ? page.selection() : "")
    }
    // `page`: the page's part of the menu, { text: the selection, link: the link under the pointer,
    // selectAll() }.
    signal contextRequested(Item anchor, real x, real y, var page)
    // A link the user clicked, for the desktop's browser.
    signal linkActivated(url link)
    // A key the page did not use (Space, PageDown, …: the page never scrolls), for the reader.
    signal readingKey(var event)

    // Until the page shows: the height it last showed at, the known height or the skeleton's. The
    // page measures before it shows, and a card that took that height first grew around an empty
    // box; it takes the new height when the page fades in.
    implicitHeight: ready ? pageHeight : shownHeight > 0 ? shownHeight : knownHeight > 0 ? knownHeight : loading.implicitHeight
    property real shownHeight: 0
    onReadyChanged: if (ready) shownHeight = pageHeight
    onPageHeightChanged: if (ready) shownHeight = pageHeight
    // The card animates changes in the measured body height. Reserve the placeholder
    // geometry immediately so the first visible frame uses the final inset.
    Skeleton {
        id: loading
        objectName: "bodyLoadingStatus"
        anchors { left: parent.left; right: parent.right; top: parent.top }
        pending: root.near && !root.ready
        // Only for a slow page. A page on this computer is ready in about 150 ms, inside the card's
        // open motion, and a skeleton for that time only flashed (owner, 2026-12-01). It
        // crossfades with the page.
        Behavior on opacity {
            enabled: !root.instant
            NumberAnimation { duration: Theme.fade(Theme.duration.base) }
        }
        color: Theme.surfaceCardPressed
        lines: [92, 100, 64]
        label: root.bytes > 0 ? qsTr("Loading message · %1").arg(Format.size(root.bytes)) : qsTr("Loading message")
    }

    Loader {
        anchors { left: parent.left; right: parent.right; top: parent.top }
        active: root.usingText && root.ready
        sourceComponent: Label {
            style: Theme.text.body
            font.pixelSize: Theme.text.body.font.pixelSize * root.textZoom
            lineHeight: Theme.text.body.lineHeight * root.textZoom
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            text: root.fallbackText || qsTr("This message has no readable text.")
            function measure() {
                root.pageHeight = implicitHeight
                root.measured(root.pageHeight)
            }
            onImplicitHeightChanged: measure()
            Component.onCompleted: measure()
        }
    }
    // The page's frame: this item and the `bleed` beside it.
    Item {
        id: frame
        anchors { fill: parent; rightMargin: -root.bleed }
        clip: true

        Item {
            id: holder
            anchors { left: parent.left; right: parent.right; top: parent.top }
            height: root.page?.height ?? 0
            // The page takes no keys: Space, PageDown and the rest go to the reader.
            Keys.onPressed: event => root.readingKey(event)
        }
    }

    // The page exists while the card is near the visible part of the reader and its document is in,
    // once the window has drawn a frame with this body: the layout gives it its width only then
    // (it is 200 px wide before), and a page taken from the pool or made before laid out at that
    // width, then again at the real one (a jump of 228 px for a newsletter).
    property bool placed: false
    Connections {
        target: root.placed ? null : root.Window.window
        function onFrameSwapped() { root.placed = true }
    }
    // With a reader, the page goes with the request (the card's message went); a body given its
    // document directly follows `near`.
    readonly property bool wantsPage: placed && near && (!reader || request !== null) && width > 0 && html.length > 0
    // A timer, not `Qt.callLater`: a body that goes in the same turn takes the sync along (a
    // deferred call ran on the dead body as the reader's colors toggled).
    onWantsPageChanged: pageSync.restart()
    Timer { id: pageSync; interval: 0; onTriggered: root.syncPage() }
    Component.onCompleted: syncPage()
    Component {
        id: pageComponent
        MailPage { textZoom: root.textZoom }
    }
    property var incubator: null
    function syncPage() {
        if (wantsPage && !page) acquire()
        else if (!wantsPage && page) release()
    }
    function acquire() {
        const kept = pool?.takePage(messageId, html) ?? null
        if (kept) return adopt(kept)
        if (incubator) return
        // Never in the same frame as the card. With a pool, the page is the pool's object (its
        // context and its QObject parent) and only shows in this body, so it outlives the card and
        // goes back to the shelf.
        const component = pool?.pageComponent ?? pageComponent
        const made = component.incubateObject(pool?.pageShelf ?? holder, { html, knownHeight }, Qt.Asynchronous)
        incubator = made
        if (made.status === Component.Ready) adopt(made.object)
        else made.onStatusChanged = status => { if (status === Component.Ready && incubator === made) adopt(made.object) }
    }
    function adopt(made) {
        incubator = null
        made.parent = holder
        made.width = Qt.binding(() => holder.width)
        made.html = Qt.binding(() => root.html)
        made.images = Qt.binding(() => root.pageImages)
        made.instant = Qt.binding(() => root.instant)
        made.knownHeight = Qt.binding(() => root.knownHeight)
        page = made
        // Its image requests reach this body from now on (a page from the read-ahead asked no one).
        made.listenForImages(true)
        pageHeight = made.pageHeight
        if (made.measured) measured(made.pageHeight)
        if (!wantsPage) pageSync.restart()
    }
    // The page leaves the card: to the pool when it has shown, so it opens at once next time.
    function release() {
        const gone = page
        page = null
        if (!gone) return
        if (pool && gone.measured && !gone.failed) pool.givePage(messageId, gone)
        else gone.destroy()
    }
    Component.onDestruction: {
        // A body that goes while its page is still being made stops making it.
        if (incubator) {
            const made = incubator
            incubator = null
            made.forceCompletion()
            made.object?.destroy()
        }
        release()
    }
    Connections {
        target: root.page
        function onPageHeightChanged() { root.pageHeight = root.page.pageHeight }
        function onPageMeasured(height) { root.measured(height) }
        function onLinkClicked(link) { root.linkActivated(link) }
        function onContextMenu(x, y, menu) { root.contextRequested(root.page, x, y, menu) }
        function onHoveredLinkChanged() { root.hoveredLink = root.page.hoveredLink }
        // A remote image the page may show (`images`): the reader fetches it, and the page draws it
        // when the bytes come (ThreadReader.imageReady).
        function onImageRequested(url) { if (root.reader) root.reader.fetchImage(url) }
    }
    Connections {
        target: root.reader
        function onImageReady(url, bytes) { if (root.page) root.page.supplyImage(url, bytes) }
    }

    // Where a link goes, before the click (reading.md R6). A popup at the pointer.
    HoverHandler {
        id: pointer
    }
    Tooltip {
        visible: pointer.hovered && root.hoveredLink.toString() !== ""
        text: Format.link(root.hoveredLink)
        x: Math.round(pointer.point.position.x)
        y: Math.round(pointer.point.position.y) + 20
    }
}
