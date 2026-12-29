import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Rows go from a list that waits for a row outside the view. The
// list goes on to make rows ahead of a scroll, and it empties with no warning (a warning fails this
// test).
Item {
    id: test
    width: 300
    height: 300
    readonly property bool busy: driver.busy
    // Takes rows away once the list waits for row 13.
    property var cut: null

    // The list shows 40 new rows. Qt makes the ones outside the view in the background, which it does
    // not do for rows that come later.
    function show(cut) {
        view.model = null
        rows.clear()
        while (rows.count < 40) rows.append({ number: rows.count })
        test.cut = cut
        view.model = rows
    }
    function cutNow() {
        cut()
        cut = null
    }
    function made() { return view.contentItem.children.filter(c => c.number !== undefined).length }

    ListModel { id: rows }
    ListView {
        id: view
        width: 300
        height: 300
        cacheBuffer: 600
        delegate: Item {
            required property int number
            width: 300
            height: 30
            // Row 12 uses up the time that Qt has in this turn. The list then asks for row 13, and
            // Qt begins with it in a later turn.
            Component.onCompleted: {
                if (!test.cut || number !== 12) return
                const end = Date.now() + 50
                while (Date.now() < end) {}
                Qt.callLater(test.cutNow)
            }
        }
    }
    LoadingRow { view: view }

    StepDriver {
        id: driver
        steps: [
            { what: "the test starts", then: () => test.show(() => rows.remove(11, 10)) },
            { what: "rows go from the middle, and the list makes the rows ahead", until: () => !test.cut && test.made() >= 25,
              then: () => test.show(() => rows.remove(9, 31)) },
            { what: "the rows at the end go", until: () => !test.cut, then: () => { view.width = 0; view.height = 0; view.model = null } },
            { what: "the list is empty", until: () => test.made() === 0 },
        ]
    }
}
