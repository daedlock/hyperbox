import QtQuick
import QtWebEngine
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A live window resize (a few pixels every frame) changes only the layout: the text keeps its
// size and the page never blinks out (owner, 2026-11-18). A page that follows the reader stays at
// full size; a 900 px newsletter keeps one scale while the width moves and fits again after.
Item {
    id: test
    width: 1100
    height: 800
    readonly property bool busy: driver.busy
    readonly property string flowing: "<!doctype html><style>html{width:100vw!important;height:max-content!important}</style>"
        + "<body style='margin:0;background:#fff;font:15px/22px sans-serif'>"
        + Array(8).fill("<p>Hi Sam, the trail opens on Saturday. Bring water, a hat and good shoes; "
            + "the last part is steep and there is no shade after the bridge.</p>").join("")
        + "</body>"
    readonly property string wide: "<!doctype html><style>html{width:100vw!important;height:max-content!important}</style>"
        + "<body style='margin:0'><table width=900 cellpadding=0 cellspacing=0 bgcolor=#ffffff><tr>"
        + "<td width=300 style='padding:24px;font:16px/24px sans-serif'>Example Weekly</td>"
        + "<td width=300 style='padding:24px;font:16px/24px sans-serif'>Three new trails opened.</td>"
        + "<td width=300 style='padding:24px;font:16px/24px sans-serif'>Read more</td></tr></table></body>"

    Component { id: profileFactory; WebEngineProfilePrototype {} }
    readonly property var profile: profileFactory.createObject(test).instance()
    HtmlBody { id: flowingBody; width: 900; profile: test.profile; html: test.flowing }
    HtmlBody { id: wideBody; y: 400; width: 1000; profile: test.profile; html: test.wide }

    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        return null
    }
    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }
    readonly property var flowingWeb: find(flowingBody, i => i.contentsSize !== undefined)
    readonly property var wideWeb: find(wideBody, i => i.contentsSize !== undefined)

    // While the width moves: the flowing page is never scaled, the wide page keeps one scale,
    // and each view is as tall as its body or its still covers it.
    property bool moving: false
    property int frames: 0
    property real flowingZoom: 1
    property var wideZooms: ({})
    property int bareFrames: 0
    property string bare: ""
    function covered(body, web) {
        const still = find(body, i => i.objectName === "htmlStill")
        return web.height >= body.height - 1 || (still?.visible ?? false)
    }
    FrameAnimation {
        running: test.moving
        onTriggered: {
            const step = test.frames < 60 ? -6 : 6
            flowingBody.width += step
            wideBody.width += step
            test.flowingZoom = Math.min(test.flowingZoom, test.flowingWeb.zoomFactor)
            test.wideZooms[test.wideWeb.zoomFactor.toFixed(3)] = true
            for (const [body, web] of [[flowingBody, test.flowingWeb], [wideBody, test.wideWeb]]) {
                if (!test.covered(body, web)) {
                    test.bareFrames++
                    test.bare = `view ${web.height} px in a ${body.height} px body at ${body.width} px`
                }
            }
            if (++test.frames === 120) test.moving = false
        }
    }

    StepDriver {
        id: driver
        interval: 700
        timeout: 20000
        steps: [
            { what: "the pages measure", until: () => flowingBody.ready && wideBody.ready, timeout: 8000,
              then: () => {
                  // Shrink by 360 px over 60 frames, then grow back.
                  flowingBody.width = 900
                  wideBody.width = 1000
                  test.wideZooms = {}
                  test.moving = true
              } },
            { what: "the width stops moving", until: () => !test.moving,
              then: () => {
                  wideBody.width = 600
                  flowingBody.width = 540
              } },
            { what: "the pages settle at the new width" },
            { what: "the pages fit their width",
              then: () => {
                  test.check(test.flowingZoom === 1, "the flowing page scaled to " + test.flowingZoom + " while the width moved")
                  test.check(Object.keys(test.wideZooms).length === 1,
                      "the wide page changed scale while the width moved: " + Object.keys(test.wideZooms).join(", "))
                  test.check(test.bareFrames === 0, test.bareFrames + " frames showed a page cut short, last " + test.bare)
                  test.check(test.flowingWeb.zoomFactor === 1, "the flowing page settled at scale " + test.flowingWeb.zoomFactor)
                  test.check(Math.abs(test.wideWeb.zoomFactor - 600 / 900) < 0.02,
                      "the wide page settled at scale " + test.wideWeb.zoomFactor + ", not " + (600 / 900))
                  test.check(test.wideWeb.contentsSize.width <= 601, "the wide page is cut: " + test.wideWeb.contentsSize.width + " px")
              } },
        ]
    }
}
