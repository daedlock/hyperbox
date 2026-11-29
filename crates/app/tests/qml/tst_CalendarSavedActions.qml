import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// The demo uses the normal bridge and an isolated per-process SQLite cache.
Item {
    id: test
    readonly property bool busy: driver.busy
    property string request
    property var removedDays: []
    CalendarWeekPage { id: page; anchors.fill: parent }
    function act(event, action, scope) {
        request = page.weekModel.newEventId()
        page.weekModel.actOnEvent(event.key, event.etag, action, scope, request)
    }
    Connections {
        target: page.weekModel
        function onEventCreated(id, error, uncertain) {
            if (id !== test.request) return
            if (error) driver.fail("calendar mutation: " + error)
            test.request = ""
        }
    }
    function guest() { return page.events.find(e => e.title === "Product sync") }
    function series() { return page.events.filter(e => e.title === "Standup").sort((a,b) => a.startMs-b.startMs) }
    // A step starts when the last action has its answer and the week is read again.
    function idle() { return !test.request && !page.weekModel.loading }
    StepDriver {
        id: driver
        interval: 25
        steps: [
            { what: "the guest event and the series load", until: () => idle() && guest()?.canRespond && series().length >= 3,
              then: () => test.act(guest(),"declined","this") },
            { what: "the decline is saved", until: () => idle() && guest()?.response === "no" && guest().guests.some(g => g.isSelf && g.status === "no"),
              then: () => test.act(guest(),"accepted","this") },
            { what: "the accept is saved", until: () => idle() && guest()?.response === "yes" && guest().canRemove,
              then: () => test.act(guest(),"remove","this") },
            { what: "the guest event is removed", until: () => idle() && !guest(),
              then: () => {
                  test.removedDays = series().slice(1).map(e => e.startMs)
                  test.act(series()[1],"delete","following")
              } },
            { what: "this and the following are deleted", until: () => idle() && series().length === 1 && !test.removedDays.includes(series()[0].startMs),
              then: () => test.act(series()[0],"delete","all") },
            { what: "the whole series is deleted", until: () => idle() && !series().length },
        ]
    }
}
