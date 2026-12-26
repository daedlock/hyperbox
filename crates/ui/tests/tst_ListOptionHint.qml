import QtQuick
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. An option with a hint in a list that is too narrow for both: the
// name is what a person looks for, so it is whole while it fits, and the hint gets the rest. The list
// still asks for the room of both.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 400
    height: 200
    readonly property string words: "Thank you for your message, I will look at it this week and write back."

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function labels(option) {
        const out = []
        function walk(item) {
            if (item.text !== undefined && item.truncated !== undefined && item.visible) out.push(item)
            for (const child of item.children) walk(child)
        }
        walk(option.contentItem)
        return out
    }
    function markedIn(item) {
        if (item instanceof MarkedLabel && item.visible && item.width > 0) return item
        for (const child of item.children) {
            const found = markedIn(child)
            if (found) return found
        }
        return null
    }

    Column {
        ListOption { id: brief; width: 272; text: "Dank"; hint: test.words }
        ListOption { id: marked; width: 272; text: "Dank"; hint: test.words; markQuery: true; query: "da" }
        ListOption { id: roomy; width: 272; text: "Dank"; hint: "Hi" }
        ListOption { id: full; width: 272; text: "The answer to a question about the delivery of the desks"; hint: test.words }
    }

    StepDriver {
        id: driver
        steps: [
            { what: "the options show", until: () => brief.height > 0 && labels(brief).length === 2, then: () => {
                  const [short, hint] = labels(brief)
                  check(short.width >= Math.floor(short.implicitWidth) && !short.truncated, "the name is whole: " + short.width + " of " + short.implicitWidth)
                  check(hint.truncated && hint.width > 150, "the hint has the rest: " + hint.width)
                  check(brief.implicitWidth > short.implicitWidth + hint.implicitWidth, "the option asks for both: " + brief.implicitWidth)
                  const found = markedIn(marked.contentItem)
                  check(found.width >= Math.floor(found.implicitWidth), "a name with marked letters too: " + found.width + " of " + found.implicitWidth)
                  const [, hi] = labels(roomy)
                  check(!hi.truncated && hi.x < 60, "a short hint stands beside the name: " + hi.x)
                  const [name] = labels(full)
                  check(name.truncated && name.x + name.width <= full.width - full.rightPadding, "a name that is too long ends in the option: " + name.width)
              } },
        ]
    }
}
