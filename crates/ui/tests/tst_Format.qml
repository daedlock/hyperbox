import QtQuick
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs (hyperbox-capture sets TZ=UTC and Format.locale en_GB). Mail
// times and sizes.
Item {
    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    // The demo's "now": Tuesday 2026-11-10 10:00 UTC.
    readonly property real now: Date.UTC(2026, 10, 10, 10, 0)
    function at(y, m, d, h, min) {
        return Date.UTC(y, m - 1, d, h, min) / 1000
    }

    Component.onCompleted: {
        check(Format.locale.name === "en_GB", "the capture tool sets the en_GB format locale")
        const cases = [
            [at(2026, 11, 10, 9, 41), "09:41", "today: the time"],
            [at(2026, 11, 10, 0, 0), "00:00", "today at midnight: the time"],
            [at(2026, 11, 9, 16, 30), "Mon", "yesterday: the weekday"],
            [at(2026, 11, 4, 16, 30), "Wed", "6 days ago: the weekday"],
            [at(2026, 11, 3, 16, 30), "Nov 3", "7 days ago: month and day"],
            [at(2026, 11, 2, 23, 59), "Nov 2", "8 days ago, this year: month and day"],
            [at(2025, 12, 31, 12, 0), "Dec 31, 2025", "last year: with the year"],
            [at(2026, 11, 11, 8, 0), "08:00", "a clock a little behind: still a time"],
        ]
        for (const [seconds, want, what] of cases) {
            const got = Format.mailTime(seconds, now)
            check(got === want, what + ": want " + want + ", got " + got)
        }
        // Other languages keep their own order and month names.
        const english = Format.locale
        Format.locale = Qt.locale("de_DE")
        const german = Format.mailTime(at(2025, 11, 2, 12, 0), now)
        check(german.startsWith("2.") || german.startsWith("2 "), "de_DE: day first, got " + german)
        Format.locale = english

        Format.now = now
        check(Format.mailTime(at(2026, 11, 9, 16, 30)) === "Mon", "Format.now is the default now")
        const justBefore = now / 1000 - 59
        check(Format.displayTime(justBefore) === "now", "under one minute")
        check(Format.displayTime(now / 1000 - 60).includes("1 min"), "one minute boundary")
        check(Format.displayTime(now / 1000 + 300).startsWith("in 5"), "a future message")
        check(Format.displayTime(at(2025, 11, 10, 10, 0)).includes("1 yr"), "one full year")
        Format.now = Date.UTC(2026, 10, 11, 0, 2)
        check(Format.displayTime(at(2026, 11, 10, 23, 57)).includes("5 min"), "across midnight")
        const exact = Format.exactTime(at(2026, 11, 10, 23, 57))
        check(exact.includes("2026") && exact.includes("23:57:00") && exact.includes("+00:00"), "exact local time and offset: " + exact)
        Format.locale = Qt.locale("fr_FR")
        check(Format.displayTime(at(2026, 11, 10, 23, 57)).includes("il y a"), "localized relative time")
        Format.locale = Qt.locale("en_GB")
        Format.now = null

        const sizes = [[0, "0\u00a0B"], [1023, "1,023\u00a0B"], [86016, "84\u00a0KB"], [1536, "1.5\u00a0KB"],
                       [10 * 1024 + 300, "10\u00a0KB"], [1288490, "1.2\u00a0MB"]]
        for (const [bytes, want] of sizes) {
            const got = Format.size(bytes)
            check(got === want, "size " + bytes + ": want " + want + ", got " + got)
        }
    }
}
