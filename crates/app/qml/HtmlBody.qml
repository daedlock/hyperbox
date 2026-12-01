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

    // Until the page shows: the height it last showed at, the known height or the skeleton's. The
    // page measures before it shows, and a card that took that height first grew around an empty
    // box; it takes the new height when the page fades in.
    implicitHeight: ready ? pageHeight : shownHeight > 0 ? shownHeight : knownHeight > 0 ? knownHeight : loading.implicitHeight
    property real shownHeight: 0
    onReadyChanged: if (ready) shownHeight = pageHeight
    onPageHeightChanged: if (ready) shownHeight = pageHeight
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

                property bool failed: false
                // The page has its final height and has painted at it (or `settleCap` passed): it
                // shows.
                property bool measured: false

                // The last known height of this message until the page reports, else the window's:
                // the first layout then paints all that can show, and the page shows on its first
                // report (a 1 px view needed a second round of 33-66 ms).
                height: Math.max(1, root.pageHeight > 0 ? root.pageHeight
                    : root.knownHeight > 0 ? root.knownHeight : root.Window.height)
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
                    z: -1
                    anchors.fill: parent
                    visible: !root.plain
                    color: web.backgroundColor
                }

                // The page measures itself. Qt WebEngine's `contentsSize` is not a measure: it came
                // once, and a page that grew later (images that load after the first layout) was cut
                // at that height. An app script (ApplicationWorld: it runs while the mail's own
                // JavaScript is off) reports the height of the root, which is the content's height
                // (`max-content`, html.rs) at any view height, so the view never shrinks to measure.
                // It reports in the frame after a change (the page fades in over its backing, so a
                // frame painted in that time never shows a hole), and it says when the fonts and
                // images are done. It reports through the title. The token is new
                // for each load: a mail's own <title>, or a late report of the page before (seen
                // under load), cannot pass for a report of this one.
                property string token
                // Injected when the document is made: Qt skipped the injection at "document ready"
                // for a page loaded while the last one was still finishing (under load). It runs once
                // per document (Chromium can keep the window for the next page), also when
                // `onLoadingChanged` runs it again.
                readonly property string measure: `(() => {
                    if (document.hyperboxMeasure) return
                    document.hyperboxMeasure = true
                    function start() {
                        const root = document.documentElement
                        // The root and the body are as tall as the content at any view height. In a
                        // page with no doctype (quirks mode), a root or body of height auto stretches to
                        // the view, so the page could never get shorter.
                        for (const box of [root, document.body]) {
                            box?.style.setProperty("height", "max-content", "important")
                            box?.style.setProperty("min-height", "0", "important")
                        }
                        let settled = false, queued = false
                        function send() {
                            queued = false
                            document.title = ["hb", "${token}", Math.ceil(root.getBoundingClientRect().height),
                                root.scrollWidth, innerWidth, innerHeight, devicePixelRatio, settled ? 1 : 0].join(":")
                        }
                        function queue() {
                            if (queued) return
                            queued = true
                            requestAnimationFrame(send)
                        }
                        new ResizeObserver(queue).observe(root)
                        addEventListener("resize", queue)
                        // Only an image with no box yet can move the layout when it loads; one with
                        // both sizes keeps its place already.
                        const images = Array.from(document.images)
                            .filter(image => !image.complete && image.getBoundingClientRect().height === 0)
                            .map(image => new Promise(done => { image.addEventListener("load", done); image.addEventListener("error", done) }))
                        // The fonts in use that are still loading (document.fonts.ready also waits for
                        // the page load, images included).
                        const fonts = Array.from(document.fonts).filter(font => font.status === "loading")
                            .map(font => font.loaded.catch(() => null))
                        Promise.all([...fonts, ...images]).then(() => { settled = true; queue() })
                    }
                    if (document.readyState === "loading") addEventListener("DOMContentLoaded", start, { once: true })
                    else start()
                })()`
                Component.onCompleted: if (width > 0 && loaded !== root.html) load()
                // The document in the view; empty until the first load. The page loads only once
                // the view has its width: a page laid out 0 px wide is very tall and narrow (Geary
                // does the same).
                property string loaded
                // The last report: the view height it painted at (CSS px), and whether the fonts and
                // images are done.
                property bool reported: false
                property real viewport: 0
                property bool settled: false
                // The width a page wider than the view needs (its overflow), in CSS px; 0 when it fits.
                property real needed: 0
                function load() {
                    token = Math.random().toString(36).slice(2)
                    const script = WebEngine.script()
                    script.name = "hyperbox-measure"
                    script.worldId = WebEngineScript.ApplicationWorld
                    script.injectionPoint = WebEngineScript.DocumentCreation
                    script.sourceCode = measure
                    userScripts.clear()
                    userScripts.insert(script)
                    loaded = root.html
                    measured = false
                    reported = false
                    settled = false
                    failed = false
                    viewport = 0
                    needed = 0
                    zoomFactor = 1
                    settleCap.stop()
                    silent.stop()
                    refit.stop()
                    loadHtml(root.html, "about:blank")
                }
                Connections {
                    target: root
                    // A new document (images allowed, a theme change) loads like the first one: the
                    // loading box shows until the page has its height.
                    function onHtmlChanged() {
                        if (web.width > 0 && root.html !== "" && web.loaded !== root.html) web.load()
                    }
                }
                onTitleChanged: {
                    const part = title.split(":")
                    if (part.length === 8 && part[0] === "hb" && part[1] === token)
                        report(Number(part[2]), Number(part[3]), Number(part[4]), Number(part[5]), Number(part[6]), part[7] === "1")
                }
                // In CSS px at the page's scale (`ratio`: the screen's ratio times the zoom): the
                // content's height and width, and the view's width and height this layout painted at.
                function report(height, wide, innerWidth, inner, ratio, done) {
                    silent.stop()
                    const scale = ratio / Screen.devicePixelRatio
                    const next = Math.max(1, Math.min(Math.ceil(height * scale), root.maxHeight))
                    // A page as tall as its view (`100vh`) grows by what the view grew, without end
                    // (16384 px in 5 s, once). Growth of its own (an image) comes with no view change.
                    const followed = reported && inner !== viewport
                        && Math.abs((next - root.pageHeight) - (inner - viewport) * scale) < 1
                    if (!reported) settleCap.start()
                    reported = true
                    viewport = inner
                    if (wide > innerWidth + 1) needed = wide
                    settled = done
                    // A page wider than the view is scaled down to fit: never cut, never scrolled
                    // sideways. The scale is set before the page shows, and once the width settles;
                    // while the width moves, the text keeps its size (owner, 2026-11-18).
                    if (!measured && fit()) return
                    if (!followed && next !== root.pageHeight) {
                        root.pageHeight = next
                        if (measured) root.measured(next)
                    }
                    // Shown once the fonts and images are done and the layout has painted all of the
                    // page that can show (its height, at most the window's): the first frame of the
                    // page is its final one.
                    if (!measured && done && inner * scale >= Math.min(next, root.Window.height) - 1)
                        show()
                }
                function show() {
                    settleCap.stop()
                    measured = true
                    root.measured(root.pageHeight)
                }
                function fit() {
                    const want = needed > 0 ? Math.max(root.minZoom, Math.min(1, width / needed)) : 1
                    if (Math.abs(want - zoomFactor) < 0.005) return false
                    zoomFactor = want
                    return true
                }
                onLoadingChanged: info => {
                    if (info.status === WebEngineView.LoadFailedStatus) {
                        // loadHtml rejects documents whose encoded data URL exceeds Chromium's limit.
                        settleCap.stop()
                        failed = true
                    } else if (info.status === WebEngineView.LoadSucceededStatus && !reported) {
                        runJavaScript(measure, WebEngineScript.ApplicationWorld)
                        silent.start()
                    }
                }
                onWidthChanged: {
                    if (loaded === "" && width > 0) load()
                    else if (measured) refit.restart()
                }
                // A slow image server does not hold the page back: it shows at this time with the
                // layout it has, and later growth follows.
                Timer {
                    id: settleCap
                    interval: 300
                    onTriggered: if (!web.measured) web.show()
                }
                // A page that loaded without a report gets its script once more (`onLoadingChanged`);
                // one that still does not report shows with its size from Chromium (never below the
                // view's).
                Timer {
                    id: silent
                    interval: 500
                    onTriggered: {
                        root.pageHeight = Math.max(1, Math.min(Math.ceil(web.contentsSize.height), root.maxHeight))
                        web.show()
                    }
                }
                Timer {
                    id: refit
                    interval: 150
                    onTriggered: web.fit()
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
