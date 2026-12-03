import QtQuick
import QtWebEngine
import Hyperbox.Ui

// One message's page in a locked-down web view, as tall as the page (docs/adr/0007). It holds its
// own state, so it can move: an HtmlBody shows it in a card, and a MessageStack keeps it on its
// shelf before a click (a page prepared for the message likely next) or after its card goes (a
// page of the thread you left). It loads `html` once it has its width.
WebEngineView {
    id: web

    // The document (ThreadReader.html): the mail behind its content policy.
    property string html
    // Remote images may load; the document's policy must allow them too.
    property bool images: false
    property bool themed: false
    // The plain-text page sits on the card in its colors; HTML mail has its own background.
    property bool plain: false
    // No fade-in: in a compact window the page push is the only motion.
    property bool instant: false
    // The page's last known height, 0 when not known yet.
    property real knownHeight: 0
    // Taller pages are cut: the view draws into one GPU texture, and 16384 device px is the largest
    // size every desktop GPU supports. The limit is in device px: at a desktop scale of 1.6, a view
    // 16384 px tall asked for a texture of 26215, and Chromium ended the app when the window changed
    // its width. One px less, so no rounding of the scaled height passes the limit.
    readonly property int textureLimit: 16384
    // The window's ratio, not the screen's: with a fractional desktop scale, Qt rounds the screen's
    // (1.6 gives 2) while the window and Chromium paint at 1.6.
    readonly property real pixelRatio: Window.window?.devicePixelRatio ?? Screen.devicePixelRatio
    readonly property int maxHeight: Math.floor(textureLimit / pixelRatio) - 1
    // The smallest scale for a page wider than the view: Chromium's own limit. A wide page is never
    // cut (owner): a 900 px newsletter in a 384 px card shows at 0.43.
    readonly property real minZoom: 0.25
    // The reader's text zoom (MessageStack.textZoom): the page shows at this zoom, or smaller when
    // it is wider than the view (never cut, never scrolled sideways).
    property real textZoom: 1
    onTextZoomChanged: if (measured) fit()

    // The page's height as last measured.
    property real pageHeight: 0
    property bool failed: false
    // The page has its final height and has painted at it (or `settleCap` passed): it shows.
    property bool measured: false
    // The link under the pointer, empty when none.
    property url hoveredLink

    signal pageMeasured(real height)
    // A link the user clicked, for the desktop's browser.
    signal linkClicked(url link)
    // `page`: the page's part of the menu, { text, link, selectAll() }.
    signal menuRequested(real x, real y, var page)

    // The known height until the page reports, else the window's: the first layout then paints all
    // that can show, and the page shows on its first report (a 1 px view needed a second round of
    // 33-66 ms).
    // Cut here too: a height measured or saved at a smaller ratio (another screen) can pass the limit.
    height: Math.max(1, Math.min(maxHeight, pageHeight > 0 ? pageHeight : knownHeight > 0 ? knownHeight : Window.height))
    visible: !failed
    // Never fully opaque. Qt Quick draws an item above 0.999 without blending, and the view's
    // texels that Chromium has not painted yet (a new view, a page that grows or measures again) are
    // transparent: drawn without blending, they cut a hole in the window, and the desktop showed
    // through the reader (owner, 2026-12-01). Blended, they show `backing`. 0.998 is not visible
    // against it.
    opacity: measured ? 0.998 : 0
    // The page fades in over the placeholder (reading.md R4).
    Behavior on opacity {
        enabled: !web.instant
        OpacityAnimator {
            duration: Theme.fade(Theme.duration.base)
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.easing.standard
        }
    }
    settings.javascriptEnabled: false
    settings.javascriptCanOpenWindows: false
    settings.autoLoadImages: images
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

    backgroundColor: plain ? "transparent" : themed ? Theme.surfaceCard : "white"
    // Under the page and in its fade: what the texels Chromium has not painted show.
    Rectangle {
        z: -1
        anchors.fill: parent
        visible: !web.plain
        color: web.backgroundColor
    }

    // The page measures itself. Qt WebEngine's `contentsSize` is not a measure: it came once, and a
    // page that grew later (images that load after the first layout) was cut at that height. An
    // app script (ApplicationWorld: it runs while the mail's own JavaScript is off) reports the
    // height of the root, which is the content's height (`max-content`, html.rs) at any view
    // height, so the view never shrinks to measure. It reports in the frame after a change (the
    // page fades in over its backing, so a frame painted in that time never shows a hole), and it
    // says when the fonts and images are done. It reports through the title. The token is new for
    // each load: a mail's own <title>, or a late report of the page before (seen under load),
    // cannot pass for a report of this one.
    property string token
    // Injected when the document is made: Qt skipped the injection at "document ready" for a page
    // loaded while the last one was still finishing (under load). It runs once per document
    // (Chromium can keep the window for the next page), also when `onLoadingChanged` runs it again.
    readonly property string measure: `(() => {
        if (document.hyperboxMeasure) return
        document.hyperboxMeasure = true
        function start() {
            const root = document.documentElement
            // The root and the body are as tall as the content at any view height. In a page with
            // no doctype (quirks mode), a root or body of height auto stretches to the view, so the
            // page could never get shorter.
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
            // Only an image with no box yet can move the layout when it loads; one with both sizes
            // keeps its place already.
            const images = Array.from(document.images)
                .filter(image => !image.complete && image.getBoundingClientRect().height === 0)
                .map(image => new Promise(done => { image.addEventListener("load", done); image.addEventListener("error", done) }))
            // The fonts in use that are still loading (document.fonts.ready also waits for the page
            // load, images included).
            const fonts = Array.from(document.fonts).filter(font => font.status === "loading")
                .map(font => font.loaded.catch(() => null))
            Promise.all([...fonts, ...images]).then(() => { settled = true; queue() })
        }
        if (document.readyState === "loading") addEventListener("DOMContentLoaded", start, { once: true })
        else start()
    })()`
    // The document in the view; empty until the first load. The page loads only once the view has
    // its width: a page laid out 0 px wide is very tall and narrow (Geary does the same).
    property string loaded
    // The last report: the view height it painted at (CSS px), and whether the fonts and images are
    // done.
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
        loaded = html
        measured = false
        reported = false
        settled = false
        failed = false
        viewport = 0
        needed = 0
        zoomFactor = textZoom
        settleCap.stop()
        silent.stop()
        refit.stop()
        loadHtml(html, "about:blank")
    }
    // A new document (images allowed, a theme change) loads like the first one.
    onHtmlChanged: if (width > 0 && html !== "" && loaded !== html) load()
    onWidthChanged: {
        if (loaded === "" && width > 0 && html !== "") load()
        else if (measured) refit.restart()
    }
    Component.onCompleted: if (width > 0 && html !== "" && loaded !== html) load()

    onTitleChanged: {
        const part = title.split(":")
        if (part.length === 8 && part[0] === "hb" && part[1] === token)
            report(Number(part[2]), Number(part[3]), Number(part[4]), Number(part[5]), Number(part[6]), part[7] === "1")
    }
    // In CSS px at the page's scale (`ratio`: the window's ratio times the zoom): the content's
    // height and width, and the view's width and height this layout painted at.
    function report(contentHeight, wide, innerWidth, inner, ratio, done) {
        silent.stop()
        // With the screen's ratio here, every page was cut to 80% of its height at a scale of 1.6.
        const scale = ratio / pixelRatio
        const next = Math.max(1, Math.min(Math.ceil(contentHeight * scale), maxHeight))
        // A page as tall as its view (`100vh`) grows by what the view grew, without end (16384 px
        // in 5 s, once). Growth of its own (an image) comes with no view change.
        const followed = reported && inner !== viewport
            && Math.abs((next - pageHeight) - (inner - viewport) * scale) < 1
        if (!reported) settleCap.start()
        reported = true
        viewport = inner
        if (wide > innerWidth + 1) needed = wide
        settled = done
        // A page wider than the view is scaled down to fit: never cut, never scrolled sideways. The
        // scale is set before the page shows, and once the width settles; while the width moves,
        // the text keeps its size (owner, 2026-11-18).
        if (!measured && fit()) return
        if (!followed && next !== pageHeight) {
            pageHeight = next
            if (measured) pageMeasured(next)
        }
        // Shown once the fonts and images are done and the layout has painted all of the page that
        // can show (its height, at most the window's): the first frame of the page is its final one.
        if (!measured && done && inner * scale >= Math.min(next, Window.height) - 1)
            show()
    }
    function show() {
        settleCap.stop()
        measured = true
        pageMeasured(pageHeight)
    }
    function fit() {
        const want = needed > 0 ? Math.max(minZoom, Math.min(textZoom, width / needed)) : textZoom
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
    // A slow image server does not hold the page back: it shows at this time with the layout it
    // has, and later growth follows.
    Timer {
        id: settleCap
        interval: 300
        onTriggered: if (!web.measured) web.show()
    }
    // A page that loaded without a report gets its script once more (`onLoadingChanged`); one that
    // still does not report shows with its size from Chromium (never below the view's).
    Timer {
        id: silent
        interval: 500
        onTriggered: {
            web.pageHeight = Math.max(1, Math.min(Math.ceil(web.contentsSize.height), web.maxHeight))
            web.show()
        }
    }
    Timer {
        id: refit
        interval: 150
        onTriggered: web.fit()
    }

    // The mail never navigates: the first load is the document; a clicked link goes to the
    // desktop's browser; everything else (redirects, forms, frames) is refused.
    onNavigationRequested: request => {
        const url = request.url.toString()
        if (request.navigationType !== WebEngineNavigationRequest.LinkClickedNavigation
                && request.isMainFrame && (url.startsWith("data:") || url === "about:blank")) {
            request.accept()
            return
        }
        request.reject()
        if (request.navigationType === WebEngineNavigationRequest.LinkClickedNavigation)
            web.linkClicked(request.url)
    }
    onLinkHovered: url => web.hoveredLink = url
    // Links with target="_blank".
    onNewWindowRequested: request => web.linkClicked(request.requestedUrl)
    // Chromium's page menu (back, reload, view source) does not belong to a mail.
    onContextMenuRequested: request => {
        request.accepted = true
        web.menuRequested(request.position.x, request.position.y, {
            text: request.selectedText, link: request.linkUrl.toString(),
            selectAll: () => web.triggerWebAction(WebEngineView.SelectAll) })
    }
    // The page's console (blocked loads, for one) is not the app's log.
    onJavaScriptConsoleMessage: (level, message, line, source) => {}
}
