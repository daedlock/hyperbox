import QtQuick
import QtTest
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// A page on the reader's shelf (no one fetches its images: `listenForImages(false)`) keeps its
// nodes and textures, which draw it at once when a card takes it back, but not its decoded images:
// a newsletter held 20 MB of them at their drawn size for every page kept. The page draws the same
// images after it comes back.
Item {
    id: test
    width: 600
    height: 800
    readonly property bool busy: driver.busy
    readonly property string image: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAoAAAAFCAIAAADzBuo/AAAAEklEQVR4nGP4z8CAB+GTo7U0AEcnMc9o0FB3AAAAAElFTkSuQmCC"
    function body() {
        let s = ""
        for (let i = 0; i < 3; i++) s += "<p>Paragraph " + i + ".</p><img src='https://example.com/img" + i + ".png' width='100' height='50' style='display:block'>"
        return "<!doctype html><body style='margin:0;font:16px/22px sans-serif'>" + s + "</body>"
    }
    MailDocument { id: page; width: 600; images: true; defaultFont: Theme.text.body.font }
    property var asked: []
    property int synced: 0
    Connections {
        target: page
        function onImageRequested(url) { test.asked.push(url.toString()) }
    }
    function check(ok, msg) { if (!ok) console.error("FAIL: " + msg) }
    function drawn() { return page.ops().filter(o => o.op === "image").length }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the page asks for its images", then: () => { page.listenForImages(true); page.html = test.body() } },
            { what: "the images come", until: () => page.measured && test.asked.length === 3, then: () => {
                test.synced = page.syncs
                for (const url of test.asked) page.supplyImage(url, test.image)
            } },
            // Once the sync has made their textures: a page shelved before that keeps its images
            // until then (the textures are made from them), and drops them in that sync.
            { what: "the page draws its three images", until: () => drawn() === 3 && page.syncs > test.synced, then: () => {
                check(page.decodedImages() === 3, "the page holds its three decoded images, got " + page.decodedImages())
                page.listenForImages(false)
                check(page.decodedImages() === 0, "a page on the shelf holds no decoded image, got " + page.decodedImages())
                check(drawn() === 3, "the page still draws its images: " + drawn())
                page.listenForImages(true)
            } },
            { what: "back in a card, the page draws the same images with no new layout", until: () => page.measured, then: () => {
                check(drawn() === 3, "the page draws its images: " + drawn())
                check(page.decodedImages() === 0, "no layout was needed: no decoded image came back, got " + page.decodedImages())
            } },
        ]
    }
}
