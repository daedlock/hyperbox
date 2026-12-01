import QtQuick
import QtWebEngine
import Hyperbox

// Widen the pane as Chromium delivers its first, narrow layout. Both copies
// of the same message must settle at the height of the one opened wide.
Item {
    id: test
    property bool busy: true
    readonly property string page: "<!doctype html><style>body{margin:8px;font:16px/22px sans-serif}</style>"
        + "A reply that wraps across several lines. ".repeat(80)
        + "<details><summary>Show quoted text</summary>Earlier reply</details>"
    Component { id: profileFactory; WebEngineProfilePrototype {} }
    readonly property var profile: profileFactory.createObject(test).instance()

    HtmlBody {
        id: reference
        width: 1000
        profile: test.profile
        html: test.page
    }
    HtmlBody {
        id: reply
        width: 300
        profile: test.profile
        html: test.page
    }
    function webView(item) {
        if (item.contentsSize !== undefined) return item
        for (const child of item.children) {
            const web = webView(child)
            if (web) return web
        }
        return null
    }
    Connections {
        target: test.webView(reply)
        // The page's first layout is in, and it does not show yet.
        function onReportedChanged() {
            if (target.reported && !target.measured && reply.width < reference.width)
                reply.width = reference.width
        }
    }
    Timer {
        running: reference.ready && reply.ready
        interval: 1000
        onTriggered: {
            if (reply.width !== reference.width || reply.pageHeight !== reference.pageHeight)
                console.error("FAIL: a reply widened during load measured", reply.pageHeight,
                              "at width", reply.width, "instead of", reference.pageHeight)
            test.busy = false
        }
    }
    Timer {
        running: test.busy
        interval: 10000
        onTriggered: {
            console.error("FAIL: the HTML bodies did not finish measuring")
            test.busy = false
        }
    }
}
