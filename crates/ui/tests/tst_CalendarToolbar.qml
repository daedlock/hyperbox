import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui
import "support"

// A docked calendar with Windows caption buttons and one account selected (#969).
Item {
    id: test
    width: 1280 - Theme.railWidth
    height: 80
    readonly property bool busy: driver.busy

    Component.onCompleted: {
        Theme.motionScale = 0
        WindowFrame.buttonsRoom = 3 * 46
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.sidebarWidth
        CalendarToolbar {
            id: bar
            compact: false
            pageWidth: test.width
            gutter: 64
            viewMode: "week"
            title: new Date(2026, 8, 24)
            rangeStart: title
            canRefresh: true
            scopeName: "engineering.calendar.account@example.com"
        }
    }

    function checkRoom() {
        const search = bar.search
        const right = search.mapToItem(test, search.width, 0).x
        const limit = test.width - WindowFrame.buttonsRoom - 8
        if (!search.visible || search.width < 120 || right > limit + 0.5)
            driver.fail("search must fit before the window buttons: " + right + " > " + limit)
        if (!bar.scopeName) return
        const chip = bar.children.find(c => c.text === bar.scopeName)
        if (!chip?.visible || chip.width < chip.iconSize + chip.leftPadding + chip.rightPadding)
            driver.fail("the account remains clearable")
    }

    StepDriver {
        id: driver
        steps: [
            { what: "one account at the docked width", then: () => {
                test.checkRoom()
                Theme.textScale = 1.125
                bar.scopeName = "international.engineering.calendar.account@example.com"
            } },
            { what: "larger text and a longer address", then: () => {
                test.checkRoom()
                bar.scopeName = ""
            } },
            { what: "all calendars at the search breakpoint", then: () => {
                test.width = 1160
            } },
            { what: "the search still fits with no account", then: () => {
                test.checkRoom()
                bar.scopeName = "engineering.calendar.account@example.com"
                test.width = 1800
            } },
            { what: "the search field grows back", then: () => {
                test.checkRoom()
                if (bar.search.width !== 160) driver.fail("search did not recover its preferred width")
            } }
        ]
    }
}
