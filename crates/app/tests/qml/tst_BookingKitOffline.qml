import QtQuick
import Hyperbox

// Run by crates/app/tests/qml.rs. Booking shows its offline state when every account with a
// server is offline. The mail on this computer has no server and is never offline: with it,
// one offline IMAP account is still "all mail offline".
Item {
    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    Component.onCompleted: {
        const imap = { address: "sam@example.org", signIn: "password" }
        const gmail = { address: "sam@example.com", signIn: "google" }
        const local = { address: "", signIn: "none" }
        check(BookingKit.allOffline(["sam@example.org"], [imap, local]), "the mail on this computer does not count")
        check(!BookingKit.allOffline([], [imap, local]), "an online account is not offline")
        check(!BookingKit.allOffline(["sam@example.org"], [imap, gmail, local]), "one of two accounts is offline")
        check(BookingKit.allOffline(["sam@example.org", "sam@example.com"], [imap, gmail]), "both are offline")
        check(!BookingKit.allOffline([], [local]), "no account with a server is never offline")
        check(!BookingKit.allOffline([], []), "no account is not offline")
    }
}
