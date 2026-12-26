import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The invitation card's real controls. A click on Yes, Maybe and No answers through the
// model (Engine::answer_invitation); the keyboard moves the focus with the arrows and answers with
// Enter only; an answer that did not go shows its words and the answer from before, and the answer
// works again; one the engine refused for good also locks the answer; "Open in calendar" on a guest's
// answer asks for the calendar. The card and the day beside it write the times as the region does.
Item {
    id: test
    width: 900
    height: 600
    readonly property bool busy: driver.busy
    property var answers: []
    property int calendarAsks: 0
    property var shown: invitation({})

    function invitation(extra) {
        return Object.assign({ kind: "event", account: 1, id: 7, method: "request", outcome: "taken", verified: true,
            title: "Design review", startMs: new Date(2026, 10, 11, 14, 0).getTime(), endMs: new Date(2026, 10, 11, 15, 0).getTime(),
            allDay: false, startDate: "", endDate: "", location: "Room 4", joinUrl: "", joinName: "", rrule: [],
            organizer: { name: "Lina Haddad", email: "lina@example.com" }, others: 3, sentBy: "", organizerChanged: false,
            updated: false, answer: "", delivery: "", reason: "", answers: [], tally: { yes: 0, maybe: 0, no: 0, none: 0 } }, extra)
    }

    QtObject {
        id: fake
        readonly property string json: JSON.stringify(test.shown)
        signal answerFailed(string text, bool retry)
        function load(message, account) {}
        function answer(value) { test.answers = test.answers.concat([value]) }
    }

    InvitationView {
        id: view
        width: 820
        accountId: 1
        model: fake
        onOpenCalendarRequested: test.calendarAsks++
    }

    TestEvent { id: input }
    function find(item, match) {
        if (!item) return null
        if (item.visible !== false && match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function named(n) {
        const hit = find(view, i => i.objectName === n)
        if (!hit) throw new Error("missing " + n)
        return hit
    }
    function option(label) {
        const hit = find(named("invitationAnswer"), i => i.text === label && i.clicked !== undefined)
        if (!hit) throw new Error("missing option " + label)
        return hit
    }
    function click(item) { input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function key(k) { input.keyClick(k, Qt.NoModifier, -1) }
    function check(ok, message) { if (!ok) throw new Error(message) }

    StepDriver {
        id: driver
        steps: [
            { what: "the card shows", until: () => view.shown && view.card.card.title === "Design review",
              then: () => click(option("Yes")) },
            { what: "Yes answers", until: () => answers.length === 1,
              then: () => {
                  check(answers[0] === "yes", answers)
                  test.shown = invitation({ answer: "yes", delivery: "queued" })
                  click(option("Maybe"))
              } },
            { what: "Maybe answers", until: () => answers.length === 2,
              then: () => {
                  check(answers[1] === "maybe", answers)
                  test.shown = invitation({ answer: "maybe", delivery: "queued" })
                  click(option("No"))
              } },
            { what: "No answers", until: () => answers.length === 3,
              then: () => {
                  check(answers[2] === "no", answers)
                  test.shown = invitation({})
              } },
            { what: "Tab lands on Yes with no answer", until: () => named("invitationAnswer").value === "",
              then: () => {
                  view.card.focusAnswer()
                  check(option("Yes").activeFocus, "the focus is on Yes")
                  key(Qt.Key_Right)
                  check(option("Maybe").activeFocus, "the arrow moves the focus")
                  check(answers.length === 3, "the arrow answers nothing")
                  key(Qt.Key_Return)
              } },
            { what: "Enter answers", until: () => answers.length === 4,
              then: () => {
                  check(answers[3] === "maybe", answers)
                  test.shown = invitation({ answer: "yes" })
              } },
            { what: "the engine has Yes", until: () => named("invitationAnswer").value === "yes",
              then: () => click(option("Maybe")) },
            { what: "Maybe shows while it goes", until: () => answers.length === 5 && named("invitationAnswer").value === "maybe",
              then: () => fake.answerFailed("Hyperbox could not read or save its calendar data. Try again.", true) },
            { what: "an answer that did not go shows the answer from before",
              until: () => named("invitationAnswer").value === "yes",
              then: () => {
                  check(named("invitationAnswer").enabled, "the answer works again")
                  check(find(named("invitationStatus"), i => i.text === "Hyperbox could not read or save its calendar data. Try again."), "the words")
                  click(option("No"))
              } },
            { what: "the answer goes again", until: () => answers.length === 6,
              then: () => {
                  check(answers[5] === "no", answers)
                  check(!find(view, i => i.text === "Hyperbox could not read or save its calendar data. Try again."), "the words of the last failure go")
                  fake.answerFailed("Hyperbox cannot write an answer to this invitation.", false)
              } },
            { what: "a refused answer says why and locks the answer",
              until: () => !named("invitationAnswer").enabled,
              then: () => {
                  check(named("invitationAnswer").value === "yes", "the answer from before")
                  check(find(named("invitationStatus"), i => i.text === "Hyperbox cannot write an answer to this invitation."), "the words")
                  test.shown = invitation({ method: "reply", outcome: "answer", id: -1,
                      answers: [{ name: "Omar Farouk", email: "omar@example.org", answer: "yes" }], tally: { yes: 2, maybe: 0, no: 0, none: 1 } })
              } },
            { what: "a guest's answer shows the tally", until: () => view.card.card.reply === true,
              then: () => {
                  check(find(named("invitationTally"), i => i.text !== undefined && i.text.indexOf("no answer") >= 0), "the tally")
                  click(named("invitationOpenCalendar"))
              } },
            { what: "Open in calendar asks for the calendar", until: () => calendarAsks === 1, then: () => {
                  Format.locale = Qt.locale("nl_NL")
                  view.demoMode = false
                  view.day = { events: [{ title: "Lunch", allDay: false, startMs: new Date(2026, 10, 11, 13, 0).getTime(), endMs: new Date(2026, 10, 11, 13, 30).getTime(),
                      startMinute: 780, endMinute: 810, tone: 1, shade: 1, response: "yes", pending: false }] }
                  test.shown = invitation({})
              } },
            { what: "a region with 24 hours", until: () => view.card.card.title === "Design review" && find(view, i => i.timeLabel !== undefined && i.occurrence?.title === "Lunch"),
              then: () => {
                  const block = title => find(view, i => i.timeLabel !== undefined && i.occurrence?.title === title)
                  check(view.card.card.when.endsWith(" · 14:00–15:00"), "the card: " + view.card.card.when)
                  check(block("Design review").timeLabel === "14:00 – 15:00", "the invitation in the day: " + block("Design review").timeLabel)
                  check(block("Lunch").timeLabel === "13:00 – 13:30", "an event of the day: " + block("Lunch").timeLabel)
                  check(find(view, i => i.text === "13:00"), "the hours of the day")
                  Format.locale = Qt.locale("en_US")
                  view.demoMode = true
              } },
            { what: "a region with 12 hours", until: () => view.card.card.when.endsWith("2–3 PM"),
              then: () => check(find(view, i => i.text === "1 PM"), "the hours of the day") },
        ]
    }
}
