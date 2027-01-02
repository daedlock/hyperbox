import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// A long link in the text wraps (html.rs: `overflow-wrap: break-word`), so the page fits and keeps
// its full size: only a page that overflows the view is scaled down.
Item {
    id: test
    width: 760
    height: 600
    readonly property bool busy: driver.busy
    // A cell's minimum width includes the entire URL with break-word alone. As in html.rs,
    // allow the link to wrap when the table measures that width too.
    readonly property string url: "https://example.com/" + "a".repeat(560)
    readonly property string page: "<!doctype html><style>html{width:100%!important}body{margin:0;"
        + "overflow-wrap:break-word!important;font:16px sans-serif}table a[href]{overflow-wrap:anywhere}</style><p>Open https://example.com/"
        + "a".repeat(300) + " to confirm.</p>"
        + "<table><tr><td><a href='" + url + "'>" + url + "</a></td></tr></table>"

    HtmlBody {
        id: body
        width: 500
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
                  const web = find(body, i => i.fitScale !== undefined)
                  const text = web.ops().filter(o => o.op === "text")
                  if (!text.map(o => o.text).join("").includes(test.url))
                      console.error("FAIL: the table lost part of the link")
                  if (text.some(o => o.x + o.width > body.width + 1))
                      console.error("FAIL: the wrapped link exceeds the reader width")
                  if (web.fitScale !== 1) console.error("FAIL: a page with a long link is scaled to " + web.fitScale)
              } },
        ]
    }
}
