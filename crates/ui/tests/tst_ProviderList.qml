import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// ProviderList rows (design system ProviderList): a row with a `description` has it as a second
// line under the name, the chevron centred on both lines, a hit area of at least 44 px, and the
// name plus the description as its accessible name; a row without one stays 36 px with its meta
// on the right. A click, Enter and Space open the row's path. Also the stacked Banner: its action
// under the text, the icon on the first line.
Item {
    id: test
    width: 400
    height: 400
    readonly property bool busy: driver.busy
    property var picks: []

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, test) {
        for (const c of item.children) {
            if (test(c)) return c
            const found = find(c, test)
            if (found) return found
        }
        return null
    }

    TestEvent { id: events }

    Column {
        width: 320
        spacing: 16
        ProviderList {
            id: list
            width: 320
            label: "Other ways to connect"
            providers: [
                { key: "password", name: "App password", description: "No calendar. Needs 2-Step Verification." },
                { key: "ownapp", name: "Your own Google app", description: "No limits. About 10 minutes in Google Cloud." },
                { key: "fastmail", name: "Fastmail", meta: "App password" }
            ]
            onPicked: key => test.picks = test.picks.concat([key])
        }
        Banner {
            id: banner
            width: 320
            stacked: true
            icon: "info"
            text: "If Google shows “Access blocked”, Google does not let Hyperbox sign in to this account."
            action: "Use an app password"
        }
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the rows", until: () => list.row("ownapp") !== null && list.row("ownapp").height > 0,
              then: () => {
                  const two = list.row("password")
                  const plain = list.row("fastmail")
                  check(two.height >= 44 && two.height <= 48, "a two-line row is about 46 px, got " + two.height)
                  check(plain.height === 36, "a row without a description stays 36 px, got " + plain.height)
                  check(two.Accessible.name === "App password, No calendar. Needs 2-Step Verification.", "the name and the description, got " + two.Accessible.name)
                  const description = test.find(two, c => c.objectName === "description")
                  check(description && description.visible && description.text === "No calendar. Needs 2-Step Verification.", "the second line")
                  check(description.y > 0 && description.color === Theme.fgMuted, "under the name, muted")
                  const chevron = test.find(two, c => c.name === "chevron-right")
                  const middle = chevron.mapToItem(two, 0, 0).y + chevron.height / 2
                  check(Math.abs(middle - two.height / 2) <= 1, "the chevron is centred on both lines, got " + middle + " of " + two.height)
                  check(test.find(plain, c => c.objectName === "description").visible === false, "no second line without a description")
                  events.mouseClick(two, two.width / 2, two.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click opens the path", until: () => test.picks.length === 1,
              then: () => {
                  check(test.picks[0] === "password", "the clicked row, got " + test.picks)
                  list.row("ownapp").forceActiveFocus(Qt.TabFocusReason)
                  events.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
                  events.keyClick(Qt.Key_Up, Qt.NoModifier, -1)
                  events.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
              } },
            { what: "Enter and Space open it too; Up moves between rows", until: () => test.picks.length === 3,
              then: () => {
                  check(test.picks[1] === "ownapp" && test.picks[2] === "password", "Enter, then Up and Space, got " + test.picks)
                  const action = banner.actionItem
                  const text = test.find(banner, c => c.objectName === "text")
                  check(action.y > text.y + text.height - 1, "the stacked action is under the text")
                  check(action.x === text.x, "the action starts on the text's column, got " + action.x + " vs " + text.x)
              } },
        ]
    }
}
