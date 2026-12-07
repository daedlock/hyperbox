import QtQuick
import QtTest
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// MailDocument's marks (the signature window's click-to-edit): the elements that carry the mark
// attribute are reported after each layout, each box fitted to its words or its image (a block's
// box does not take its column's width), in item coordinates at the page's scale; `markAt` gives
// the smallest box under a point, and nothing off the marks. With no mark attribute, no marks.
Item {
    id: test
    width: 600
    height: 400
    readonly property bool busy: driver.busy

    function check(ok, msg) { if (!ok) console.error("FAIL: " + msg) }
    readonly property string body: "<html><body style='margin:0;font:13px/19px sans-serif'>"
        + "<table cellpadding='0' cellspacing='0'><tr><td style='padding-right:14px'>"
        + "<img data-hb='logo' src='data:image/gif;base64,R0lGODlhAQABAAAAACw=' width='44' height='44'></td>"
        + "<td><div data-hb='name' style='font-weight:600'>Lina Haddad</div>"
        + "<div data-hb='role'><span>Head of Design</span> · <span>Acme</span></div>"
        + "<div>Not a field</div></td></tr></table></body></html>"
    function mark(name) { return page.marks.find(m => m.name === name) }

    MailDocument {
        id: page
        width: 500
        height: implicitHeight
        html: test.body
        markAttribute: "data-hb"
    }
    MailDocument {
        id: plain
        width: 500
        height: implicitHeight
        y: 200
        html: test.body
    }

    StepDriver {
        id: driver
        windows: [test.Window.window]
        steps: [
            { what: "laid out", until: () => page.measured && page.marks.length > 0 && plain.measured,
              then: () => {
                  check(page.marks.map(m => m.name).join(",") === "logo,name,role", "the marks in document order: " + page.marks.map(m => m.name))
                  const logo = test.mark("logo"), name = test.mark("name"), role = test.mark("role")
                  check(Math.abs(logo.width - 44) < 1 && Math.abs(logo.height - 44) < 1, "the logo's box is the image: " + JSON.stringify(logo))
                  check(name.x > logo.x + logo.width, "the name is right of the logo")
                  const words = page.probe("Lina Haddad")
                  check(Math.abs(name.width - words.width) < 2, "the name's box fits its words, not the column: " + name.width + " vs " + words.width)
                  check(role.y >= name.y + name.height - 1, "the role is under the name")
                  check(page.markAt(name.x + 2, name.y + name.height / 2) === "name", "a point on the name")
                  check(page.markAt(logo.x + 22, logo.y + 22) === "logo", "a point on the logo")
                  check(page.markAt(name.x + name.width + 60, name.y + 2) === "", "a point off the marks")
                  check(page.markAt(name.x - 3, name.y + 2, 4) === "name", "slop reaches the name")
                  check(plain.marks.length === 0, "no mark attribute, no marks")
                  page.width = 200
              } },
            // A narrower page: the boxes follow the new layout.
            { what: "laid out again", until: () => page.layoutWidth === 200,
              then: () => check(test.mark("name").x + test.mark("name").width <= 200 + 1, "the marks follow the new width") },
        ]
    }
}
