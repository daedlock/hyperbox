import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Use a fake async draft store so write failures and interrupted navigation are deterministic.
Item {
    id: test
    readonly property bool busy: driver.busy
    property int stageWidth: 1280
    property bool showingCalendar: true
    property string request
    property var editorOccurrence: ({
        key: "e:1", calendarKey: "c:1", account: "Work", calendar: "Meetings", editable: true,
        title: "Existing", startMs: Date.UTC(2026,10,12,9), endMs: Date.UTC(2026,10,12,10),
        allDay: false, recurringInstance: false, guests: [], etag: "v1", tone: 1, shade: 1
    })
    TestEvent { id: input }
    QtObject {
        id: fake
        property string initialDate: "2026-11-12"
        property string weekJson: "{}"
        property string error: ""
        property bool onlineMode: false
        property int serial: 0
        property string stored: ""
        property var queue: []
        property bool shouldFail: false
        property bool readFails: false
        signal calendarStatus(string key,string state,string message)
        signal refreshFinished(string key,string start,string state,string message,real retryAfterSeconds)
        signal openConsent(string url)
        signal eventCreated(string requestId,string error,bool uncertain)
        signal writeConsentChanged(string requestId,bool waiting)
        signal meetCreationFailed()
        signal workspaceDraftRead(string json,bool ok)
        signal workspaceDraftSaved(bool ok,bool clearing)
        function readWorkspaceDraft() { Qt.callLater(() => workspaceDraftRead(readFails ? "" : stored,!readFails)) }
        function saveWorkspaceDraft(key,json) {
            queue.push(json)
            if (!acknowledge.running) acknowledge.start()
        }
        function newEventId() { return "workspace-" + ++serial }
        function loadWeek(start,scope,hidden) {
            weekJson = JSON.stringify({startDate:start, accounts:[{key:"a:1",name:"Work",tone:1,
                calendars:[{key:"c:1",name:"Meetings",shade:1,writable:true,primary:true}]}],events:[]})
        }
    }
    Timer {
        id: acknowledge; interval: 90
        onTriggered: {
            const json = fake.queue.shift()
            if (!fake.shouldFail) fake.stored = json
            fake.workspaceDraftSaved(!fake.shouldFail, !json)
            if (fake.queue.length) restart()
        }
    }
    // The app rail beside the page, as Main.qml puts it (sidebar.md direction B).
    AppRail {
        id: rail
        z: 1
        visible: !!test.page && test.page.railShown
        height: test.height
        calendar: true
        panelShown: test.page?.panelShown ?? true
        onMailRequested: reason => test.page.mailRequested(reason)
        onCalendarRequested: reason => test.page.chooseCalendar(reason)
        onToggleRequested: reason => test.page.toggleNavigation(reason)
    }
    Loader {
        id: loader
        x: rail.visible ? Theme.railWidth : 0
        width: test.stageWidth - x; height: test.height
        sourceComponent: CalendarWeekPage {
            embedded: true; weekModel: fake; demoMode: true
            visible: test.showingCalendar
            workspaceActive: test.showingCalendar
            onMailRequested: reason => { if (prepareWorkspaceLeave("mail", reason)) test.showingCalendar = false }
            onSidebarExpansionRequested: expanded => sidebarExpanded = expanded
            appRail: rail
            frameWidth: test.stageWidth
        }
    }
    readonly property var page: loader.item
    function find(node,predicate) {
        if (!node) return null
        if (predicate(node)) return node
        for (const child of node.children) {
            const hit = find(child,predicate)
            if (hit) return hit
        }
        return null
    }
    function ctrl(name) { return find(test, i => i.objectName === name && i.enabled && i.visible) }
    function popup(name) { return find(page, i => i.item?.objectName === name)?.item }
    function card() { return popup("calendarQuickCreate") }
    function editor() { return popup("calendarEventEditor") }
    function draftWarning() { return find(page, item => item.item?.title === "Hyperbox could not keep your event draft")?.item }
    function retry() {
        return find(ctrl("calendarRestoreDraftFailure"), item => item.text === "Retry" && item.clicked !== undefined && item.visible && item.enabled)
    }
    function click(item) {
        if (!item?.visible || !item.enabled) return false
        input.mouseClick(item, item.width/2, item.height/2, Qt.LeftButton, Qt.NoModifier, -1)
        return true
    }
    function check(value,reason) { if (!value) throw Error(reason) }
    // A step that clicks waits until its control can be clicked.
    StepDriver {
        id: driver
        interval: 55
        timeout: 3630
        steps: [
            { what: "the Calendar loads",
              until: () => {
                  if (!page?.defaultCalendar) return false
                  check(page.contentLeft === 240, "initial desktop dock")
                  return !!ctrl("calendarSidebarCreate")
              },
              then: () => click(ctrl("calendarSidebarCreate")) },
            { what: "the quick create card opens", until: () => card()?.opened && ctrl("railMail"),
              then: () => {
                  card().title = "Quarterly draft"
                  const fields = card().draftFields()
                  fields.guestText = "unfinished@"
                  fields.repeat.preset = "custom"; fields.repeat.interval = "3"; fields.addMeet = true
                  card().restoreFields(fields)
                  card().turnStart(9 * 60 + 45)
                  request = card().requestId
                  fake.shouldFail = true
                  click(ctrl("railMail"))
              } },
            { what: "the failed write warns", until: () => draftWarning()?.opened,
              then: () => {
                  check(showingCalendar && card().title === "Quarterly draft", "failed write keeps the form")
                  fake.shouldFail = false
                  draftWarning().accept()
              } },
            { what: "Mail shows and the draft is stored", until: () => !showingCalendar && fake.stored,
              then: () => {
                  check(!page.calendarKeys && page.retainedKind === "create", "outgoing Calendar inert")
                  loader.active = false
              } },
            { what: "the page unloads",
              then: () => {
                  showingCalendar = true
                  loader.active = true
              } },
            { what: "the new page has the retained draft", until: () => page?.hasRetainedDraft && page.defaultCalendar,
              then: () => page.resumeDraft() },
            { what: "the cold form resumes", until: () => card()?.opened,
              then: () => {
                  const restored = card().draftFields()
                  check(card().title === "Quarterly draft" && card().requestId === request
                      && restored.guestText === "unfinished@" && card().startMinute === 9 * 60 + 45
                      && restored.repeat.interval === "3" && restored.addMeet, "cold form preserves exact input")
                  card().close()
              } },
            { what: "the draft clears", until: () => !fake.stored && !page.creating,
              then: () => page.invokeEventAction("edit",null,null,editorOccurrence) },
            { what: "the editor opens", until: () => editor()?.opened,
              then: () => {
                  const fields = editor().draftFields()
                  fields.title = "Changed title"; fields.address = "pending-address"; fields.guestsExpanded = true
                  editor().restoreFields(fields)
                  request = editor().requestId
                  page.mailRequested(Qt.TabFocusReason)
              } },
            { what: "Mail shows", until: () => !showingCalendar,
              then: () => {
                  check(JSON.parse(fake.stored).fields.title === "Changed title", "stored editor snapshot")
                  showingCalendar = true
              } },
            { what: "the page stops suspending", until: () => !page.suspending,
              then: () => page.resumeDraft() },
            { what: "the editor resumes", until: () => editor()?.opened,
              then: () => {
                  check(editor().draftFields().address === "pending-address" && editor().requestId === request, "editor restores typed guest and stable ID")
                  editor().close()
              } },
            { what: "the editor closes and its draft clears", until: () => !page.editing && !fake.stored && ctrl("workspaceToggle"),
              then: () => click(ctrl("workspaceToggle")) },
            // The page moves the focus on a later event loop turn (Qt.callLater): wait for it, at most 60 ticks.
            { what: "the dock collapses to the rail", until: () => page.contentLeft === 0 && (ctrl("workspaceToggle").activeFocus || driver.waited >= 60 * 55),
              then: () => {
                  check(ctrl("workspaceToggle").activeFocus, "desktop toggle focus")
                  stageWidth = 1000
              } },
            { what: "a medium window", until: () => ctrl("workspaceToggle"),
              then: () => click(ctrl("workspaceToggle")) },
            { what: "the drawer opens", until: () => page.navigationOpen && page.panelProgress >= .99,
              then: () => {
                  check(ctrl("calendarNavigationSurface").width === 240 && ctrl("calendarWorkspaceContent") === null
                      && page.contentLeft === 0, "the medium panel floats beside the rail with the content inert")
                  input.keyClick(Qt.Key_Escape,Qt.NoModifier,-1)
              } },
            { what: "Esc closes the drawer", until: () => !page.navigationOpen,
              then: () => stageWidth = 390 },
            { what: "a compact window",
              until: () => {
                  check(page.viewMode === "day" && page.contentLeft === 0, "compact day and full width")
                  return !!ctrl("calendarNavigationBack")
              },
              then: () => click(ctrl("calendarNavigationBack")) },
            { what: "the compact navigation opens", until: () => page.navigationOpen && ctrl("railCalendar"),
              then: () => click(ctrl("railCalendar")) },
            { what: "Calendar closes the navigation", until: () => !page.navigationOpen,
              then: () => {
                  check(ctrl("calendarNavigationBack").activeFocus, "compact return focus")
                  stageWidth = 1280
              } },
            // New event is in the panel: the rail's sidebar button opens it again.
            { what: "a wide window", until: () => page.docked && !page.sidebarExpanded && ctrl("workspaceToggle"),
              then: () => click(ctrl("workspaceToggle")) },
            { what: "the panel opens", until: () => ctrl("calendarSidebarCreate"),
              then: () => click(ctrl("calendarSidebarCreate")) },
            { what: "the card opens", until: () => card()?.opened,
              then: () => {
                  const content = ctrl("calendarWorkspaceContent")
                  input.mouseClick(content,content.width-12,content.height-14,Qt.LeftButton,Qt.NoModifier,-1)
              } },
            { what: "a press outside closes the card", until: () => !page.creating,
              then: () => {
                  check(!page.hasRetainedDraft && !fake.stored, "outside content press dismisses a popup normally")
                  fake.readFails = true
                  page.readRetainedDraft()
              } },
            { what: "the read failure shows Retry", until: () => retry(),
              then: () => {
                  page.createOnDate(page.viewDate)
                  check(!page.creating && !ctrl("calendarSidebarCreate"), "an unread stored draft cannot be overwritten")
                  fake.readFails = false
                  click(retry())
              } },
            { what: "Retry reads the draft", until: () => !page.draftReadFailed && ctrl("calendarSidebarCreate"),
              then: () => click(ctrl("calendarSidebarCreate")) },
            { what: "the card opens again", until: () => card()?.opened && ctrl("railMail") && ctrl("railCalendar"),
              then: () => {
                  card().title = "Keep in Calendar"
                  click(ctrl("railMail"))
                  check(page.writingDraft, "first input starts draft write")
                  click(ctrl("railCalendar"))
              } },
            { what: "the draft write ends", until: () => !page.writingDraft,
              then: () => {
                  check(showingCalendar && card()?.opened && card().title === "Keep in Calendar", "latest Calendar selection cancels pending departure")
                  card().close()
              } },
            { what: "the draft clears again", until: () => !fake.stored && ctrl("calendarSidebarCreate"),
              then: () => click(ctrl("calendarSidebarCreate")) },
            { what: "the card opens for a pending result", until: () => card()?.opened,
              then: () => {
                  card().title = "Pending result"
                  request = card().requestId
                  page.mailRequested(Qt.TabFocusReason)
              } },
            { what: "Mail shows after the leave write", until: () => !showingCalendar && !page.suspending,
              then: () => {
                  // The save result updates its suspended snapshot. Resume immediately and fail the
                  // newer leave write. An acknowledgement for the older update must not release it.
                  fake.eventCreated(request, "Server unavailable", true)
                  showingCalendar = true
                  page.resumeDraft()
                  card().title = "Newer revision"
                  page.mailRequested(Qt.TabFocusReason)
              } },
            { what: "the newer write waits", until: () => fake.queue.length === 1,
              then: () => {
                  check(showingCalendar && page.writingDraft, "background acknowledgement cannot release a newer draft")
                  fake.shouldFail = true
              } },
            { what: "the failed newer write warns", until: () => draftWarning()?.opened,
              then: () => {
                  check(showingCalendar && card().title === "Newer revision", "failed latest revision stays editable")
                  fake.shouldFail = false
                  draftWarning().reject()
                  card().close()
              } },
            { what: "the draft clears at the end", until: () => !fake.stored },
        ]
    }
}
