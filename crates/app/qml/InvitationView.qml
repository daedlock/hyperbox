import QtQuick
import QtQuick.Layouts
import QtQml.Models
import Hyperbox
import Hyperbox.Ui

// The invitation card of one message: the engine's data (InvitationModel) and the
// person's day (the calendar's day layout) as the card's state. Yes, Maybe and No call
// `answer_invitation`; the REPLY waits the undo-send time, so a changed answer sends one mail.
ColumnLayout {
    id: root

    property real messageId: -1
    property real accountId: -1
    readonly property var account: shown ? (JSON.parse(MailService.accountsJson || "[]").find(a => a.id === accountId) ?? null) : null
    property int accountTone: account?.tone ?? 1
    property string accountName: account?.name ?? ""
    property bool offline: false
    // The demo writes its times as the approved screens; real mail as the region does.
    property bool demoMode: MailService.nowMs > 0
    // The engine bridge: load(message, account), answer(value), json, answerFailed(text, retry).
    // A test can put its own here.
    property var model: InvitationModel {}
    readonly property var invite: model.json ? JSON.parse(model.json) : null
    // Why the last answer did not go (answerFailed), until the next one.
    property string refusal
    // The engine refused the answer for good (artboard InvitationStates "cannot"): the answer
    // locks until another message shows. Any other failure can go again.
    property bool refused: false
    // The answer picked last, shown until the engine's data says it.
    property string asked
    onInviteChanged: asked = ""
    property var day: null
    readonly property var card: cardLoader.item

    signal linkActivated(string link)
    signal openCalendarRequested()

    // MessageCard keeps no place for a message without an invitation.
    readonly property bool shown: invite !== null
    spacing: 0

    property bool completed: false
    onMessageIdChanged: if (completed) reload()
    onAccountIdChanged: if (completed) reload()
    Component.onCompleted: {
        completed = true
        reload()
    }
    function reload() {
        refusal = ""
        refused = false
        model.load(messageId, accountId)
    }

    Connections {
        target: root.model
        // The answer did not go: the card shows the answer it had before.
        function onAnswerFailed(text, retry) {
            root.refusal = text
            root.refused = !retry
            root.asked = ""
        }
    }

    // The person's events on the invitation's day, for the day view and the conflict line.
    // Made only for an event with a time: a message without one costs no calendar model.
    readonly property string date: invite?.kind === "event" && invite.startMs ? Qt.formatDate(new Date(invite.startMs), "yyyy-MM-dd") : ""
    Instantiator {
        active: root.date !== ""
        delegate: CalendarWeekModel {
            Component.onCompleted: prefetch(root.date, "day", "", "[]")
            readonly property string date: root.date
            onDateChanged: prefetch(date, "day", "", "[]")
            onRangeReady: (start, mode) => {
                if (start !== date || mode !== "day") return
                const json = cachedRange(date, "day", "", "[]")
                root.day = json ? JSON.parse(json) : null
            }
        }
    }

    Loader {
        id: cardLoader
        Layout.fillWidth: true
        active: root.shown
        visible: active
        sourceComponent: InvitationCard {
            card: root.invite ? root.state(root.invite, root.day, MailService.nowMs > 0 ? MailService.nowMs : Date.now()) : ({})
            onAnswered: value => {
                root.refusal = ""
                root.asked = value
                root.model.answer(value)
            }
            onOpenCalendarClicked: root.openCalendarRequested()
            onLinkActivated: link => root.linkActivated(link)
        }
    }

    function name(person) { return person ? person.name || person.email : "" }
    // As the calendar writes a time: "2 PM", "2:30 PM", "14:00".
    function clock(date) {
        let format = demoMode ? "h:mm AP" : Format.locale.timeFormat(Locale.ShortFormat).replace(/\s*t+$/, "")
        if (date.getMinutes() === 0 && /ap/i.test(format)) format = format.replace(/[:.]mm/, "")
        return Format.locale.toString(date, format)
    }
    // "2–3 PM", "11 AM–12 PM": the AM or PM shows once when both ends share it.
    function span(start, end, dash) {
        let from = clock(start)
        const to = clock(end)
        const suffix = to.match(/\s+(AM|PM)$/i)
        if (suffix && from.endsWith(suffix[0])) from = from.slice(0, -suffix[0].length)
        return from + dash + to
    }
    function weekly(c) { return c.rrule.length === 1 && /FREQ=WEEKLY/.test(c.rrule[0]) && !/BYDAY=[^;]*,/.test(c.rrule[0]) }
    function when(c, start, end) {
        if (c.allDay) return qsTr("%1 · All day").arg(new Date(c.startDate + "T12:00:00").toLocaleDateString(Format.locale, "dddd, MMMM d"))
        const time = span(start, end, "–")
        if (weekly(c)) return qsTr("%1s · %2").arg(start.toLocaleDateString(Format.locale, "dddd")).arg(time)
        return start.toLocaleDateString(Format.locale, "dddd, MMMM d") + " · " + time
    }
    function repeat(c, start) {
        if (c.rrule.length === 0) return ""
        if (weekly(c)) return qsTr("Every %1 from %2").arg(start.toLocaleDateString(Format.locale, "dddd"))
            .arg(start.toLocaleDateString(Format.locale, "MMMM d"))
        return qsTr("Repeats from %1").arg(start.toLocaleDateString(Format.locale, "MMMM d"))
    }
    function invited(c, verb) {
        const who = "**" + name(c.organizer) + "**"
        if (c.others === 0) return verb ? qsTr("%1 invited you").arg(who) : who
        const others = c.others === 1 ? qsTr("1 other") : qsTr("%1 others").arg(c.others)
        return verb ? qsTr("%1 invited you and %2").arg(who).arg(others) : qsTr("%1 and %2").arg(who).arg(others)
    }
    function notice(c) {
        const org = "**" + name(c.organizer) + "**"
        if (c.method === "cancel")
            return { icon: "x", text: qsTr("%1 cancelled this event. It is removed from your calendar.").arg(org) }
        if (c.method === "reply") {
            const a = c.answers[0]
            if (!a) return null
            const said = { yes: qsTr("%1 said yes."), maybe: qsTr("%1 said maybe."), no: qsTr("%1 said no.") }[a.answer]
            return said ? { icon: a.answer === "yes" ? "check" : "info", tone: a.answer === "yes" ? "success" : "",
                            text: said.arg("**" + name(a) + "**") } : null
        }
        if (c.outcome === "older") return { icon: "info", text: qsTr("A newer update came later. This is the event as it is now.") }
        if (c.organizerChanged) return { icon: "info", text: qsTr("%1 is now the organizer of this event.").arg(org) }
        if (c.updated) return { icon: "info", text: c.answer === "" ? qsTr("%1 changed this event. Answer again.").arg(org)
                                                                     : qsTr("%1 changed this event.").arg(org) }
        return null
    }
    function status(c, ended) {
        if (refusal !== "") return { icon: "info", text: refusal }
        if (ended) return { icon: "clock", text: qsTr("This event has ended.") }
        switch (c.delivery) {
        case "queued":
            if (offline) return { icon: "wifi-off", text: qsTr("Sends when you are online") }
            return { icon: "spinner", tone: "busy", text: qsTr("Sending…") }
        case "sending": return { icon: "spinner", tone: "busy", text: qsTr("Sending…") }
        case "failed": return { icon: "alert", tone: "danger", text: qsTr("Not sent. %1").arg(c.reason) }
        case "sent":
            if (weekly(c)) return { icon: "check", tone: "success",
                text: qsTr("Sent. Your answer is for every %1.").arg(new Date(c.startMs).toLocaleDateString(Format.locale, "dddd")) }
            return { icon: "check", tone: "success", text: qsTr("Sent to %1").arg(name(c.organizer)) }
        }
        return c.answer !== "" ? { icon: "check", text: qsTr("You answered in another app") } : null
    }
    // The day view: the invitation and the person's timed events around it, one or two columns.
    function agenda(c, start, end, day, answer, pending) {
        if (c.allDay || !c.startMs) return null
        const hours = d => d.getHours() + d.getMinutes() / 60
        const mine = { title: c.title, time: span(start, end, " – "), start: hours(start), end: Math.max(hours(start) + 0.25, hours(end)),
                       tone: accountTone, response: c.method === "cancel" ? "" : answer || "none", pending }
        const from = Math.max(0, Math.floor(mine.start) - 1)
        const to = Math.min(24, Math.max(from + 4, Math.ceil(mine.end) + 1))
        const others = (day?.events ?? []).filter(e => !e.allDay && e.startMs && e.endMs
                && !(e.title === c.title && e.startMs === c.startMs))
            .map(e => ({ title: e.title, time: span(new Date(e.startMs), new Date(e.endMs), " – "), start: e.startMinute / 60,
                         end: e.endMinute / 60, tone: e.tone, shade: e.shade, response: e.response, pending: e.pending }))
            .filter(e => e.end > from && e.start < to)
        const clash = c.method === "cancel" ? null : others.find(e => e.start < mine.end && e.end > mine.start) ?? null
        if (clash) {
            Object.assign(mine, { cols: 2, col: 0 })
            Object.assign(clash, { cols: 2, col: 1 })
        }
        const events = c.method === "cancel" ? others : others.concat([mine])
        const axis = Array.from({ length: to - from + 1 }, (_, i) => clock(new Date(2000, 0, 1, from + i)))
        return { agenda: { day: start.toLocaleDateString(Format.locale, "ddd, MMM d"), from, to, axis, px: clash ? 44 : 36, events }, clash }
    }
    function state(c, day, now) {
        switch (c.kind) {
        case "notVouched":
            return { slim: true, icon: "shield-off", tone: "warning",
                     text: qsTr("Hyperbox cannot confirm that this invitation is from its organizer."),
                     sub: qsTr("Your calendar is not changed. The invitation file is under the message.") }
        case "notInvited":
            return { slim: true, icon: "info", text: qsTr("This invitation is for other people. You are not a guest."),
                     sub: qsTr("Your calendar is not changed.") }
        case "unusable":
            return { slim: true, icon: "info", text: qsTr("Hyperbox cannot read this invitation."),
                     sub: qsTr("The invitation file is under the message.") }
        }
        const start = c.allDay ? new Date(c.startDate + "T00:00:00") : new Date(c.startMs)
        const end = c.allDay ? new Date(c.endDate + "T00:00:00") : new Date(c.endMs)
        const ended = end.getTime() <= now
        const cancelled = c.method === "cancel"
        const reply = c.method === "reply"
        const pending = c.delivery === "queued" || c.delivery === "sending"
        const answer = asked || c.answer
        const around = agenda(c, start, end, day, answer, pending)
        const tally = [[c.tally.yes, qsTr("yes")], [c.tally.maybe, qsTr("maybe")], [c.tally.no, qsTr("no")], [c.tally.none, qsTr("no answer")]]
            .filter(t => t[0] > 0).map(t => [String(t[0]), t[1]])
        return {
            title: c.title || qsTr("(No title)"),
            mon: start.toLocaleDateString(Format.locale, "MMM"),
            day: start.toLocaleDateString(Format.locale, "d"),
            when: when(c, start, end),
            place: c.location,
            video: cancelled ? "" : c.joinName,
            videoUrl: c.joinUrl,
            repeat: repeat(c, start),
            who: reply ? "" : invited(c, !cancelled),
            sentBy: c.sentBy ? qsTr("Sent by **%1** on behalf of %2").arg(c.sentBy).arg(name(c.organizer)) : "",
            tally: reply && tally.length > 0 ? tally : null,
            calendar: cancelled || reply ? null : { tone: accountTone, text: accountName },
            conflict: around?.clash ? qsTr("Same time as “%1”").arg(around.clash.title) : "",
            notice: notice(c),
            status: cancelled ? null : status(c, ended),
            answer,
            disabled: ended || refused || c.id < 0,
            cancelled,
            reply,
            bar: !cancelled,
            openCal: reply || c.delivery === "failed",
            agenda: around?.agenda ?? null,
        }
    }
}
