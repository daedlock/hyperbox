// env: HYPERBOX_CAPTURE_SCALE=1.6
import QtQuick
import QtWebEngine
import Hyperbox
import "../../../ui/tests/support"

// A page taller than the GPU's largest texture is cut at that size in device px. The cut was in
// logical px: at a desktop scale of 1.6, a long mail asked Chromium for a texture of 26215 px, and
// the app ended when its window changed width. This test runs at a scale of 1.6.
Item {
    id: test
    width: 760
    height: 800
    readonly property bool busy: driver.busy
    readonly property string page: "<!doctype html><body style='margin:0'>"
        + "<div style='height:40000px'>A very long mail.</div></body>"

    Component { id: profileFactory; WebEngineProfilePrototype {} }
    HtmlBody {
        id: body
        width: 700
        profile: profileFactory.createObject(test).instance()
        html: test.page
    }
    readonly property var web: find(body, i => i.contentsSize !== undefined)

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
                  const ratio = test.web.pixelRatio
                  const device = Math.ceil(test.web.height * ratio)
                  test.check(ratio > 1.5, "the test runs at a scale of 1.6, not " + ratio)
                  test.check(device <= 16384, "the view asks for a texture of " + device + " px")
                  test.check(device > 16384 - 4, "the page is cut at the limit, not before: " + device + " px")
                  test.check(body.pageHeight === test.web.height, "the body is as tall as the view: "
                             + body.pageHeight + " of " + test.web.height)
              } },
        ]
    }
}
