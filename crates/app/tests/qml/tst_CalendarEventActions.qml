import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

Item {
    id: test
    readonly property bool busy: driver.busy
    property string openedUrl: ""
    TestEvent { id: input }
    CalendarWeekPage { id: page; anchors.fill: parent; weekModel: fake; demoMode: true }
    QtObject {
        id: fake
        property string initialDate: "2026-11-12"
        property string weekJson: "{}"
        property string error: ""
        property bool onlineMode: false
        property var writes: []
        property int serial: 0
        signal calendarStatus(string key, string state, string message)
        signal openConsent(string url)
        signal refreshFinished(string key, string start, string state, string message, real retryAfterSeconds)
        signal eventCreated(string requestId, string error, bool uncertain)
        signal writeConsentChanged(string requestId, bool waiting)
        function newEventId() { return "action-"+ ++serial }
        function loadWeek(start, scope, hidden) {
            const entries = ["organizer", "guest", "viewer"].map((role,i) => ({
                role:role,key:"e:"+i,accountId:1,calendarKey:"c:1",account:"Work",calendar:"Team",title:role,
                column:0,columns:1,tone:1,shade:1,day:2,span:1,startMinute:600+60*i,endMinute:660+60*i,
                startMs:Date.UTC(2026,10,11,10+i),endMs:Date.UTC(2026,10,11,11+i),allDay:false,
                startDate:"2026-11-11",endDate:"2026-11-11",etag:"rev-"+i,guests:[],response:"yes",
                recurringInstance:true,pending:false,webUrl:"https://www.google.com/calendar/event?eid=fake",joinUrl:role==="guest"?"https://zoom.us/j/123?pwd=demo":"",meetingProvider:"Zoom",canRemove:role==="guest",canRespond:role==="guest",editable:role==="organizer",cancelled:false
            }))
            weekJson=JSON.stringify({startDate:start,accounts:[{key:"a:1",name:"Work",tone:1,calendars:[{key:"c:1",name:"Team",shade:1,writable:true,primary:true}]}],events:entries})
        }
        function actOnEvent(key,etag,verb,scope,id) { writes.push({key,etag,verb,scope,id}) }
    }
    function find(i,pred) { if(!i)return null; if(pred(i))return i; for(const c of i.children){const hit=find(c,pred);if(hit)return hit} return null }
    function popup(name) {return find(page,i=>i.item?.objectName===name)?.item}
    function button(i,label) {return find(i?.contentItem,c=>c.visible && c.clicked!==undefined && c.text===label)}
    function block(role) {return find(page,i=>i.visible && i.clicked!==undefined && i.occurrence?.role===role)}
    function mouse(i,btn=Qt.LeftButton) {if(!i?.visible || !i.enabled)return false;input.mouseClick(i,i.width/2,i.height/2,btn,Qt.NoModifier,-1);return true}
    // A failed check stops the test: the driver prints the step.
    function check(ok,label) {if(!ok)throw new Error(label)}
    function clickable(i) {return !!i?.visible && i.enabled}
    function menu() {return popup("calendarEventMenu")}
    function panel() {return popup("calendarEventAction")}
    function details() {return popup("eventDetailsCard")}
    function scope() {return find(panel().contentItem,c=>c.objectName==="calendarActionScope")}
    StepDriver {
        id: driver
        interval: 80
        timeout: 3200
        steps: [
            { what: "organizer menu opens", until: () => clickable(block("organizer")),
              then: () => mouse(block("organizer"),Qt.RightButton) },
            { what: "organizer menu", until: () => menu()?.opened,
              then: () => check(!button(menu(),"Decline") && mouse(button(menu(),"Delete event")),"organizer menu") },
            { what: "delete defaults to single occurrence", until: () => panel()?.opened && clickable(scope().trigger),
              then: () => {
                  const s=scope()
                  check(s.visible && s.options.length===3 && panel().scope==="this" && !fake.writes.length,"delete defaults to single occurrence")
                  mouse(s.trigger)
              } },
            { what: "scope list opens", until: () => scope().list.opened,
              then: () => {input.keyClick(Qt.Key_Down,Qt.NoModifier,-1);input.keyClick(Qt.Key_Return,Qt.NoModifier,-1)} },
            // The list takes a press outside while its close fades (slow on a software renderer).
            { what: "select following and confirm", until: () => !scope().list.visible,
              then: () => check(panel().scope==="following" && mouse(button(panel(),"Delete")),"select following and confirm") },
            { what: "correct scoped deletion submitted",
              then: () => {
                  const w=fake.writes[0]
                  check(w?.key==="e:0" && w.etag==="rev-0" && w.verb==="delete" && w.scope==="following","correct scoped deletion submitted")
                  fake.eventCreated(w.id,"",false)
              } },
            { what: "guest details open", until: () => !panel().visible && clickable(block("guest")),
              then: () => mouse(block("guest")) },
            { what: "guest decline action", until: () => details()?.opened,
              then: () => check(!button(details(),"Delete event") && mouse(button(details(),"No")),"guest decline action") },
            { what: "RSVP scopes", until: () => panel()?.opened && clickable(button(panel(),"Send response")),
              then: () => {
                  const s=scope()
                  check(s.options.length===3 && s.options.some(o=>o.value==="following"),"RSVP scopes")
                  mouse(button(panel(),"Send response"))
              } },
            { what: "guest response",
              then: () => {
                  const w=fake.writes[1]
                  check(w?.key==="e:1" && w.verb==="declined" && w.scope==="this","guest response")
                  fake.eventCreated(w.id,"Try again later.",true)
              } },
            { what: "ambiguous retry",
              then: () => {
                  check(panel().uncertain && mouse(button(panel(),"Retry")),"ambiguous retry")
                  check(fake.writes[2].id===fake.writes[1].id,"retry request ID")
                  fake.eventCreated(fake.writes[2].id,"",false)
              } },
            { what: "viewer keyboard menu opens", until: () => !panel().visible,
              then: () => {
                  block("viewer").forceActiveFocus(Qt.TabFocusReason)
                  input.keyClick(Qt.Key_F10,Qt.ShiftModifier,-1)
              } },
            { what: "viewer keyboard menu", until: () => menu()?.opened,
              then: () => {
                  check(!!button(menu(),"Open event") && !button(menu(),"Delete event") && !button(menu(),"Accept"),"viewer keyboard menu")
                  input.keyClick(Qt.Key_Escape,Qt.NoModifier,-1)
              } },
            { what: "Day view",
              then: () => {
                  page.changeView("day")
                  page.selectDate(new Date(2026,10,11,12))
              } },
            { what: "Day guest menu opens", until: () => clickable(block("guest")),
              then: () => mouse(block("guest"),Qt.RightButton) },
            { what: "Day guest menu and copy", until: () => menu()?.opened,
              then: () => {
                  check(!!button(menu(),"Decline") && !!button(menu(),"Join Zoom") && mouse(button(menu(),"Copy meeting link")),"Day guest menu and copy")
                  check(details().linkCopied,"meeting link copied")
                  details().openMeeting = url => {test.openedUrl=url;return false}
              } },
            { what: "Day guest menu opens again", until: () => !menu().visible && clickable(block("guest")),
              then: () => mouse(block("guest"),Qt.RightButton) },
            { what: "Join Zoom", until: () => menu().opened && clickable(button(menu(),"Join Zoom")),
              then: () => mouse(button(menu(),"Join Zoom")) },
            { what: "Join fallback retains full URL", until: () => details().opened && clickable(button(details(),"Remove from my calendar")),
              then: () => {
                  check(details().joinFailed && test.openedUrl==="https://zoom.us/j/123?pwd=demo" && !!button(details(),"Copy link"),"Join fallback retains full URL")
                  mouse(button(details(),"Remove from my calendar"))
              } },
            { what: "guest removal never uses organizer scope", until: () => panel().opened && clickable(button(panel(),"Remove")),
              then: () => {
                  check(!scope().visible && !button(panel(),"Delete"),"guest removal never uses organizer scope")
                  mouse(button(panel(),"Remove"))
              } },
            { what: "single guest-copy removal",
              then: () => {
                  check(fake.writes[3]?.verb==="remove" && fake.writes[3].scope==="this","single guest-copy removal")
                  fake.eventCreated(fake.writes[3].id,"",false)
              } },
            { what: "guest menu opens for Maybe", until: () => !panel().visible && clickable(block("guest")),
              then: () => mouse(block("guest"),Qt.RightButton) },
            { what: "Maybe", until: () => menu().opened && clickable(button(menu(),"Maybe")),
              then: () => mouse(button(menu(),"Maybe")) },
            { what: "series response", until: () => panel().opened && clickable(button(panel(),"Send response")),
              then: () => {
                  panel().scope="following"
                  mouse(button(panel(),"Send response"))
                  fake.eventCreated(fake.writes[4].id,"Open Google Calendar to change this series.",false)
              } },
            { what: "Google handoff uses the selected event", until: () => clickable(button(panel(),"Open in Google Calendar")),
              then: () => {
                  panel().openCalendar = url => {test.openedUrl=url;return true}
                  mouse(button(panel(),"Open in Google Calendar"))
                  check(test.openedUrl==="https://www.google.com/calendar/event?eid=fake","Google handoff uses the selected event")
                  console.info("PASS: Day and Week role menus, guest decline and removal, recurrence scope, retry and meeting link actions")
              } },
            // The panel, the details card and the page's toast are still open; the driver then waits
            // for their exit transitions.
            { what: "close the open popups",
              then: () => [menu(),panel(),details(),...[...page.data].filter(o => String(o).startsWith("Toast"))].forEach(p => p?.close()) },
        ]
    }
}
