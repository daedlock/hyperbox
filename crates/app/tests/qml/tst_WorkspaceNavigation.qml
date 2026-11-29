import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Exercise the real top-level window with the capture tool's isolated demo account.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var shell
    property var loader
    property var calendar
    property var mailPlace
    property var calendarPlace

    property var main
    Component { id: windowComponent; Main {} }
    Component.onCompleted: main = windowComponent.createObject(test)
    TestEvent { id: input }

    function find(item, predicate) {
        if (!item) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const found = find(child, predicate)
            if (found) return found
        }
        return null
    }
    function actionable(item) {
        if (!item?.enabled) return false
        for (let p = item; p; p = p.parent) {
            if (!p.visible || p.opacity < 0.98) return false
        }
        return true
    }
    function named(name) {
        return find(main.contentItem, item => item.objectName === name && actionable(item))
    }
    function button(text) {
        return find(main.contentItem, item => item.clicked !== undefined && item.text === text && actionable(item))
    }
    function click(item) {
        if (!item) return false
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        return true
    }
    function key(code) { input.keyClick(code, Qt.NoModifier, -1) }
    function check(ok, message) { if (!ok) throw Error(message) }
    function mailLocation() { return [shell.scope, shell.mailbox, shell.folder, shell.currentThread, shell.page].join("|") }
    function calendarLocation() { return [calendar.viewMode, calendar.viewDate.getTime(), calendar.scope].join("|") }

    StepDriver {
        id: driver
        windows: test.main ? [test.main] : []
        interval: 35
        timeout: 3325
        steps: [
            { what: "mail starts", until: () => {
                main.width = 1460
                main.height = 850
                test.shell = find(main.contentItem, item => item.item?.listPane)?.item
                test.loader = find(main.contentItem, item => item.objectName === "calendarLoader")
                if (!shell?.mailboxChosen || !loader || shell.currentThread < 0 || !shell.nav.accounts.length) return false
                return true
            }, then: () => {
                check(!loader.active && !loader.item, "calendar loaded during mail startup")
                Theme.motionScale = 0
                shell.sidebarExpanded = true
                shell.go(shell.nav.accounts[0].id, "inbox", "")
            }},
            { what: "collapse the mail sidebar", until: () => {
                if (shell.scope < 0 || shell.currentThread < 0 || !button("Collapse sidebar")) return false
                return true
            }, then: () => {
                test.mailPlace = mailLocation()
                click(button("Collapse sidebar"))
            }},
            { what: "select Calendar", until: () => {
                if (shell.sidebarExpanded || !button("Expand sidebar")) return false
                return named("railCalendar") !== null
            }, then: () => click(named("railCalendar")) },
            { what: "set the calendar location", until: () => {
                if (!main.calendarOpen || !loader.item?.week?.startDate) return false
                test.calendar = loader.item
                if (!button("Expand sidebar")) return false
                return true
            }, then: () => {
                // The rail stays; the calendar panel is closed as the mail panel was.
                check(!find(calendar, item => item.objectName === "calendarWeekSidebar" && actionable(item)), "Calendar did not inherit Mail's collapsed sidebar")
                calendar.changeView("month")
                calendar.stepRange(1)
            }},
            { what: "return to Mail", until: () => {
                if (calendar.viewMode !== "month" || !calendar.week.startDate) return false
                return named("railMail") !== null
            }, then: () => {
                test.calendarPlace = calendarLocation()
                click(named("railMail"))
            }},
            { what: "visit Calendar again", until: () => {
                if (main.calendarOpen || !shell.visible || !named("railCalendar")) return false
                return true
            }, then: () => {
                check(mailLocation() === mailPlace, "switch changed mailbox or thread")
                click(named("railCalendar"))
            }},
            { what: "open Settings", until: () => {
                if (!main.calendarOpen || !named("workspaceSettings")) return false
                return true
            }, then: () => {
                check(loader.item === calendar && calendarLocation() === calendarPlace, "calendar cache, date, view or scope lost")
                click(named("workspaceSettings"))
            }},
            { what: "close Settings", until: () => main.settingsOpen, then: () => key(Qt.Key_Escape) },
            { what: "reopen Settings by keyboard", until: () => {
                const settings = named("workspaceSettings")
                if (main.settingsOpen || !settings?.activeFocus) return false
                return true
            }, then: () => {
                const settings = named("workspaceSettings")
                check(!settings.visualFocus, "mouse-opened Settings restored a keyboard focus ring")
                key(Qt.Key_Tab)
                key(Qt.Key_Backtab)
                check(settings.visualFocus, "Tab navigation did not return keyboard focus to Settings")
                key(Qt.Key_Space)
            }},
            { what: "close Settings again", until: () => main.settingsOpen, then: () => key(Qt.Key_Escape) },
            { what: "make the window narrow for the drawer", until: () => {
                const settings = named("workspaceSettings")
                if (main.settingsOpen || !settings?.activeFocus) return false
                return true
            }, then: () => {
                check(named("workspaceSettings").visualFocus, "keyboard-opened Settings lost its focus ring")
                main.width = 1000
            }},
            { what: "open the drawer", until: () => {
                if (calendar.docked || calendar.compact || !button("Expand sidebar")) return false
                return true
            }, then: () => {
                Theme.motionScale = 0
                button("Expand sidebar").forceActiveFocus(Qt.TabFocusReason)
                key(Qt.Key_L)
            }},
            { what: "close the drawer", until: () => {
                if (!calendar.navigationOpen || !button("Collapse sidebar")) return false
                return true
            }, then: () => {
                check(calendar.panelProgress === 1, "drawer moved with reduced motion (scale " + Theme.motionScale + ", progress " + calendar.panelProgress + ")")
                // The panel floats over the calendar beside the rail (S4): the calendar does not move.
                const content = find(calendar, item => item.objectName === "calendarWorkspaceContent")
                check(content && Math.abs(content.x) <= 1, "the floating panel displaced calendar content")
                key(Qt.Key_Escape)
            }},
            { what: "open the drawer with motion", until: () => {
                if (calendar.navigationOpen || !button("Expand sidebar")?.activeFocus) return false
                return true
            }, then: () => {
                Theme.motionScale = 1
                calendar.toggleNavigation()
            }},
            { what: "reverse the drawer while it opens", until: () => {
                if (!calendar.navigationOpen || calendar.panelProgress <= 0) return false
                return true
            }, then: () => {
                check(calendar.panelProgress < 1, "drawer settled before its reversal")
                calendar.toggleNavigation()
            }},
            { what: "make the window compact", until: () => {
                if (calendar.navigationOpen || calendar.panelProgress > 0.001) return false
                return true
            }, then: () => {
                check(calendarLocation() === calendarPlace, "drawer reversal navigated the calendar")
                Theme.motionScale = 0
                main.width = 390
            }},
            { what: "open the compact navigation", until: () => {
                if (!calendar.compact || !named("calendarNavigationBack")) return false
                return true
            }, then: () => click(named("calendarNavigationBack")) },
            { what: "leave the compact navigation", until: () => {
                // The first page: the rail and the panel (S10).
                if (!calendar.navigationOpen || !named("railMail")) return false
                return find(calendar, item => item.objectName === "calendarWeekSidebar" && actionable(item)) !== null
            }, then: () => key(Qt.Key_Escape) },
            { what: "make the window wide for a new event", until: () => {
                if (calendar.navigationOpen || !calendar.defaultCalendar) return false
                return true
            }, then: () => main.width = 1460 },
            // New event is in the calendar panel: the rail's sidebar button opens it again.
            { what: "expand the panel", until: () => calendar.docked && button("Expand sidebar") !== null,
              then: () => click(button("Expand sidebar")) },
            { what: "start a new event", until: () => calendar.docked && named("calendarSidebarCreate") !== null,
              then: () => click(named("calendarSidebarCreate")) },
            { what: "write a draft and switch to Mail", until: () => {
                const field = named("calendarDraftTitle")
                if (!field) return false
                return named("railMail") !== null
            }, then: () => {
                named("calendarDraftTitle").text = "Unsaved workspace sample"
                click(named("railMail"))
            }},
            { what: "visit the kept draft", until: () => {
                if (main.calendarOpen || !calendar.hasRetainedDraft) return false
                return named("railCalendar") !== null
            }, then: () => click(named("railCalendar")) },
            { what: "resume the draft", until: () => main.calendarOpen && button("Resume") !== null,
              then: () => click(button("Resume")) },
            { what: "the draft is kept", until: () => named("calendarDraftTitle") !== null,
              then: () => check(named("calendarDraftTitle").text === "Unsaved workspace sample", "draft title lost during workspace switch") },
            { what: "close the event editor", until: () => button("Close event editor") !== null,
              then: () => click(button("Close event editor")) },
            { what: "the event editor is closed",
              until: () => !find(main.contentItem, item => item.objectName === "calendarDraftTitle" && item.visible) },
        ]
    }
}
