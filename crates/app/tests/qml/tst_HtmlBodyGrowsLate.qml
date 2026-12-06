import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// A page that grows after its first layout (remote images that load late) grows in the reader too.
// The body once kept the height of the first layout and cut the rest of the mail. Tests have no
// network, so the test answers the page's image request itself, 600 ms after the page shows, with
// a 10 × 5 image that the mail shows 700 px wide: the page grows by 350 px. The image is a block:
// an inline one would sit on its line's baseline, over a strut.
Item {
    id: test
    width: 760
    height: 800
    readonly property bool busy: driver.busy
    readonly property string page: "<!doctype html><style>img{display:block;max-width:100%;height:auto}</style><body style='margin:0;font:16px/22px sans-serif'>"
        + "<p>The text before the images.</p><img src='https://example.com/late.png' width='700'></body>"
    readonly property string image: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAoAAAAFCAIAAADzBuo/AAAAEklEQVR4nGP4z8CAB+GTo7U0AEcnMc9o0FB3AAAAAElFTkSuQmCC"
    HtmlBody {
        id: body
        width: 700
        html: test.page
        images: true
    }
    property url asked
    Connections {
        target: test.web
        function onImageRequested(url) { test.asked = url }
    }
    Timer { id: late; interval: 600; onTriggered: test.web.supplyImage(test.asked, test.image) }
    readonly property var web: find(body, i => i.fitScale !== undefined)
    property real shown: 0

    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }
    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        return null
    }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the page shows", until: () => body.ready, then: () => {
                  test.shown = body.pageHeight
                  test.check(test.shown > 10 && test.shown < 100, "the short page measured " + test.shown + " px")
                  test.check(String(test.asked) === "https://example.com/late.png", "the page asked for its image: " + test.asked)
                  late.start()
              } },
            { what: "the body grows with the page", until: () => body.pageHeight >= test.shown + 300, then: () => {
                  test.check(Math.abs(body.pageHeight - (test.shown + 350)) <= 2,
                             "the page grew 350 px, the body " + (body.pageHeight - test.shown) + " px")
                  test.check(test.web.height === body.pageHeight, "the view is as tall as the page: "
                             + test.web.height + " of " + body.pageHeight)
              } },
        ]
    }
}
