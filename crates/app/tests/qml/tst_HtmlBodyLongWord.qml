import QtQuick
import QtWebEngine
import Hyperbox
import "../../../ui/tests/support"

// A long link in the text wraps (html.rs: `overflow-wrap: break-word`), so the page fits and keeps
// its full size: only a page that overflows the view is scaled down.
Item {
    id: test
    width: 760
    height: 600
    readonly property bool busy: driver.busy
    readonly property string page: "<!doctype html><style>html{width:100vw!important}body{margin:0;"
        + "overflow-wrap:break-word!important;font:16px sans-serif}</style><p>Open https://example.com/"
        + "a".repeat(300) + " to confirm.</p>"

    Component { id: profileFactory; WebEngineProfilePrototype {} }
    HtmlBody {
        id: body
        width: 500
        profile: profileFactory.createObject(test).instance()
        html: test.page
    }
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
                  const web = find(body, i => i.contentsSize !== undefined)
                  if (web.zoomFactor !== 1) console.error("FAIL: a page with a long link is scaled to " + web.zoomFactor)
              } },
        ]
    }
}
