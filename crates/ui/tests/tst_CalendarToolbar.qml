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
        Format.locale = Qt.locale("en_US")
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

    function checkMonth(full) {
        const name = Format.locale.toString(bar.title, "MMMM")
        const month = bar.children.find(c => c.text === name)
        if (!month?.visible || month.width < Math.min(month.implicitWidth, Theme.controlSm + Theme.space4))
            driver.fail(name + " must stay visible on a narrow toolbar")
        else if (full && month.width < month.implicitWidth)
            driver.fail(name + " is cut at " + month.width + " of " + month.implicitWidth)
    }

    function checkRoom() {
        const search = bar.search
        const last = search.visible ? search : bar.children.find(c => c.objectName === "calendarViewMode")
        const right = last.mapToItem(test, last.width, 0).x
        const limit = test.width - WindowFrame.buttonsRoom - 8
        if (search.visible !== (test.width >= 1160) || (search.visible && search.width < 120))
            driver.fail("unexpected search visibility or width")
        if (!last.visible || right > limit + 0.5)
            driver.fail("the last control must fit before the window buttons: " + right + " > " + limit)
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
                Theme.textScale = 1
                test.width = 1500
                bar.title = new Date(2026, 0, 24)
            } },
            ...Array.from({length: 12}, (_, month) => ({
                what: "month " + (month + 1) + " fits in full",
                then: () => {
                    test.checkMonth(true)
                    if (month < 11) bar.title = new Date(2026, month + 1, 24)
                    else test.width = 860
                }
            })),
            { what: "a docked page without search", then: () => {
                test.checkMonth(false)
                test.checkRoom()
                Theme.textScale = 1.25
            } },
            { what: "a narrow page with large text", then: () => {
                test.checkMonth(false)
                test.checkRoom()
                test.width = 1030
            } },
            { what: "restoring the year leaves room for the view switch", then: () => {
                test.checkRoom()
            } }
        ]
    }
}
