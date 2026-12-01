import QtQuick
import QtWebEngine
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A width change never reloads the page or hides it (owner, 2026-11-12: GitHub and Copilot mail
// flashed on every resize of the reader). The page is a GitHub notification: a centered table
// with a max-width, so its height stays the same at every width wider than the table.
Item {
    id: test
    width: 1100
    height: 800
    readonly property bool busy: driver.busy
    readonly property string page: "<!doctype html><style>html{width:100vw!important;height:max-content!important}</style>"
        + "<body style='margin:0;background:#fff'><table width='100%' cellpadding='0' cellspacing='0'><tr><td align='center'>"
        + "<table width='100%' style='max-width:544px;font:14px sans-serif'>"
        + "<tr><td style='padding:16px 0'><b>@octocat</b> requested your review on this pull request.</td></tr>"
        + Array(10).fill("<tr><td style='padding:8px 0;border-top:1px solid #d0d7de'>Copilot reviewed 12 out of 12 changed files in this pull request and generated 3 comments.</td></tr>").join("")
        + "<tr><td style='padding:16px 0;color:#57606a'>Reply to this email directly or view it on GitHub.</td></tr>"
        + "</table></td></tr></table></body>"

    Component { id: profileFactory; WebEngineProfilePrototype {} }
    HtmlBody {
        id: body
        width: 900
        profile: profileFactory.createObject(test).instance()
        html: test.page
    }

    readonly property var web: find(body, i => i.contentsSize !== undefined)
    readonly property var still: find(body, i => i.objectName === "htmlStill")
    property int loads: 0
    property real lowestOpacity: 1
    property int bareFrames: 0
    property string bare: ""
    Connections {
        target: test.web
        function onLoadingChanged(info) { if (info.status === WebEngineView.LoadStartedStatus) test.loads++ }
    }
    // Every frame once the page has its height: the page shows at full opacity, and the view
    // is as tall as the body, or the still covers it.
    FrameAnimation {
        running: test.watching
        onTriggered: {
            const web = test.web
            test.lowestOpacity = Math.min(test.lowestOpacity, web.opacity * (web.measured ? 1 : 0))
            const covered = web.height >= body.height - 1 || (test.still?.visible ?? false)
            if (!covered) {
                test.bareFrames++
                test.bare = `view ${web.height} px in a ${body.height} px body at ${body.width} px`
            }
        }
    }
    property bool watching: false
    property real firstHeight: 0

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

    // Wider than the table, narrower than it (taller), and back (shorter: the measure at 1 px).
    readonly property var widths: [760, 1000, 640, 300, 900]
    StepDriver {
        id: driver
        // A step without `until` runs one interval after the last: the page has time to measure.
        interval: 700
        steps: [
            { what: "the page measures", until: () => body.ready, timeout: 8000,
              then: () => {
                  test.firstHeight = body.pageHeight
                  test.loads = 0
                  test.watching = true
                  body.width = test.widths[0]
              } },
            { what: "760 px wide", then: () => body.width = test.widths[1] },
            { what: "1000 px wide", then: () => body.width = test.widths[2] },
            { what: "640 px wide", then: () => body.width = test.widths[3] },
            { what: "300 px wide",
              then: () => {
                  test.check(body.pageHeight > test.firstHeight, `at 300 px the page is taller: ${test.firstHeight} -> ${body.pageHeight}`)
                  body.width = test.widths[4]
              } },
            { what: "back at 900 px",
              then: () => {
                  test.watching = false
                  test.check(test.loads === 0, test.loads + " loads after the first")
                  test.check(test.lowestOpacity >= 0.998, "the page faded to " + test.lowestOpacity)
                  test.check(test.bareFrames === 0, test.bareFrames + " frames showed the page cut short, last " + test.bare)
                  test.check(Math.abs(body.pageHeight - test.firstHeight) <= 1, `back at 900 px the page is ${test.firstHeight} px again: ${body.pageHeight}`)
                  test.check(!(test.still?.visible ?? false), "the still is gone")
              } },
        ]
    }
}
