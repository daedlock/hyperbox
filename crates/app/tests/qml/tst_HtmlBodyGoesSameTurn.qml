import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// A body whose host goes in the turn its need for a page changes (the reader's colors toggle:
// the card's body is made again) runs no page sync on the dead body. A Loader that turns off
// drops the body's context at once and deletes the item later, so a deferred `Qt.callLater`
// ran on it: "Property 'acquire' of object HtmlBody is not a function".
Item {
    id: test
    width: 760
    height: 800
    readonly property bool busy: driver.busy
    Loader {
        id: host
        active: true
        sourceComponent: HtmlBody { width: 700; html: "<p>Hello</p>"; near: false }
    }
    property real mark: 0
    StepDriver {
        id: driver
        steps: [
            { what: "the body is placed", until: () => !!host.item && host.item.placed, then: () => {
                  // Near and gone in one turn: the deferred sync must die with the body.
                  host.item.near = true
                  host.active = false
                  test.mark = Date.now()
              } },
            { what: "the deferred work had its turn", until: () => Date.now() - test.mark > 200 },
        ]
    }
}
