import QtQuick
import Hyperbox.Ui

QtObject {
    // The range's accounts and their calendars. A calendar with a server color or a pick brings
    // its own seven colors, made in Rust for the theme in use (HB-205, CalendarColors).
    property var accounts: []
    // The bar colors of the hues a person can pick (CalendarColorMenu).
    property var picks: []
    readonly property var calendars: {
        const out = {}
        for (const account of accounts)
            for (const calendar of account.calendars) out[calendar.key] = calendar
        return out
    }
    function eventColors(tone, shade, calendarKey) {
        const own = calendars[calendarKey]?.colors
        if (own) return own
        const family = "cal" + (1 + (Math.max(1, tone) - 1) % 4)
        const tint = Math.max(1, Math.min(3, shade))
        const suffix = tint === 1 ? "" : String(tint)
        return {
            fill: Theme[family + "Fill" + suffix],
            hover: Theme[family + "Hover" + suffix],
            bar: Theme[family + "Bar" + suffix],
            ink: Theme[family + "Ink"],
            onBar: Theme[family + "OnBar"],
            past: Theme[family + "Past"],
            pastInk: Theme[family + "PastInk"]
        }
    }
}
