import QtQuick
import QtWebEngine
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A page as tall as its view (`100vh`, or a newsletter's `height: 100% !important` on <html>)
// once grew without end: each new view height made the page taller (16384 px in 5 s). It keeps
// one height; a page that grows on its own still grows.
Item {
    id: test
    width: 700
    height: 900
    readonly property bool busy: driver.busy
    property int reports: 0
    property real settled: 0
    readonly property string fit: "<style>html{width:100vw!important;height:max-content!important;margin:0}body{height:auto}</style>"
    readonly property var pages: [
        "<!doctype html>" + fit + "<body><div style='min-height:100vh'>Hero</div><p>Footer</p></body>",
        fit + "<html style='height:100% !important'><body style='height:100% !important;margin:12px'>"
            + "<table height='100%' width='100%'><tr><td>News</td></tr></table></body></html>"
    ]
    property int page: 0

    Component { id: profileFactory; WebEngineProfilePrototype {} }
    HtmlBody {
        id: body
        width: 600
        profile: profileFactory.createObject(test).instance()
        html: test.pages[test.page] ?? ""
        onMeasured: test.reports++
    }
    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }

    // The same two steps for each of the two pages.
    readonly property var measure: [
        { what: "the page is measured", until: () => body.ready,
          // 1.5 s after the first height: a growing page is many reports and screens taller.
          then: () => test.settled = body.pageHeight },
        { what: "the page keeps its height", until: () => body.ready,
          then: () => {
              check(body.pageHeight === test.settled && test.reports <= 3,
                    "page " + test.page + " keeps its height: " + test.settled + " -> " + body.pageHeight + ", " + test.reports + " reports")
              // The view starts as tall as the window, so `100vh` is one window.
              check(body.pageHeight < test.Window.height + 120, "page " + test.page + " is about one screen of content, not " + body.pageHeight)
              if (++test.page < test.pages.length) {
                  test.reports = 0
                  test.settled = 0
              }
          } },
    ]
    StepDriver {
        id: driver
        interval: 1500
        timeout: 9000
        steps: [...test.measure, ...test.measure]
    }
}
