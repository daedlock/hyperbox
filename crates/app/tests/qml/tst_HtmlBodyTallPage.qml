// env: HYPERBOX_CAPTURE_SCALE=1.6
import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// A very long mail is never cut: the page is scene graph nodes, not one texture, so no GPU limit
// applies (a web view once cut it at 16384 device px, and at a desktop scale of 1.6 the app ended
// when its window changed width). This test runs at a scale of 1.6.
Item {
    id: test
    width: 760
    height: 800
    readonly property bool busy: driver.busy
    readonly property string page: "<!doctype html><body style='margin:0'>"
        + "<div style='height:40000px'>A very long mail.</div></body>"

    HtmlBody {
        id: body
        width: 700
        html: test.page
    }
    readonly property var web: find(body, i => i.fitScale !== undefined)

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
                  const ratio = test.web.Window.window?.devicePixelRatio ?? 1
                  test.check(ratio > 1.5, "the test runs at a scale of 1.6, not " + ratio)
                  test.check(body.pageHeight >= 40000, "the page is not cut: " + body.pageHeight + " px")
                  test.check(body.pageHeight === test.web.height, "the body is as tall as the view: "
                             + body.pageHeight + " of " + test.web.height)
              } },
        ]
    }
}
