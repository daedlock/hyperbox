import QtQuick
import QtTest
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// Images answer one by one over the network, and each layout of a long newsletter holds the one
// layout thread for 100 ms or more. While some of a page's images are still on their way, the page
// waits for them (up to half a second after the first answer) before it lays out again; once all
// have answered, it lays out after a short settle. Before, a newsletter laid out four times for
// its images.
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
    Connections {
        target: page
        function onImageRequested(url) { test.asked.push(url.toString()) }
    }
    function check(ok, msg) { if (!ok) console.error("FAIL: " + msg) }
    function drawn() { return page.ops().filter(o => o.op === "image").length }
    Timer { id: pause; interval: 250 }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the page asks for its images", then: () => { page.listenForImages(true); page.html = test.body() } },
            { what: "the first layout, with no image yet", until: () => page.measured && test.asked.length === 3, then: () => {
                check(page.layouts === 1, "one layout: " + page.layouts)
                // Two of three answer; the third is still on its way.
                page.supplyImage(test.asked[0], test.image)
                page.supplyImage(test.asked[1], test.image)
                pause.start()
            } },
            { what: "a quarter second later the page still waits for the third", until: () => !pause.running, then: () => {
                check(page.layouts === 1, "no layout while an image is still on its way, got " + page.layouts)
                check(drawn() === 0, "nothing drawn yet: " + drawn())
                page.supplyImage(test.asked[2], test.image)
            } },
            { what: "the last answer brings one layout with all three", until: () => drawn() === 3, then: () => {
                check(page.layouts === 2, "the three images took one layout, got " + (page.layouts - 1))
            } },
        ]
    }
}
