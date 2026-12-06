import QtQuick
import Hyperbox.Ui
import Hyperbox.Render

// One message's page, laid out and drawn by the app itself (MailDocument, docs/adr/0022), as tall
// as the page. It holds its own state, so it can move: an HtmlBody shows it in a card, and a
// MessageStack keeps it on its shelf before a click (a page prepared for the message likely next)
// or after its card goes (a page of the thread you left). It lays out `html` once it has its width.
MailDocument {
    id: page

    // The document (ThreadReader.html): the mail behind its content policy.
    // `images`: remote images may load; the document's policy must allow them too.
    property bool themed: false
    // The plain-text page sits on the card in its colors; HTML mail has its own background.
    property bool plain: false
    // No fade-in: in a compact window the page push is the only motion.
    property bool instant: false
    // The page's last known height, 0 when not known yet: the item's height until the page is
    // laid out, so the card opens at its final size.
    property real knownHeight: 0
    // A page always lays out: nothing can fail, as a web view's load could.
    readonly property bool failed: false

    // `menu`: the page's part of the menu, { text: the selection, link: the link under the
    // pointer, selectAll() }.
    signal contextMenu(real x, real y, var menu)

    height: measured ? pageHeight : knownHeight > 0 ? knownHeight : Math.max(1, Window.height)
    defaultFont: Theme.text.body.font
    viewportHeight: Window.height > 0 ? Window.height : 800
    selectionColor: Qt.alpha(Theme.accent, 0.35)

    // The page fades in over the placeholder (reading.md R4).
    opacity: measured ? 1 : 0
    Behavior on opacity {
        enabled: !page.instant
        OpacityAnimator {
            duration: Theme.fade(Theme.duration.base)
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.easing.standard
        }
    }
    // HTML mail has its own background, white when the mail sets none (as Geary and Apple Mail
    // show it); a themed page takes the card's color; plain text sits on the card.
    Rectangle {
        z: -1
        anchors.fill: parent
        visible: !page.plain
        color: page.themed ? Theme.surfaceCard : "white"
    }

    onMenuRequested: (x, y, text, link) => contextMenu(x, y, { text, link, selectAll: () => page.selectAll() })
}
