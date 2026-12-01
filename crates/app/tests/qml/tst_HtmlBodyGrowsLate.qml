import QtQuick
import QtWebEngine
import Hyperbox
import "../../../ui/tests/support"

// A page that grows after its first layout (remote images that load late) grows in the reader too.
// The body once kept the height of the first layout and cut the rest of the mail: Qt WebEngine
// reported the content size only once. Tests have no network, so a block grows the page by 500 px
// after it shows: a CSS animation with a delay, a change of layout only, as an image load is.
Item {
    id: test
    width: 760
    height: 800
    readonly property bool busy: driver.busy
    readonly property string page: "<!doctype html><style>@keyframes late{to{height:500px}}"
        + ".late{height:0;animation:late 1ms 600ms forwards}</style><body style='margin:0;font:16px/22px sans-serif'>"
        + "<p>The text before the images.</p><div class='late'></div></body>"

    Component { id: profileFactory; WebEngineProfilePrototype {} }
    HtmlBody {
        id: body
        width: 700
        profile: profileFactory.createObject(test).instance()
        html: test.page
    }
    readonly property var web: find(body, i => i.contentsSize !== undefined)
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
              } },
            { what: "the body grows with the page", until: () => body.pageHeight >= test.shown + 500, then: () => {
                  test.check(body.pageHeight === test.shown + 500,
                             "the page grew 500 px, the body " + (body.pageHeight - test.shown) + " px")
                  test.check(test.web.height === body.pageHeight, "the view is as tall as the page: "
                             + test.web.height + " of " + body.pageHeight)
              } },
        ]
    }
}
