import QtQuick
import QtTest
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// Remote images that come one after the other (a newsletter's, as the network answers them) lay
// the page out once together, not once each, and an image the page never asked for (the host
// answers every page of the thread) lays it out not at all. Before, a page with 24 images laid
// out 25 times and decoded every image each time.
Item {
    id: test
    width: 600
    height: 800
    readonly property bool busy: driver.busy
    readonly property string image: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAoAAAAFCAIAAADzBuo/AAAAEklEQVR4nGP4z8CAB+GTo7U0AEcnMc9o0FB3AAAAAElFTkSuQmCC"
    function body() {
        let s = ""
        for (let i = 0; i < 6; i++) s += "<p>Paragraph " + i + ".</p><img src='https://example.com/img" + i + ".png' width='100' height='50' style='display:block'>"
        return "<!doctype html><body style='margin:0;font:16px/22px sans-serif'>" + s + "</body>"
    }
    MailDocument { id: page; width: 600; images: true; defaultFont: Theme.text.body.font }
    property var asked: []
    property int layouts: 0
    Connections {
        target: page
        function onImageRequested(url) { test.asked.push(url.toString()) }
        function onPageMeasured(height) { test.layouts++ }
    }
    function check(ok, msg) { if (!ok) console.error("FAIL: " + msg) }
    function drawn() { return page.ops().filter(o => o.op === "image").length }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the page asks for its images", then: () => { page.listenForImages(true); page.html = test.body() } },
            { what: "the first layout, with no image yet", until: () => page.measured && test.asked.length === 6, then: () => {
                check(test.layouts === 1, "one layout: " + test.layouts)
                check(drawn() === 0, "no image drawn yet: " + drawn())
                test.layouts = 0
                // Three answers 30 ms apart, as a network gives them.
                page.supplyImage(test.asked[0], test.image)
                second.start()
            } },
            { what: "the three images are drawn after one layout", until: () => drawn() === 3, then: () => {
                check(test.layouts === 1, "the burst of three took one layout, not " + test.layouts)
                test.layouts = 0
                // An image of another page in the thread.
                page.supplyImage("https://example.com/other.png", test.image)
                foreign.start()
            } },
            { what: "a foreign image changes nothing", until: () => foreign.done, then: () => {
                check(test.layouts === 0, "a foreign image laid the page out " + test.layouts + " times")
                check(drawn() === 3, "the page still draws its three images: " + drawn())
                page.supplyImage(test.asked[3], test.image)
                page.supplyImage(test.asked[4], test.image)
                page.supplyImage(test.asked[5], test.image)
            } },
            { what: "the rest come in one layout too", until: () => drawn() === 6, then: () => {
                check(test.layouts === 1, "the last three took one layout, not " + test.layouts)
            } },
        ]
    }
    Timer { id: second; interval: 30; onTriggered: { page.supplyImage(test.asked[1], test.image); third.start() } }
    Timer { id: third; interval: 30; onTriggered: page.supplyImage(test.asked[2], test.image) }
    Timer { id: foreign; interval: 400; property bool done: false; onTriggered: done = true }
}
