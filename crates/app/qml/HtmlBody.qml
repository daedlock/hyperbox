import QtQuick
import QtWebEngine
import Hyperbox.Ui

// The HTML body of one open message (docs/adr/0007): a locked-down web view as tall as its page.
// The reader scrolls; the page never does. The view exists only while the card is near the
// screen (`near`); otherwise the body keeps its last measured height (`knownHeight`), so the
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
    onRequestChanged: {
        renderFailed = false
        fallbackReady = false
        fallbackText = ""
        // Drop the previous document immediately when image permission changes.
        rendered = request ? reader.html(messageId, images, pageLook, themed) : ""
        requestFallback()
    }
    // Read the native plain-text alternative only when preparing or loading the page fails.
    property string fallbackText
    property bool fallbackReady: false
    readonly property bool usingText: renderFailed || (view.item?.failed ?? false)
    onUsingTextChanged: requestFallback()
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
    // One profile for every view: off the record, so nothing reaches the disk.
    property WebEngineProfile profile

    // The page has loaded and has its height.
    readonly property bool ready: usingText ? (!reader || fallbackReady) : (view.item !== null && view.item.measured)
    // The height of the page as last measured here.
    property real pageHeight: 0

    // The link under the pointer, empty when none.
    property url hoveredLink

    signal measured(real height)
    // `page`: the page's part of the menu, { text: the selection, link: the link under the pointer,
    // selectAll() }.
    signal contextRequested(Item anchor, real x, real y, var page)
    // A link the user clicked, for the desktop's browser.
    signal linkActivated(url link)
    // A key the page did not use (Space, PageDown, …: the page never scrolls), for the reader.
    signal readingKey(var event)

    implicitHeight: pageHeight > 0 ? pageHeight : knownHeight > 0 ? knownHeight : loading.implicitHeight
    // Taller pages are cut here (`frame`): the view draws into one GPU texture, and 16384 px is the
    // largest size every desktop GPU supports.
    readonly property int maxHeight: 16384
    // The smallest scale for a page wider than the view: Chromium's own limit. A wide page is never
    // cut (owner): a 900 px newsletter in a 384 px card shows at 0.43.
    readonly property real minZoom: 0.25
    // The card animates changes in the measured body height. Reserve the placeholder
    // geometry immediately so the first visible frame uses the final inset.
    Skeleton {
        id: loading
        objectName: "bodyLoadingStatus"
        anchors { left: parent.left; right: parent.right; top: parent.top }
        pending: root.near && !root.ready
        delay: 250
        color: Theme.surfaceCardPressed
        lines: [92, 100, 64]
        label: root.bytes > 0 ? qsTr("Loading message · %1").arg(Format.size(root.bytes)) : qsTr("Loading message")
    }

    Loader {
        anchors { left: parent.left; right: parent.right; top: parent.top }
        active: root.usingText && root.ready
        sourceComponent: Label {
            style: Theme.text.body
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

        Loader {
            id: view
            anchors { left: parent.left; right: parent.right; top: parent.top }
            // Chromium gives the keys it does not use to the view's parent: this Loader.
            Keys.onPressed: event => root.readingKey(event)
            // Without a profile Chromium would use its default one, which keeps data on disk.
            active: root.near && root.width > 0 && root.html.length > 0 && root.profile !== null
            // A web view is heavy to make: never in the same frame as the card.
            asynchronous: true
            // A body that goes while its view is still being made (a fast thread switch) stops
            // making it; otherwise Qt warns "Object or context destroyed during incubation".
            Component.onDestruction: active = false
            // Qt WebEngine frees the page's texture when the window's scene graph stops (the window
            // is hidden or covered), and a still page sends no new frame: the next draw of the card
            // was black (owner, 2026-11-21). Hiding and showing the view makes Chromium draw it again.
            Connections {
                target: view.item ? root.Window.window : null
                function onSceneGraphAboutToStop() { view.redraw() }
                function onSceneGraphInvalidated() { view.redraw() }
            }
            function redraw() {
                visible = false
                visible = true
            }
            sourceComponent: WebEngineView {
                id: web
                Component.onDestruction: if (still.sourceItem === web) still.forget()

                property bool failed: false
                property bool measured: false
                // Chromium's page is never shorter than its view, so the view shrinks to 1 px to
                // measure the page: at the start, and when the width settles after a change.
                property bool sizing: true

                height: sizing ? 1 : root.pageHeight
                visible: !failed
                // Never fully opaque. Qt Quick draws an item above 0.999 without blending, and the
                // view's texels that Chromium has not painted yet (a new view, a page that grows or
                // measures again) are transparent: drawn without blending, they cut a hole in the
                // window, and the desktop showed through the reader (owner, 2026-12-01). Blended,
                // they show `backing`. 0.998 is not visible against it.
                opacity: measured ? 0.998 : 0
                // The page fades in over the placeholder (reading.md R4).
                Behavior on opacity {
                    enabled: !root.instant
                    OpacityAnimator {
                        duration: Theme.fade(Theme.duration.base)
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.easing.standard
                    }
                }
                profile: root.profile
                settings.javascriptEnabled: false
                settings.javascriptCanOpenWindows: false
                settings.autoLoadImages: root.images
                settings.localContentCanAccessRemoteUrls: false
                settings.localContentCanAccessFileUrls: false
                settings.pluginsEnabled: false
                settings.pdfViewerEnabled: false
                settings.webGLEnabled: false
                settings.dnsPrefetchEnabled: false
                settings.hyperlinkAuditingEnabled: false
                settings.errorPageEnabled: false
                settings.navigateOnDropEnabled: false
                settings.focusOnNavigationEnabled: false
                settings.showScrollBars: false

                backgroundColor: root.plain ? "transparent" : root.themed ? Theme.surfaceCard : "white"
                // Under the page and in its fade: what the texels Chromium has not painted show.
                Rectangle {
                    id: backing
                    z: -1
                    anchors.fill: parent
                    visible: !root.plain
                    color: web.backgroundColor
                }

                // The page loads only once the view has its width: a page laid out 0 px wide is
                // very tall and narrow, and its height would be wrong (Geary does the same).
                // The document in the view; empty until the first load.
                property string loaded
                property bool canShowLayout: false
                property bool resizedBeforeMeasure: false
                // A page can follow its view: with `100vh`, a view as tall as the page makes the
                // page taller, without end. Growth by at least the view's own last growth is checked
                // with a measure at 1 px; a page that is not taller there keeps its height, and its
                // height at this view (`echo`) is not growth.
                property real lastGrowth: Infinity
                property bool verifying: false
                property real echo: -1
                // A page wider than the view (a fixed-width newsletter in a narrow reader) is scaled
                // down until it fits: never cut, never scrolled sideways. The scale is set
                // only in a measure (after a load, and once the width settles), from the page's width
                // at full size; while the width moves, the text keeps its size (owner, 2026-11-18).
                zoomFactor: 1
                function fits() {
                    if (zoomFactor < 1) return true
                    const wide = Math.ceil(contentsSize.width)
                    if (wide <= width + 1) return true
                    zoom(Math.max(root.minZoom, width / wide))
                    return false
                }
                // Chromium's sizes can still belong to the previous scale for a few frames: after a
                // scale change, only the size that stays for `giveUp` counts.
                property bool zooming: false
                function zoom(factor) {
                    if (zoomFactor === factor) return
                    zoomFactor = factor
                    zooming = true
                    giveUp.restart()
                }
                function load() {
                    canShowLayout = loaded === ""
                    loaded = root.html
                    measured = false
                    resizedBeforeMeasure = false
                    failed = false
                    verifying = false
                    echo = -1
                    resize.stop()
                    giveUp.stop()
                    growSettle.stop()
                    still.release()
                    sizing = true
                    zooming = false
                    zoomFactor = 1
                    loadHtml(root.html, "about:blank")
                }
                // Measure the page again at 1 px, behind the still.
                function remeasure() {
                    sizing = true
                    zoom(1)
                    giveUp.restart()
                }
                Component.onCompleted: if (width > 0 && loaded !== root.html) load()
                Connections {
                    target: root
                    // A new document (images allowed, a theme change) loads like the first one: the
                    // loading box shows until the page has its height.
                    function onHtmlChanged() {
                        if (web.width > 0 && root.html !== "" && web.loaded !== root.html) web.load()
                    }
                }

                // On a fresh view, the first layout already belongs to this message. Show it
                // while images load. A replacement waits so a late size from its old page
                // cannot reveal that page. Later image layouts can grow the card.
                onContentsSizeChanged: {
                    if (zooming) {
                        giveUp.restart()
                        return
                    }
                    if (failed || !canShowLayout || contentsSize.height <= 1) return
                    if (sizing) report()
                    else if (measured) grow()
                }
                function grow() {
                    // Wider than the view: the width is still moving (Chromium's layout trails it), or
                    // images that load late made the page wider. Measure again once it settles,
                    // behind the still.
                    if (Math.ceil(contentsSize.width) > width + 1 && zoomFactor > root.minZoom) {
                        resize.restart()
                        return
                    }
                    // Images that load one after the other grow the page in steps: each step
                    // resizes the view, and Chromium draws the new part a frame later. One change
                    // for the steps of `growSettle` shows one jump, not one per image.
                    if (!growSettle.running) growSettle.start()
                }
                function applyGrowth() {
                    const height = Math.ceil(contentsSize.height)
                    if (height <= root.pageHeight || height === echo || root.pageHeight >= root.maxHeight) return
                    if (height - root.pageHeight >= lastGrowth) {
                        // Check at 1 px once the width settles, behind the still: a page that
                        // grows because its width moves would otherwise blink out.
                        echo = height
                        verifying = true
                        resize.restart()
                    } else {
                        lastGrowth = height - root.pageHeight
                        report()
                    }
                }
                onLoadingChanged: info => {
                    if (info.status === WebEngineView.LoadFailedStatus) {
                        // loadHtml rejects documents whose encoded data URL exceeds Chromium's limit.
                        resize.stop()
                        giveUp.stop()
                        failed = true
                    } else if (info.status === WebEngineView.LoadSucceededStatus) {
                        canShowLayout = true
                        if (contentsSize.height > 1) report()
                        else giveUp.restart() // Allow a last layout, including a genuinely empty page.
                    }
                }
                onWidthChanged: {
                    if (loaded === "" && width > 0) load()
                    else if (measured) resize.restart()
                    else if (loaded !== "") resizedBeforeMeasure = true
                }
                function report() {
                    if (sizing && !fits()) return
                    const height = Math.max(1, Math.min(Math.ceil(contentsSize.height), root.maxHeight))
                    // Not taller at 1 px: the page followed its view, so its height stands.
                    const followed = verifying && height <= root.pageHeight
                    if (sizing && !verifying) lastGrowth = Infinity
                    if (sizing && !followed) echo = -1
                    verifying = false
                    if (!followed) root.pageHeight = height
                    sizing = false
                    giveUp.stop()
                    still.release()
                    measured = true
                    // Chromium's first layout can still belong to the previous width.
                    // Schedule the usual resize measurement once the page is visible.
                    if (resizedBeforeMeasure) {
                        resizedBeforeMeasure = false
                        resize.restart()
                    }
                    if (followed) return
                    root.measured(root.pageHeight)
                }
                // After a width change the page shows at its new width at once, and a taller page
                // grows the view (`grow`). Only a shorter page needs the measure at 1 px. While it
                // runs, a still of the page covers the view, so the page never blinks out (owner,
                // 2026-11-12: some mail flashed on every resize). A page whose height did not change
                // (a fixed-width table, as GitHub sends) gives no size signal at 1 px: the view was
                // empty until `giveUp`.
                Timer {
                    id: resize
                    interval: 150
                    onTriggered: still.take()
                }
                Timer {
                    id: growSettle
                    interval: 100
                    onTriggered: if (web.measured && !web.sizing) web.applyGrowth()
                }
                // The page kept its height: no size change comes, so the last height stands.
                Timer {
                    id: giveUp
                    interval: 200
                    onTriggered: {
                        web.zooming = false
                        web.report()
                    }
                }

                // The mail never navigates: the first load is the document; a clicked link goes to
                // the desktop's browser; everything else (redirects, forms, frames) is refused.
                onNavigationRequested: request => {
                    const url = request.url.toString()
                    if (request.navigationType !== WebEngineNavigationRequest.LinkClickedNavigation
                            && request.isMainFrame && (url.startsWith("data:") || url === "about:blank")) {
                        request.accept()
                        return
                    }
                    request.reject()
                    if (request.navigationType === WebEngineNavigationRequest.LinkClickedNavigation)
                        root.linkActivated(request.url)
                }
                onLinkHovered: url => root.hoveredLink = url
                // Links with target="_blank".
                onNewWindowRequested: request => root.linkActivated(request.requestedUrl)
                // Chromium's page menu (back, reload, view source) does not belong to a mail.
                onContextMenuRequested: request => {
                    request.accepted = true
                    root.contextRequested(web, request.position.x, request.position.y, {
                        text: request.selectedText, link: request.linkUrl.toString(),
                        selectAll: () => web.triggerWebAction(WebEngineView.SelectAll) })
                }
                // The page's console (blocked loads, for one) is not the app's log.
                onJavaScriptConsoleMessage: (level, message, line, source) => {}
            }
        }

        // A still of the page over the view while it measures again after a width change. The view
        // shrinks only once the still is on screen; the still goes once the view has its height
        // and Chromium has drawn it.
        ShaderEffectSource {
            id: still
            objectName: "htmlStill"
            visible: false
            live: false
            property bool taking: false
            property int swaps: 0
            function take() {
                const web = view.item
                if (!web) return
                width = web.width
                height = web.height
                sourceItem = web
                visible = true
                scheduleUpdate()
                drop.stop()
                swaps = 0
                taking = true
                shown.restart()
            }
            // The web view can go away (the reader page hides in a compact window, the card
            // unloads): a still that keeps it as its source then crashes on the next geometry change
            // in QQuickShaderEffectSource::itemGeometryChanged. Drop it first.
            function forget() {
                shown.stop()
                drop.stop()
                taking = false
                visible = false
                sourceItem = null
            }
            Connections {
                target: view
                function onItemChanged() { if (still.sourceItem && still.sourceItem !== view.item) still.forget() }
            }
            function release() {
                taking = false
                shown.stop()
                if (visible) drop.restart()
            }
            function measure() {
                taking = false
                shown.stop()
                view.item?.remeasure()
            }
            Connections {
                target: still.taking ? root.Window.window : null
                // The first swap can be a frame that was already on its way without the still.
                function onFrameSwapped() {
                    if (++still.swaps === 2) still.measure()
                    else root.Window.window.update()
                }
            }
            // No frame comes when the window is not exposed.
            Timer {
                id: shown
                interval: 100
                onTriggered: still.measure()
            }
            Timer {
                id: drop
                interval: 100
                onTriggered: {
                    still.visible = false
                    still.sourceItem = null
                }
            }
        }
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
