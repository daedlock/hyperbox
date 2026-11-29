import QtQuick
import QtWebEngine
import Hyperbox
import "../../../ui/tests/support"

// HB-156: a page wider than the reader (a 900 px newsletter in a 600 px card) is scaled
// down to fit: never cut at the right edge, also after a theme change and "Show images" (new
// documents). A wider reader shows it at full size again.
Item {
    id: test
    readonly property bool busy: driver.busy
    // As html::document gives crates/app/tests/fixtures/mail/wide-newsletter.html.
    readonly property string page: "<!DOCTYPE html><style>html{width:100vw!important;height:max-content!important;"
        + "box-sizing:border-box;margin:0}body{height:auto;margin:0}</style>"
        + "<table width=900 cellpadding=0 cellspacing=0 bgcolor=#ffffff><tr>"
        + "<td width=300 style='padding:24px;font:16px/24px sans-serif'>Example Weekly</td>"
        + "<td width=300 style='padding:24px;font:16px/24px sans-serif'>Three new trails opened.</td>"
        + "<td width=300 style='padding:24px;font:16px/24px sans-serif'>Read more</td></tr></table>"
    Component { id: profileFactory; WebEngineProfilePrototype {} }
    readonly property var profile: profileFactory.createObject(test).instance()

    HtmlBody {
        id: body
        width: 600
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
    function fitted(web, when) {
        if (web.contentsSize.width > body.width + 1)
            console.error("FAIL:", when, "a 900 px page is cut in a 600 px reader:", web.contentsSize.width, "px wide")
        if (Math.abs(web.zoomFactor - 600 / 900) > 0.02)
            console.error("FAIL:", when, "the page scale is", web.zoomFactor, "not", 600 / 900)
        if (body.pageHeight <= 1 || body.pageHeight > 200)
            console.error("FAIL:", when, "the scaled page measured", body.pageHeight, "px tall")
    }
    // One more 800 ms tick with the page measured, so that the page settles before a check.
    // After a new document, two of them: the check runs at least 1600 ms after it is measured.
    // Before that, Chromium can still give sizes from the old scale.
    readonly property var measured: ({ until: () => body.ready })
    StepDriver {
        id: driver
        interval: 800
        // The deadline below limits the whole test.
        timeout: 14000
        steps: [
            test.measured,
            { what: "first paint", until: () => body.ready,
              then: () => {
                  test.fitted(test.webView(body), "first paint:")
                  // A theme change loads a new document.
                  body.html = test.page + "<!-- theme -->"
              } },
            test.measured,
            test.measured,
            { what: "after a theme change", until: () => body.ready,
              then: () => {
                  test.fitted(test.webView(body), "after a theme change:")
                  // "Show images": images allowed and a new document.
                  body.images = true
                  body.html = test.page + "<!-- images -->"
              } },
            test.measured,
            test.measured,
            { what: "after Show images", until: () => body.ready,
              then: () => {
                  test.fitted(test.webView(body), "after Show images:")
                  body.width = 1000
              } },
            test.measured,
            test.measured,
            { what: "a 1000 px reader", until: () => body.ready,
              then: () => {
                  const web = test.webView(body)
                  if (web.zoomFactor !== 1)
                      console.error("FAIL: in a 1000 px reader the page keeps the scale", web.zoomFactor)
                  if (web.contentsSize.width > body.width + 1)
                      console.error("FAIL: the page is cut at 1000 px:", web.contentsSize.width)
              } },
        ]
    }
    Timer {
        running: test.busy
        interval: 14000
        onTriggered: driver.fail("the HTML body did not finish measuring")
    }
}
