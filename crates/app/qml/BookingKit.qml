pragma Singleton
import QtQuick
import Hyperbox
import Hyperbox.Ui

// What the booking screens share: the local copy from `Booking.snapshotJson`, the accounts whose
// calendars booking can use, times and lengths as the Booking app artboards write them, the event
// type colors, and the clipboard. One object for the app, made when a screen first uses it: the
// copy is parsed once per change, however many screens show it.
QtObject {
    id: kit
    // How often the copy was parsed (tst_BookingSpeed checks once per change).
    readonly property var stats: ({ parses: 0 })
    readonly property var snapshot: {
        stats.parses++
        return JSON.parse(Booking.snapshotJson || "{}")
    }
    readonly property bool turnedOn: snapshot.on ?? false
    readonly property bool loaded: snapshot.loaded ?? false
    readonly property var host: snapshot.host ?? null
    readonly property var setup: snapshot.setup ?? null
    readonly property var turning: snapshot.turning ?? null
    readonly property var eventTypes: (snapshot.eventTypes ?? []).filter(e => e.kind !== "one_off")
    readonly property var schedules: snapshot.schedules ?? []
    readonly property var connections: snapshot.connections ?? []
    readonly property var calendars: snapshot.calendars ?? []
    readonly property var waiting: snapshot.waiting ?? []
    // "ok", "unreachable", "busy" or "auth".
    readonly property string reach: snapshot.reach ?? "ok"
    // The computer is offline: the service cannot be reached and no account syncs (the demo
    // can switch it on).
    readonly property bool offline: (snapshot.offline ?? false) || reach === "unreachable" && mailOffline
    readonly property bool mailOffline: {
        const off = JSON.parse(MailService.offlineJson || "[]")
        const all = JSON.parse(MailService.accountsJson || "[]")
        return all.length > 0 && off.length >= all.length
    }
    // The accounts whose calendars booking can check, with their calendars from this computer:
    // [{ id, name, address, tone, kind: "google"|"caldav", calendars: [{ remoteId, name, primary,
    // writable }] }] (Booking.loadAccounts()).
    readonly property var accounts: JSON.parse(Booking.accountsJson || "[]")
    property Connections _mailAccounts: Connections {
        target: MailService
        function onAccountsJsonChanged() {
            if (Booking.accountsJson && Booking.accountsJson !== "[]") kit.loadAccounts()
        }
    }
    // "book.<domain>/" (the demo), else the booking service's host
    readonly property string base: Booking.linkBase + "/"
    readonly property string slug: host?.slug ?? setup?.slug ?? ""
    readonly property string link: base + slug
    readonly property string url: "https://" + link
    // 12 or 24 hours: the demo and the approved screens read 12 hours, else the locale's.
    readonly property bool hour12: MailService.nowMs > 0 || /a/i.test(Format.locale.timeFormat(Locale.ShortFormat))

    // Booking is paused: it is on, but no calendar takes new bookings.
    readonly property bool paused: turnedOn && !calendars.some(c => c.target && connections.some(x => x.id === c.connectionId))
    // A calendar access that stopped working (a revoked token): its connection.
    readonly property var brokenConnection: connections.find(c => c.status === "error") ?? null

    function account(id) { return accounts.find(a => String(a.id) === String(id)) ?? null }
    function eventType(id) { return (snapshot.eventTypes ?? []).find(e => e.id === id) ?? null }
    function schedule(id) { return schedules.find(s => s.id === id) ?? null }
    function bookings(view) { return (snapshot.bookings ?? {})[view] ?? [] }
    function shortUrl(url) { return String(url ?? "").replace(/^https?:\/\//, "") }
    // The upcoming bookings and the ones that wait for the host's OK.
    readonly property int upcomingCount: bookings("upcoming").length + bookings("pending").length
    // The bookings by their times ("start|end" in UTC ms), built once per change for the
    // calendar's events.
    readonly property var byTimes: {
        const times = new Map()
        for (const view of ["upcoming", "pending", "past"])
            for (const b of bookings(view)) {
                const key = Date.parse(b.start) + "|" + Date.parse(b.end)
                times.set(key, (times.get(key) ?? []).concat([b]))
            }
        return times
    }
    // The booking an event is: the same times and the invitee among its guests. The event's
    // booking marker is not in the calendar contract yet, so the times and the address match.
    function bookingOf(event) {
        if (!event || event.allDay) return null
        const found = byTimes.get(event.startMs + "|" + event.endMs) ?? []
        if (!found.length) return null
        const emails = (event.guests ?? []).map(g => String(g.email).toLowerCase())
        return found.find(b => emails.includes(b.email.toLowerCase())) ?? null
    }

    // Today: the demo's booking clock (Thursday 2026-11-12 at 14:20 in Berlin, `demo_now` in
    // service/booking.rs, the day the demo calendar opens on), else the clock.
    readonly property date today: MailService.nowMs > 0 ? new Date(Date.UTC(2026, 10, 12, 13, 20)) : new Date(Format.clockMs)
    // The calendars' colors for the theme on screen (the calendar panel's rule).
    function loadAccounts() {
        Booking.loadAccounts([Theme.pageGround, Theme.surface, Theme.surfaceHover, Theme.calOffHours]
            .concat(Theme.accountColors.slice(4)).map(String).join(" "))
    }
    // A calendar's bar color: its own, else its account's shade (an account past the four shaded
    // colors gets its calendars' colors from Rust).
    function barOf(account, calendar) {
        if (calendar?.colors?.bar) return calendar.colors.bar
        if ((account?.tone ?? 1) > 4) return Theme.accountColor(account.tone)
        const family = "cal" + (1 + (Math.max(1, account?.tone ?? 1) - 1) % 4)
        const shade = Math.max(1, Math.min(3, calendar?.shade ?? 1))
        return Theme[family + "Bar" + (shade > 1 ? shade : "")]
    }
    function onBarOf(account, calendar) {
        return calendar?.colors?.onBar ?? Theme["cal" + (1 + (Math.max(1, account?.tone ?? 1) - 1) % 4) + "OnBar"]
    }

    // "1 calendar", "3 calendars": the app has no translation file with plural forms yet, so the
    // two forms are separate strings, as the other screens write them.
    function count(n, one, many) { return n === 1 ? one : many.arg(n) }

    // A time of day (minutes from midnight): "9:00 AM" or "09:00"; `compact` leaves out ":00"
    // ("9 AM"), `bare` the AM or PM. A no-break space keeps it on one line.
    function clock(m, compact, bare) {
        const h = Math.floor(m / 60) % 24, min = m % 60, mm = String(min).padStart(2, "0")
        if (!hour12) return String(h).padStart(2, "0") + ":" + mm
        const hh = h % 12 || 12
        const t = compact && !min ? String(hh) : hh + ":" + mm
        return bare ? t : t + " " + (h < 12 ? "AM" : "PM")
    }
    // "9 AM – 5 PM", "3:00 – 3:30 PM": one AM or PM when both share it.
    function range(a, b, compact) {
        const same = hour12 && (Math.floor(a / 60) % 24 < 12) === (Math.floor(b / 60) % 24 < 12)
        return clock(a, compact, same) + " – " + clock(b, compact)
    }
    readonly property var dayShort: [qsTr("Sun"), qsTr("Mon"), qsTr("Tue"), qsTr("Wed"), qsTr("Thu"), qsTr("Fri"), qsTr("Sat")]
    readonly property var dayLongNames: [qsTr("Sunday"), qsTr("Monday"), qsTr("Tuesday"), qsTr("Wednesday"), qsTr("Thursday"), qsTr("Friday"), qsTr("Saturday")]
    readonly property var weekOrder: [1, 2, 3, 4, 5, 6, 0]
    // A week (index 0 is Sunday, lists of [start, end]) on one line: the usual hours, then the
    // days that differ: "Mon–Fri, 9 AM – 5 PM (Wed until 3 PM)", "Tue and Thu, 6 – 9 PM".
    function weekSum(week) {
        const days = weekOrder.filter(d => (week[d] ?? []).length)
        if (!days.length) return qsTr("No hours")
        const count = {}
        for (const d of days) if (week[d].length === 1) count[week[d][0].join("-")] = (count[week[d][0].join("-")] ?? 0) + 1
        const baseKey = Object.keys(count).sort((a, b) => count[b] - count[a])[0]
        if (!baseKey) return days.map(d => dayShort[d] + ", " + week[d].map(r => range(r[0], r[1], true)).join(", ")).join(" · ")
        const base = baseKey.split("-").map(Number)
        const first = days[0], last = days[days.length - 1]
        const together = weekOrder.indexOf(last) - weekOrder.indexOf(first) + 1 === days.length
        const span = together ? (first === last ? dayShort[first] : dayShort[first] + "–" + dayShort[last])
            : days.length === 2 ? qsTr("%1 and %2").arg(dayShort[days[0]]).arg(dayShort[days[1]])
            : days.map(d => dayShort[d]).join(", ")
        const differ = days.filter(d => week[d].length !== 1 || week[d][0].join("-") !== baseKey).map(d => {
            const rs = week[d]
            if (rs.length === 1 && rs[0][0] === base[0]) return qsTr("%1 until %2").arg(dayShort[d]).arg(clock(rs[0][1], true))
            if (rs.length === 1 && rs[0][1] === base[1]) return qsTr("%1 from %2").arg(dayShort[d]).arg(clock(rs[0][0], true))
            return dayShort[d] + " " + rs.map(r => range(r[0], r[1], true)).join(", ")
        })
        return span + ", " + range(base[0], base[1], true) + (differ.length ? " (" + differ.join(", ") + ")" : "")
    }
    // A schedule's zone over its week: "Berlin, UTC+1" (this computer's zone), else "Lisbon".
    function zoneLabel(zone) {
        const name = String(zone).split("/").pop().replace(/_/g, " ")
        if (zone !== Booking.zone) return name
        const minutes = -new Date().getTimezoneOffset()
        const h = Math.floor(Math.abs(minutes) / 60), m = Math.abs(minutes) % 60
        return name + ", UTC" + (minutes < 0 ? "−" : "+") + h + (m ? ":" + String(m).padStart(2, "0") : "")
    }
    // Lengths: "30 min", "60 or 90 min".
    function lengths(durations) {
        const d = durations ?? []
        if (!d.length) return ""
        return d.length > 1 ? qsTr("%1 or %2 min").arg(d.slice(0, -1).join(", ")).arg(d[d.length - 1]) : qsTr("%1 min").arg(d[0])
    }
    readonly property var places: [
        { value: "meet", label: qsTr("Google Meet"), icon: "video" },
        { value: "jitsi", label: qsTr("Jitsi link"), icon: "video" },
        { value: "phone_host", label: qsTr("Phone call · you call") },
        { value: "phone_invitee", label: qsTr("Phone call · they call") },
        { value: "address", label: qsTr("Address"), icon: "map-pin" },
        { value: "link", label: qsTr("Link") },
        { value: "text", label: qsTr("Custom text") },
        { value: "ask", label: qsTr("Ask the invitee") }
    ]
    function placeName(kind) { return places.find(p => p.value === kind)?.label ?? kind }
    // A place as the page shows it: the address, else its kind ("Google Meet").
    function placeOf(location) {
        if (!location) return ""
        return ["address", "link", "text"].includes(location.kind) && location.value ? location.value : placeName(location.kind)
    }
    // "30 min · Google Meet"
    function typeMeta(eventType) {
        const config = eventType?.config ?? {}
        return [lengths(config.durations), placeOf((config.locations ?? [])[0])].filter(s => s).join(" · ")
    }
    // The calendar color of an event type (1 to 4), as an event block's bar.
    function color(n) { return [Theme.cal1Bar, Theme.cal2Bar, Theme.cal3Bar, Theme.cal4Bar][Math.max(0, Math.min(3, (n || 1) - 1))] }
    // "SR" from "Sam Rivera".
    function initials(name) {
        return String(name ?? "").trim().split(/\s+/).map(w => w[0] ?? "").slice(0, 2).join("").toUpperCase() || "?"
    }
    // The prototype's --well (a recessed track: the free-times rows, the week): the surface.
    readonly property color well: Theme.surface
    readonly property color wellLine: Theme.line

    // An ISO time in the computer's zone.
    function time(iso) { return clockOf(new Date(iso)) }
    function clockOf(date) { return clock(date.getHours() * 60 + date.getMinutes()) }
    function minutesOf(date) { return date.getHours() * 60 + date.getMinutes() }
    function day(iso) { return Format.locale.toString(new Date(iso), "ddd, MMM d") }
    function dayLong(iso) { return Format.locale.toString(new Date(iso), "dddd, MMMM d") }
    // "Friday, November 13 · 3:00 – 3:20 PM"
    function when(start, end) {
        const a = new Date(start), b = new Date(end)
        return dayLong(start) + " · " + range(minutesOf(a), minutesOf(b))
    }

    // Puts `text` on the clipboard.
    function copy(text) {
        clip.text = text
        clip.selectAll()
        clip.copy()
        clip.text = ""
    }
    readonly property TextEdit clip: TextEdit { visible: false }
}
