import QtQuick
import QtTest
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// A page that goes deletes its image textures. The cleanup in `releaseResources` never ran for a
// page deleted in its window (the base class's destructor calls it, after the page's own class
// is gone), so every card's and shelf page's textures stayed in the GPU driver for good.
Item {
    id: test
    width: 600
    height: 800
    readonly property bool busy: driver.busy
    readonly property string image: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAoAAAAFCAIAAADzBuo/AAAAEklEQVR4nGP4z8CAB+GTo7U0AEcnMc9o0FB3AAAAAElFTkSuQmCC"
    readonly property string html: "<!doctype html><body style='margin:0'><img src='" + image + "' width='100' height='50'>"
        + "<img src='" + image + "' width='80' height='40' style='border-radius:8px'></body>"
    Component {
        id: pageComponent
        MailDocument { width: 600; defaultFont: Theme.text.body.font }
    }
    property var page: null
    property int before: 0
    function drawn() { return page.ops().filter(o => o.op === "image").length }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "a page with two images", then: () => {
                test.page = pageComponent.createObject(test)
                test.before = test.page.liveTextures()
                test.page.html = test.html
            } },
            { what: "its textures are made", until: () => test.page.measured && test.page.syncs > 0, then: () => {
                if (test.drawn() !== 2) driver.fail("the page draws its two images: " + test.drawn())
                if (test.page.liveTextures() !== test.before + 2)
                    driver.fail("two textures: " + (test.page.liveTextures() - test.before))
                test.page.destroy()
                test.page = null
            } },
            { what: "the page goes, and so do its textures", until: () => probe.liveTextures() === test.before },
        ]
    }
    // Reads the count after the page went (it is the same for every page).
    MailDocument { id: probe; width: 0 }
}
